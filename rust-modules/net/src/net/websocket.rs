//! Native HTTP/1.1 WebSocket transport over the existing libcurl connection and TLS policy.
//! Uses CONNECT_ONLY=1 and raw send/recv, available on supported legacy firmware as well as
//! newer hosts. The HTTP upgrade and RFC 6455 framing are done here, with no browser or proxy.

use super::{self, curl_easy_init, curl_easy_perform, curl_easy_recv, curl_easy_send,
    curl_easy_setopt_long, curl_easy_setopt_ptr, curl_slist_append, keypin, origin::Origin,
    Easy, HeaderList, Tls, CURLOPT_CAINFO, CURLOPT_CONNECTTIMEOUT, CURLOPT_FOLLOWLOCATION,
    CURLOPT_NOSIGNAL, CURLOPT_PINNEDPUBLICKEY, CURLOPT_PROTOCOLS, CURLOPT_RESOLVE,
    CURLOPT_SSL_VERIFYHOST, CURLOPT_SSL_VERIFYPEER, CURLOPT_TIMEOUT_MS, CURLOPT_URL,
    CURLPROTO_HTTP, CURLPROTO_HTTPS};
use std::ffi::CString;
use std::fs::File;
use std::io::Read;
use std::os::raw::{c_int, c_long, c_void};
use std::ptr;
use std::time::{Duration, Instant};

// Documented libcurl option numbers and return code; use LONG options through the variadic wrapper.
const CURLOPT_CONNECT_ONLY: c_int = 141;
const CURLOPT_HTTP_VERSION: c_int = 84;
const CURLOPT_PROXY: c_int = 10004;
const CURL_HTTP_VERSION_1_1: c_long = 2;
const CURLE_AGAIN: c_int = 81;
const HEADER_LIMIT: usize = 32 * 1024;
const MESSAGE_LIMIT: usize = 2 * 1024 * 1024;
const IO_POLL: Duration = Duration::from_millis(15);
const MAGIC: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    InvalidRequest,
    Connect { code: c_int, verify: Option<c_long> },
    Io(c_int),
    Timeout,
    Upgrade,
    Protocol,
    TooLarge,
    Closed,
}

/// The easy handle and its receive buffer are owned by one worker for the socket lifetime.
/// No HTTP request or second thread may use this handle while its raw connection is active.
struct Connected {
    easy: Easy,
    _resolve: HeaderList,
}

pub struct WebSocket {
    connection: Connected,
    incoming: Vec<u8>,
    fragments: Option<Vec<u8>>,
    random: File,
    closed: bool,
}

impl WebSocket {
    /// The path is relative to the signed-in server mount. Every header is a complete HTTP header
    /// line. No redirect is followed and credentials are only written after TLS verification.
    pub fn connect(origin: &Origin, path: &str, headers: &[String], resolve: Option<&str>,
        timeout: Duration, tls: Tls<'_>) -> Result<Self, Error> {
        let _block = nj_base::task::assert_may_block(const { &nj_base::task::BlockingLabel::new("websocket connect") });
        if !path.starts_with('/') || path.starts_with("//") || !path.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::InvalidRequest);
        }
        if !super::available() || (origin.is_tls() && !super::threaded_tls_ready()) {
            return Err(Error::Unavailable);
        }
        let target = origin.api(path);
        let authority = origin.authority();
        if !target.bytes().all(|b| b.is_ascii_graphic()) || !authority.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::InvalidRequest);
        }
        for header in headers {
            let (name, value) = header.split_once(':').ok_or(Error::InvalidRequest)?;
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                || !value.bytes().all(|b| b == b' ' || b.is_ascii_graphic())
                || matches!(name.to_ascii_lowercase().as_str(), "host" | "connection" | "upgrade" | "sec-websocket-key" | "sec-websocket-version" | "sec-websocket-extensions" | "sec-websocket-protocol") {
                return Err(Error::InvalidRequest);
            }
        }
        let deadline = Instant::now().checked_add(timeout).ok_or(Error::InvalidRequest)?;
        let mut random = File::open("/dev/urandom").map_err(|_| Error::Unavailable)?;
        let mut nonce = [0u8; 16];
        random.read_exact(&mut nonce).map_err(|_| Error::Unavailable)?;
        let key = nj_base::b64::encode(&nonce);
        let connection = connect_verified(origin, resolve, deadline, tls)?;
        let mut socket = Self { connection, incoming: Vec::new(), fragments: None, random, closed: false };
        let mut upgrade = format!("GET {target} HTTP/1.1\r\nHost: {authority}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n");
        for header in headers { upgrade.push_str(header); upgrade.push_str("\r\n"); }
        upgrade.push_str("\r\n");
        socket.send_raw(upgrade.as_bytes(), deadline)?;
        loop {
            if let Some(end) = socket.incoming.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                let end = end + 4;
                if end > HEADER_LIMIT || !valid_upgrade(&socket.incoming[..end], &key) { return Err(Error::Upgrade); }
                socket.incoming.drain(..end);
                return Ok(socket);
            }
            if socket.incoming.len() >= HEADER_LIMIT { return Err(Error::TooLarge); }
            socket.receive_raw(deadline)?;
        }
    }

    pub fn send_text(&mut self, text: &str, timeout: Duration) -> Result<(), Error> {
        let _block = nj_base::task::assert_may_block(const { &nj_base::task::BlockingLabel::new("websocket send") });
        let deadline = Instant::now().checked_add(timeout).ok_or(Error::InvalidRequest)?;
        let result = self.send_frame(1, text.as_bytes(), deadline);
        if result.is_err() { self.closed = true; }
        result
    }

    /// A timeout is a normal idle poll. A complete text message may span frames; server pings
    /// encountered between fragments are answered immediately without discarding the partial text.
    pub fn read_text(&mut self, timeout: Duration) -> Result<Option<String>, Error> {
        let _block = nj_base::task::assert_may_block(const { &nj_base::task::BlockingLabel::new("websocket read") });
        let result = self.read_text_inner(timeout);
        if result.is_err() { self.closed = true; }
        result
    }

    fn read_text_inner(&mut self, timeout: Duration) -> Result<Option<String>, Error> {
        if self.closed { return Err(Error::Closed); }
        let deadline = Instant::now().checked_add(timeout).ok_or(Error::InvalidRequest)?;
        loop {
            if let Some(frame) = take_frame(&mut self.incoming)? {
                match frame.opcode {
                    0 => {
                        let partial = self.fragments.as_mut().ok_or(Error::Protocol)?;
                        if partial.len().saturating_add(frame.payload.len()) > MESSAGE_LIMIT { return Err(Error::TooLarge); }
                        partial.extend_from_slice(&frame.payload);
                        if frame.fin {
                            let full = self.fragments.take().ok_or(Error::Protocol)?;
                            return String::from_utf8(full).map(Some).map_err(|_| Error::Protocol);
                        }
                    }
                    1 if self.fragments.is_none() => {
                        if frame.fin { return String::from_utf8(frame.payload).map(Some).map_err(|_| Error::Protocol); }
                        self.fragments = Some(frame.payload);
                    }
                    8 => {
                        let _ = self.send_frame(8, &frame.payload, deadline);
                        self.closed = true;
                        return Err(Error::Closed);
                    }
                    9 => self.send_frame(10, &frame.payload, deadline)?,
                    10 => {},
                    _ => return Err(Error::Protocol),
                }
                continue;
            }
            match self.receive_raw(deadline) {
                Err(Error::Timeout) => return Ok(None),
                other => other?,
            }
        }
    }

    pub fn close(&mut self, timeout: Duration) {
        let _block = nj_base::task::assert_may_block(const { &nj_base::task::BlockingLabel::new("websocket close") });
        if let Some(deadline) = Instant::now().checked_add(timeout) {
            let _ = self.send_frame(8, &1000u16.to_be_bytes(), deadline);
        }
        self.closed = true;
    }

    fn send_frame(&mut self, opcode: u8, data: &[u8], deadline: Instant) -> Result<(), Error> {
        if self.closed { return Err(Error::Closed); }
        if data.len() > MESSAGE_LIMIT || (opcode >= 8 && data.len() > 125) { return Err(Error::TooLarge); }
        let mut mask = [0u8; 4];
        self.random.read_exact(&mut mask).map_err(|_| Error::Unavailable)?;
        let frame = masked_frame(opcode, data, mask);
        self.send_raw(&frame, deadline)
    }

    fn send_raw(&mut self, data: &[u8], deadline: Instant) -> Result<(), Error> {
        let mut offset = 0;
        while offset < data.len() {
            if Instant::now() >= deadline { return Err(Error::Timeout); }
            let mut sent = 0usize;
            // SAFETY: this worker owns the live easy handle; data and sent stay allocated.
            let rc = unsafe { curl_easy_send(self.connection.easy.0, data[offset..].as_ptr().cast(), data.len() - offset, &mut sent) };
            if rc == CURLE_AGAIN || (rc == 0 && sent == 0) { wait_io(deadline)?; }
            else if rc != 0 { return Err(Error::Io(rc)); }
            else if sent > data.len() - offset { return Err(Error::Protocol); }
            else { offset += sent; }
        }
        Ok(())
    }

    fn receive_raw(&mut self, deadline: Instant) -> Result<(), Error> {
        let mut bytes = [0u8; 8192];
        loop {
            if Instant::now() >= deadline { return Err(Error::Timeout); }
            let mut received = 0usize;
            // SAFETY: this worker owns the live easy handle and the output buffers.
            let rc = unsafe { curl_easy_recv(self.connection.easy.0, bytes.as_mut_ptr().cast(), bytes.len(), &mut received) };
            if rc == CURLE_AGAIN { wait_io(deadline)?; continue; }
            if rc != 0 { return Err(Error::Io(rc)); }
            if received == 0 { self.closed = true; return Err(Error::Closed); }
            if received > bytes.len() || self.incoming.len().saturating_add(received) > MESSAGE_LIMIT + 10 + bytes.len() {
                return Err(Error::TooLarge);
            }
            self.incoming.extend_from_slice(&bytes[..received]);
            return Ok(());
        }
    }
}

fn wait_io(deadline: Instant) -> Result<(), Error> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() { return Err(Error::Timeout); }
    std::thread::sleep(left.min(IO_POLL));
    Ok(())
}

fn connect_verified(origin: &Origin, resolve: Option<&str>, deadline: Instant, tls: Tls<'_>) -> Result<Connected, Error> {
    // The existing control-plane keypin latch can only relax CA verification for a previously
    // established key after the supported date failure. It is never a trust-on-first-use path.
    let key = (origin.is_tls() && matches!(tls, Tls::Ca)).then(|| keypin::key_of_url(&origin.base())).flatten();
    let Some(key) = key else { return connect_easy(origin, resolve, deadline, tls) };
    let mut mode = keypin::begin(&key);
    if matches!(mode, keypin::Mode::Strict) {
        match connect_easy(origin, resolve, deadline, Tls::Ca) {
            Ok(easy) => { keypin::strict_established(&key); return Ok(easy); }
            Err(error @ Error::Connect { code, verify }) => {
                let Some(next) = keypin::after_strict_failure(&key, code, verify) else { return Err(error) };
                mode = next;
            }
            Err(error) => return Err(error),
        }
    }
    let keypin::Mode::Key { pin, verify } = mode else { return Err(Error::Unavailable) };
    match connect_easy(origin, resolve, deadline, Tls::Pinned(&pin)) {
        Ok(easy) => { keypin::key_established(&key, &pin, verify); Ok(easy) }
        Err(error @ Error::Connect { code: 90, .. }) => { keypin::key_changed(&key); Err(error) }
        Err(error) => Err(error),
    }
}

fn connect_easy(origin: &Origin, resolve: Option<&str>, deadline: Instant, tls: Tls<'_>) -> Result<Connected, Error> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() { return Err(Error::Timeout); }
    let secs = left.as_secs().max(1).min(c_long::MAX as u64) as c_long;
    let millis = left.as_millis().max(1).min(c_long::MAX as u128) as c_long;
    if resolve.is_none() && super::refuse_name(origin.host(), secs) { return Err(Error::Unavailable); }
    let url = CString::new(origin.base()).map_err(|_| Error::InvalidRequest)?;
    let resolve = resolve.map(CString::new).transpose().map_err(|_| Error::InvalidRequest)?;
    // SAFETY: all options and their argument C types come from curl.h. The CString and slist
    // remain alive for the complete connect-only perform, and the easy guard owns cleanup.
    unsafe {
        macro_rules! opt {
            ($call:expr) => { if $call != 0 { return Err(Error::Unavailable); } };
        }
        let handle = curl_easy_init();
        if handle.is_null() { return Err(Error::Unavailable); }
        let easy = Easy(handle);
        opt!(curl_easy_setopt_ptr(easy.0, CURLOPT_URL, url.as_ptr().cast()));
        opt!(curl_easy_setopt_ptr(easy.0, CURLOPT_PROXY, c"".as_ptr().cast()));
        for (option, value) in [(CURLOPT_PROTOCOLS, CURLPROTO_HTTP | CURLPROTO_HTTPS),
            (CURLOPT_FOLLOWLOCATION, 0), (CURLOPT_CONNECT_ONLY, 1), (CURLOPT_HTTP_VERSION, CURL_HTTP_VERSION_1_1),
            (CURLOPT_NOSIGNAL, 1), (CURLOPT_CONNECTTIMEOUT, secs), (CURLOPT_TIMEOUT_MS, millis),
            (CURLOPT_SSL_VERIFYPEER, 1), (CURLOPT_SSL_VERIFYHOST, 2)] {
            opt!(curl_easy_setopt_long(easy.0, option, value));
        }
        let pin_or_bundle = match tls {
            Tls::Ca => None,
            Tls::CaBundle(path) => Some((CURLOPT_CAINFO, CString::new(path).map_err(|_| Error::InvalidRequest)?)),
            Tls::Pinned(pin) => Some((CURLOPT_PINNEDPUBLICKEY, CString::new(pin).map_err(|_| Error::InvalidRequest)?)),
        };
        if let Some((option, value)) = &pin_or_bundle {
            opt!(curl_easy_setopt_ptr(easy.0, *option, value.as_ptr().cast()));
            if *option == CURLOPT_PINNEDPUBLICKEY {
                opt!(curl_easy_setopt_long(easy.0, CURLOPT_SSL_VERIFYPEER, 0));
                opt!(curl_easy_setopt_long(easy.0, CURLOPT_SSL_VERIFYHOST, 0));
            }
        }
        let mut list = HeaderList(ptr::null_mut());
        if let Some(resolve) = &resolve {
            list.0 = curl_slist_append(ptr::null_mut(), resolve.as_ptr());
            if list.0.is_null() { return Err(Error::Unavailable); }
            // Unlike a normal one-shot HTTP request, a websocket remains connected and cannot
            // opportunistically bypass its captured DNS pin if the firmware refuses this option.
            opt!(curl_easy_setopt_ptr(easy.0, CURLOPT_RESOLVE, list.0 as *const c_void));
        }
        let code = curl_easy_perform(easy.0);
        if code != 0 { return Err(Error::Connect { code, verify: super::verify_result(easy.0) }); }
        Ok(Connected { easy, _resolve: list })
    }
}

fn valid_upgrade(header: &[u8], key: &str) -> bool {
    let Ok(text) = std::str::from_utf8(header) else { return false };
    let mut lines = text.split("\r\n");
    let Some(status) = lines.next() else { return false };
    let mut words = status.split_whitespace();
    if words.next() != Some("HTTP/1.1") || words.next() != Some("101") { return false; }
    let expect = accept_key(key);
    let mut connection = false;
    let mut upgrade = false;
    let mut accepted = false;
    for line in lines.take_while(|line| !line.is_empty()) {
        let Some((name, value)) = line.split_once(':') else { return false };
        let name = name.to_ascii_lowercase();
        let value = value.trim();
        match name.as_str() {
            "connection" => connection |= value.split(',').any(|token| token.trim().eq_ignore_ascii_case("upgrade")),
            "upgrade" => upgrade |= value.eq_ignore_ascii_case("websocket"),
            "sec-websocket-accept" => {
                if accepted || value != expect { return false; }
                accepted = true;
            }
            // No extension or subprotocol was offered. The framing layer accepts only RFC 6455.
            "sec-websocket-extensions" | "sec-websocket-protocol" => return false,
            _ => {},
        }
    }
    connection && upgrade && accepted
}

/// The SHA-1 value is the protocol's legacy challenge response, not an authentication decision.
/// TLS and the captured server identity protect credentials; the challenge only confirms upgrade.
fn accept_key(key: &str) -> String {
    let mut data = Vec::with_capacity(128);
    data.extend_from_slice(key.as_bytes());
    data.extend_from_slice(MAGIC.as_bytes());
    let bits = data.len() as u64 * 8;
    data.push(0x80);
    while data.len() % 64 != 56 { data.push(0); }
    data.extend_from_slice(&bits.to_be_bytes());
    let mut state = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    for block in data.chunks_exact(64) {
        let mut words = [0u32; 80];
        for (index, word) in block.chunks_exact(4).enumerate() {
            words[index] = u32::from_be_bytes(word.try_into().expect("four-byte SHA-1 word"));
        }
        for index in 16..80 {
            words[index] = (words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (index, word) in words.into_iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | (!b & d), 0x5a827999),
                20..=39 => (b ^ c ^ d, 0x6ed9eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(word);
            e = d; d = c; c = b.rotate_left(30); b = a; a = next;
        }
        for (old, value) in state.iter_mut().zip([a, b, c, d, e]) { *old = old.wrapping_add(value); }
    }
    let digest: Vec<u8> = state.into_iter().flat_map(u32::to_be_bytes).collect();
    nj_base::b64::encode(&digest)
}

fn masked_frame(opcode: u8, data: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(data.len() + 14);
    frame.push(0x80 | opcode);
    match data.len() {
        n @ 0..=125 => frame.push(0x80 | n as u8),
        n @ 126..=65535 => { frame.push(0x80 | 126); frame.extend_from_slice(&(n as u16).to_be_bytes()); }
        n => { frame.push(0x80 | 127); frame.extend_from_slice(&(n as u64).to_be_bytes()); }
    }
    frame.extend_from_slice(&mask);
    frame.extend(data.iter().enumerate().map(|(index, byte)| byte ^ mask[index % 4]));
    frame
}

struct Frame { fin: bool, opcode: u8, payload: Vec<u8> }

/// Parse a server frame only when complete. The cap applies before allocating a payload or waiting
/// for it, so a hostile length or incomplete header cannot reserve unbounded memory.
fn take_frame(input: &mut Vec<u8>) -> Result<Option<Frame>, Error> {
    if input.len() < 2 { return Ok(None); }
    let fin = input[0] & 0x80 != 0;
    let opcode = input[0] & 0x0f;
    if input[0] & 0x70 != 0 || input[1] & 0x80 != 0 || !matches!(opcode, 0 | 1 | 8 | 9 | 10) {
        return Err(Error::Protocol);
    }
    let short = input[1] & 0x7f;
    let (header, length) = match short {
        n @ 0..=125 => (2, u64::from(n)),
        126 => {
            if input.len() < 4 { return Ok(None); }
            let length = u64::from(u16::from_be_bytes([input[2], input[3]]));
            if length < 126 { return Err(Error::Protocol); }
            (4, length)
        }
        _ => {
            if input.len() < 10 { return Ok(None); }
            let length = u64::from_be_bytes(input[2..10].try_into().expect("eight-byte length"));
            if length < 65536 || length >> 63 != 0 { return Err(Error::Protocol); }
            (10, length)
        }
    };
    if opcode >= 8 && (!fin || length > 125 || (opcode == 8 && length == 1)) { return Err(Error::Protocol); }
    if length > MESSAGE_LIMIT as u64 { return Err(Error::TooLarge); }
    let end = header + length as usize;
    if input.len() < end { return Ok(None); }
    let payload = input[header..end].to_vec();
    input.drain(..end);
    Ok(Some(Frame { fin, opcode, payload }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};
    use std::sync::Arc;

    #[test]
    fn the_rfc_challenge_and_server_upgrade_are_checked() {
        let key = "dGhlIHNhbXBsZSBub25jZQ==";
        assert_eq!(accept_key(key), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        let valid = format!("HTTP/1.1 101 Switching Protocols\r\nConnection: keep-alive, Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: {}\r\n\r\n", accept_key(key));
        assert!(valid_upgrade(valid.as_bytes(), key));
        assert!(!valid_upgrade(valid.replace("101", "200").as_bytes(), key));
        assert!(!valid_upgrade(valid.replace(&accept_key(key), "wrong").as_bytes(), key));
        assert!(!valid_upgrade(valid.replace("\r\n\r\n", "\r\nSec-WebSocket-Extensions: permessage-deflate\r\n\r\n").as_bytes(), key));
    }

    #[test]
    fn server_frame_lengths_are_validated_before_the_payload_is_reserved() {
        let mut partial = vec![0x81, 3, b'a'];
        assert!(take_frame(&mut partial).unwrap().is_none());
        partial.extend_from_slice(b"bc");
        let frame = take_frame(&mut partial).unwrap().unwrap();
        assert!(frame.fin);
        assert_eq!(frame.opcode, 1);
        assert_eq!(frame.payload, b"abc");
        assert!(partial.is_empty());
        assert!(matches!(take_frame(&mut vec![0x81, 0x80]), Err(Error::Protocol)));
        assert!(matches!(take_frame(&mut vec![0x89, 126, 0, 126]), Err(Error::Protocol)));
        assert!(matches!(take_frame(&mut vec![0x81, 127, 0, 0, 0, 0, 0, 32, 0, 1]), Err(Error::TooLarge)));
        assert_eq!(masked_frame(1, b"Hi", [1, 2, 3, 4]), vec![0x81, 0x82, 1, 2, 3, 4, b'H' ^ 1, b'i' ^ 2]);
    }

    fn receive_client_frame(stream: &mut impl Read) -> (u8, Vec<u8>) {
        let mut header = [0; 2];
        stream.read_exact(&mut header).unwrap();
        assert_ne!(header[1] & 0x80, 0);
        let mut mask = [0; 4];
        stream.read_exact(&mut mask).unwrap();
        let mut data = vec![0; usize::from(header[1] & 0x7f)];
        stream.read_exact(&mut data).unwrap();
        for (index, byte) in data.iter_mut().enumerate() { *byte ^= mask[index % 4]; }
        (header[0] & 0x0f, data)
    }

    fn serve(stream: &mut (impl Read + Write)) {
        let mut header = Vec::new();
        while !header.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            header.push(byte[0]);
            assert!(header.len() < 4096);
        }
        let request = String::from_utf8(header).unwrap();
        assert!(request.starts_with("GET /jellyfin/socket?api_key=fixture HTTP/1.1\r\n"));
        let key = request.lines().find_map(|line| line.strip_prefix("Sec-WebSocket-Key: ")).unwrap();
        let response = format!("HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: {}\r\n\r\n", accept_key(key));
        stream.write_all(response.as_bytes()).unwrap();
        // Fragmented text with an interleaved ping. The worker must preserve the partial message.
        stream.write_all(&[1, 3, b'o', b'r', b'i', 0x89, 1, b'!', 0x80, 5, b'g', b'i', b'n', b'a', b'l']).unwrap();
        stream.flush().unwrap();
        assert_eq!(receive_client_frame(stream), (10, b"!".to_vec()));
        assert_eq!(receive_client_frame(stream), (1, b"native".to_vec()));
        stream.write_all(&[0x88, 2, 3, 232]).unwrap();
        stream.flush().unwrap();
        assert_eq!(receive_client_frame(stream), (8, vec![3, 232]));
    }

    fn listen() -> (TcpListener, u16) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        (listener, port)
    }

    fn timeout(stream: &TcpStream) {
        stream.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
        stream.set_write_timeout(Some(Duration::from_secs(8))).unwrap();
    }

    fn exercise(origin: &Origin, tls: Tls<'_>) {
        let t = Duration::from_secs(5);
        let mut socket = WebSocket::connect(origin, "/socket?api_key=fixture", &[], None, t, tls).unwrap();
        assert_eq!(socket.read_text(t).unwrap().as_deref(), Some("original"));
        socket.send_text("native", t).unwrap();
        assert_eq!(socket.read_text(t), Err(Error::Closed));
    }

    #[test]
    fn native_curl_websocket_exchanges_masked_frames_and_fragmented_messages() {
        let _serial = nj_base::testlock::serial();
        if !super::super::loopback_pms::curl_ready() { return; }
        let (listener, port) = listen();
        let peer = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            timeout(&stream);
            serve(&mut stream);
        });
        let origin = Origin::parse_server(&format!("http://127.0.0.1:{port}/jellyfin")).unwrap();
        exercise(&origin, Tls::Ca);
        peer.join().unwrap();
    }

    #[test]
    fn native_curl_websocket_uses_the_verified_tls_connection() {
        let _serial = nj_base::testlock::serial();
        if !super::super::loopback_pms::curl_ready() || !super::super::threaded_tls_ready() { return; }
        let _ = rustls::crypto::ring::default_provider().install_default();
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = rcgen::CertificateParams::new(vec!["localhost".into()]).unwrap().self_signed(&key).unwrap();
        let cfg = rustls::ServerConfig::builder().with_no_client_auth().with_single_cert(
            vec![cert.der().clone()], rustls::pki_types::PrivateKeyDer::from(key)).unwrap();
        let ca_path = std::env::temp_dir().join(format!("jellynative-websocket-ca-{}.pem", std::process::id()));
        struct CaFile(std::path::PathBuf);
        impl Drop for CaFile { fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); } }
        std::fs::write(&ca_path, cert.pem()).unwrap();
        let _ca = CaFile(ca_path.clone());
        let (listener, port) = listen();
        let peer = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            timeout(&stream);
            let conn = rustls::ServerConnection::new(Arc::new(cfg)).unwrap();
            let mut stream = rustls::StreamOwned::new(conn, stream);
            serve(&mut stream);
        });
        let origin = Origin::parse_server(&format!("https://localhost:{port}/jellyfin")).unwrap();
        exercise(&origin, Tls::CaBundle(ca_path.to_str().unwrap()));
        peer.join().unwrap();
    }
}
