//! Jellyfin's anonymous LAN discovery protocol (UDP port 7359).
//! Advertisements are only candidates. Selecting one still uses the normal identity probe and
//! plaintext consent flow before authentication, so a discovery response never establishes trust.
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

const PORT: u16 = 7359;
const REQUEST: &[u8] = b"Who is JellyfinServer?";
const TIMEOUT: Duration = Duration::from_millis(1500);
const MAX_SERVERS: usize = 32;
const MAX_DATAGRAM: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Server {
    pub name: String,
    pub address: String,
    pub id: String,
}

fn parse(bytes: &[u8]) -> Option<Server> {
    let mut server: Server = serde_json::from_slice(bytes).ok()?;
    server.name = server.name.trim().to_owned();
    server.address = server.address.trim().to_owned();
    server.id = server.id.trim().to_owned();
    let (scheme, rest) = server.address.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
        || authority.contains('@')
        || server.address.chars().any(|c| c.is_control() || c.is_whitespace())
        || server.id.is_empty()
        || server.id.len() > 128
        || server.address.len() > 512
        || super::address::candidates(&server.address).is_empty()
    {
        return None;
    }
    server.name = server.name.chars().filter(|c| !c.is_control()).take(100).collect();
    if server.name.is_empty() {
        server.name = authority.to_owned();
    }
    Some(server)
}

fn collect(socket: &UdpSocket, destination: SocketAddrV4, timeout: Duration) -> io::Result<Vec<Server>> {
    socket.send_to(REQUEST, destination)?;
    let deadline = Instant::now() + timeout;
    let mut servers: Vec<Server> = Vec::new();
    let mut bytes = [0; MAX_DATAGRAM];
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        if remaining.is_zero() || servers.len() == MAX_SERVERS {
            break;
        }
        socket.set_read_timeout(Some(remaining))?;
        match socket.recv_from(&mut bytes) {
            Ok((n, _)) => {
                if n == bytes.len() { continue; }
                if let Some(server) = parse(&bytes[..n]) {
                    if !servers.iter().any(|known| known.id == server.id && known.address == server.address) {
                        servers.push(server);
                    }
                }
            }
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => break,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    servers.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()).then_with(|| left.address.cmp(&right.address)));
    Ok(servers)
}

/// The operation is bounded and runs on a worker, never on the render thread.
pub(crate) fn discover() -> io::Result<Vec<Server>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_broadcast(true)?;
    collect(&socket, SocketAddrV4::new(Ipv4Addr::BROADCAST, PORT), TIMEOUT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_invalid_advertisements_and_preserves_a_custom_port_and_mount() {
        let server = parse(br#"{"Address":"https://nas.local:8443/jellyfin","Name":"Living room","Id":"server-id"}"#).unwrap();
        assert_eq!(server.address, "https://nas.local:8443/jellyfin");
        assert!(parse(br#"{"Address":"http://user:secret@nas.local:8096","Name":"bad","Id":"x"}"#).is_none());
        assert!(parse(br#"{"Address":"ftp://nas.local","Name":"bad","Id":"x"}"#).is_none());
        assert!(parse(br#"{"Address":"http://nas.local:0","Name":"bad","Id":"x"}"#).is_none());
    }

    #[test]
    fn collects_udp_replies_with_deduplication_until_deadline() {
        let fixture = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let destination = match fixture.local_addr().unwrap() { std::net::SocketAddr::V4(addr) => addr, _ => unreachable!() };
        fixture.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let worker = std::thread::spawn(move || {
            let mut query = [0; 128];
            let (n, client) = fixture.recv_from(&mut query).unwrap();
            assert_eq!(&query[..n], REQUEST);
            let reply = br#"{"Address":"http://192.0.2.1:8123","Name":"Fixture","Id":"server-id"}"#;
            fixture.send_to(reply, client).unwrap();
            fixture.send_to(reply, client).unwrap();
            fixture.send_to(b"not JSON", client).unwrap();
        });
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let servers = collect(&socket, destination, Duration::from_millis(500)).unwrap();
        worker.join().unwrap();
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].address, "http://192.0.2.1:8123");
    }
}
