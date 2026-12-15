//! Decode original music streams to integer PCM without server conversion.
//!
//! The bundled FFmpeg produces signed native-endian samples. A 24-bit source
//! carries all its significant bits in a 32-bit sample. Interleaving only
//! changes sample order in memory and leaves the sample bytes untouched.
//! Sources that were already lossy use signed 16-bit PCM for native output.

use super::audio_convert::{bytes_per_sample, fmt, frame_plane, is_planar, peek_i32, sample};
use super::*;
use crate::curlio::{CurlSource, OpenReservation};
use nj_base::checkpoint::{Checkpoint, Flow};
use std::ffi::CStr;
use std::ptr;
use std::slice;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Width {
    S16,
    S32,
}

impl Width {
    pub(crate) fn bytes(self) -> usize {
        match self { Self::S16 => 2, Self::S32 => 4 }
    }

    fn sample_format(self, format: i32) -> Option<bool> {
        match (self, format) {
            (Self::S16, fmt::S16) | (Self::S32, fmt::S32) => Some(false),
            (Self::S16, fmt::S16P) | (Self::S32, fmt::S32P) => Some(true),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Codec {
    Flac,
    Alac,
    Pcm,
    Mp3,
    Aac,
    Vorbis,
    Opus,
}

impl Codec {
    fn identify(name: &CStr) -> Option<Self> {
        Some(match name.to_bytes() {
            b"flac" => Self::Flac,
            b"alac" => Self::Alac,
            b"pcm_s16le" | b"pcm_s16be" | b"pcm_s24le" | b"pcm_s24be" | b"pcm_s32le" => Self::Pcm,
            b"mp3" => Self::Mp3,
            b"aac" => Self::Aac,
            b"vorbis" => Self::Vorbis,
            b"opus" => Self::Opus,
            _ => return None,
        })
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Flac => "FLAC",
            Self::Alac => "ALAC",
            Self::Pcm => "PCM",
            Self::Mp3 => "MP3",
            Self::Aac => "AAC",
            Self::Vorbis => "Vorbis",
            Self::Opus => "Opus",
        }
    }

    fn lossless(self) -> bool { matches!(self, Self::Flac | Self::Alac | Self::Pcm) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Spec {
    pub(crate) codec: Codec,
    pub(crate) rate: u32,
    pub(crate) channels: u8,
    pub(crate) bits: u8,
    pub(crate) width: Width,
}

impl Spec {
    fn new(codec: Codec, rate: i32, channels: i32, source_bits: i32) -> Option<Self> {
        let bits = if codec.lossless() { source_bits } else { 16 };
        if rate <= 0 || !matches!(channels, 1 | 2) || !(4..=32).contains(&bits) {
            return None;
        }
        let width = if bits <= 16 { Width::S16 } else { Width::S32 };
        Some(Self { codec, rate: rate as u32, channels: channels as u8, bits: bits as u8, width })
    }

    pub(crate) fn frame_bytes(self) -> usize {
        usize::from(self.channels) * self.width.bytes()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Unsupported,
    Open,
    Read,
    Cancelled,
    InvalidFrame,
    Decode,
    Output,
}

/// One stream on its demux worker. The frame and decoder context are
/// library-allocated and can never outlive this owner.
struct Decoder {
    context: *mut AVCodecContext,
    frame: *mut c_void,
    spec: Spec,
    packed: Vec<u8>,
}

impl Decoder {
    /// The caller holds stream-owned parameters from the checked bundled ABI.
    unsafe fn open(parameters: *const AVCodecParameters) -> Result<Self, Error> {
        let par = parameters.as_ref().ok_or(Error::Open)?;
        let name = avcodec_get_name(par.codec_id);
        if name.is_null() { return Err(Error::Unsupported); }
        let source = Codec::identify(CStr::from_ptr(name)).ok_or(Error::Unsupported)?;
        let bits = if par.bits_per_raw_sample > 0 { par.bits_per_raw_sample } else { par.bits_per_coded_sample };
        let spec = Spec::new(source, par.sample_rate, par.ch_layout.nb_channels, bits)
            .ok_or(Error::Unsupported)?;
        let codec = avcodec_find_decoder(par.codec_id);
        if codec.is_null() { return Err(Error::Unsupported); }
        let decoder = Self { context: avcodec_alloc_context3(codec), frame: av_frame_alloc(),
            spec, packed: Vec::new() };
        if decoder.context.is_null() || decoder.frame.is_null()
            || avcodec_parameters_to_context(decoder.context, parameters) < 0
            || avcodec_open2(decoder.context, codec, ptr::null_mut()) < 0
        {
            return Err(Error::Open);
        }
        Ok(decoder)
    }

    fn spec(&self) -> Spec { self.spec }

    /// A null packet drains the decoder at a clean demux EOF. The packet
    /// remains owned by the caller and the borrowed PCM lives through output.
    unsafe fn send(
        &mut self,
        packet: *const AVPacket,
        mut output: impl FnMut(&[u8]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if avcodec_send_packet(self.context, packet) < 0 { return Err(Error::Decode); }
        loop {
            match avcodec_receive_frame(self.context, self.frame) {
                0 => {
                    let result = self.samples().and_then(&mut output);
                    av_frame_unref(self.frame);
                    result?;
                }
                // Linux and the supported macOS host have different EAGAIN
                // values; FFmpeg returns the platform errno with reversed sign.
                value if value == -libc::EAGAIN || value == AVERROR_EOF => return Ok(()),
                _ => return Err(Error::Decode),
            }
        }
    }

    unsafe fn samples(&mut self) -> Result<&[u8], Error> {
        let frame = self.frame;
        let spec = self.spec;
        let samples = peek_i32(frame, OFF_FRAME_NB_SAMPLES);
        let rate = peek_i32(frame, OFF_FRAME_SAMPLE_RATE);
        let channels = peek_i32(frame, OFF_FRAME_CH_LAYOUT + 4);
        if samples <= 0 || rate as u32 != spec.rate || channels != i32::from(spec.channels) {
            return Err(Error::InvalidFrame);
        }
        let format = peek_i32(frame, OFF_FRAME_FORMAT);
        let exact = spec.width.sample_format(format).is_some();
        if !exact && spec.codec.lossless() { return Err(Error::InvalidFrame); }
        let planar = is_planar(format);
        let count = samples as usize;
        let width = bytes_per_sample(format).ok_or(Error::InvalidFrame)?;
        let channel_count = usize::from(spec.channels);
        let stride = width.checked_mul(if planar { 1 } else { channel_count }).ok_or(Error::InvalidFrame)?;
        let plane_bytes = count.checked_mul(stride).ok_or(Error::InvalidFrame)?;
        let line = i32::try_from(plane_bytes).map_err(|_| Error::InvalidFrame)?;
        if peek_i32(frame, OFF_FRAME_LINESIZE) < line { return Err(Error::InvalidFrame); }
        let base = frame_plane(frame, 0);
        if base.is_null() { return Err(Error::InvalidFrame); }
        let first = slice::from_raw_parts(base, plane_bytes);
        if exact && (!planar || channel_count == 1) { return Ok(first); }

        self.packed.clear();
        self.packed.reserve(count.checked_mul(spec.frame_bytes()).ok_or(Error::InvalidFrame)?);
        if planar && channel_count == 2 {
            let second = frame_plane(frame, 1);
            if second.is_null() { return Err(Error::InvalidFrame); }
            let second = slice::from_raw_parts(second, plane_bytes);
            for (left, right) in first.chunks_exact(width).zip(second.chunks_exact(width)) {
                push_sample(&mut self.packed, left, format, exact);
                push_sample(&mut self.packed, right, format, exact);
            }
        } else {
            for input in first.chunks_exact(width) {
                push_sample(&mut self.packed, input, format, exact);
            }
        }
        Ok(&self.packed)
    }
}

fn push_sample(out: &mut Vec<u8>, input: &[u8], format: i32, exact: bool) {
    if exact {
        out.extend_from_slice(input);
    } else {
        let pcm = (sample(format, input) * 32_768.0).round() as i16;
        out.extend_from_slice(&pcm.to_ne_bytes());
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe {
            av_frame_free(&mut self.frame);
            avcodec_free_context(&mut self.context);
        }
    }
}

const INPUT_BYTES: i32 = 64 * 1024;

struct Remote<'a> {
    transport: Box<CurlSource>,
    checkpoint: &'a mut dyn Checkpoint,
    ended: Option<Error>,
}

/// One original audio stream. Owns only the audio engine's private transport,
/// so stopping video cannot terminate the music connection and vice versa.
pub(crate) struct Input<'a> {
    remote: Option<Box<Remote<'a>>>,
    avio: *mut AVIOContext,
    format: *mut AVFormatContext,
    packet: *mut AVPacket,
    index: i32,
    decoder: Option<Decoder>,
    exhausted: bool,
}

impl<'a> Input<'a> {
    fn empty() -> Self {
        Self { remote: None, avio: ptr::null_mut(), format: ptr::null_mut(), packet: ptr::null_mut(),
            index: -1, decoder: None, exhausted: false }
    }

    pub(crate) fn open(
        url: &str,
        reservation: OpenReservation,
        checkpoint: &'a mut dyn Checkpoint,
    ) -> Result<Self, Error> {
        if !abi_ok() { return Err(Error::Unsupported); }
        let transport = CurlSource::open_reserved_checked(
            url, 0, reservation, None, checkpoint,
        ).map_err(|why| match why {
            crate::curlio::OpenErr::Stopped => Error::Cancelled,
            _ => Error::Open,
        })?;
        let mut input = Self::empty();
        let mut remote = Box::new(Remote { transport, checkpoint, ended: None });
        unsafe {
            let bytes = av_malloc(INPUT_BYTES as usize);
            if bytes.is_null() { return Err(Error::Open); }
            input.avio = avio_alloc_context(
                bytes.cast(), INPUT_BYTES, 0, (&mut *remote as *mut Remote<'_>).cast(),
                Some(read), None, None,
            );
            if input.avio.is_null() {
                free_ptr(bytes);
                return Err(Error::Open);
            }
            input.remote = Some(remote);
            input.format = avformat_alloc_context();
            if input.format.is_null() { return Err(Error::Open); }
            (*input.format).pb = input.avio;
            input.load(ptr::null())?;
        }
        Ok(input)
    }

    #[cfg(test)]
    fn file(name: &CStr) -> Result<Self, Error> {
        let mut input = Self::empty();
        unsafe { input.load(name.as_ptr())?; }
        Ok(input)
    }

    unsafe fn load(&mut self, name: *const c_char) -> Result<(), Error> {
        if avformat_open_input(&mut self.format, name, ptr::null_mut(), ptr::null_mut()) < 0
            || avformat_find_stream_info(self.format, ptr::null_mut()) < 0
        {
            return Err(self.transport_error().unwrap_or(Error::Open));
        }
        self.index = nth_audio_stream(self.format, 0).ok_or(Error::Unsupported)?;
        let stream = *(*self.format).streams.add(self.index as usize);
        self.decoder = Some(Decoder::open(stream_codecpar(stream))?);
        self.packet = av_packet_alloc();
        if self.packet.is_null() { return Err(Error::Open); }
        Ok(())
    }

    fn transport_error(&self) -> Option<Error> { self.remote.as_ref().and_then(|remote| remote.ended) }

    pub(crate) fn spec(&self) -> Spec {
        self.decoder.as_ref().expect("an opened audio stream has a decoder").spec()
    }

    /// Decode one stream packet or report clean EOF. Audio frames are borrowed
    /// for the duration of the callback so the worker can bound pending PCM.
    pub(crate) fn advance(&mut self, mut output: impl FnMut(&[u8]) -> Result<(), Error>) -> Result<bool, Error> {
        if self.exhausted { return Ok(false); }
        let decoder = self.decoder.as_mut().expect("an opened audio stream has a decoder");
        loop {
            unsafe {
                let status = av_read_frame(self.format, self.packet);
                if status < 0 {
                    if let Some(error) = self.remote.as_ref().and_then(|remote| remote.ended) {
                        return Err(error);
                    }
                    if status != AVERROR_EOF { return Err(Error::Read); }
                    decoder.send(ptr::null(), output)?;
                    self.exhausted = true;
                    return Ok(false);
                }
                let matches = (*self.packet).stream_index == self.index;
                let result = if matches { decoder.send(self.packet, &mut output) } else { Ok(()) };
                av_packet_unref(self.packet);
                result?;
                if matches { return Ok(true); }
            }
        }
    }
}

impl Drop for Input<'_> {
    fn drop(&mut self) {
        unsafe {
            if !self.packet.is_null() { av_packet_free(&mut self.packet); }
            if !self.format.is_null() {
                avformat_close_input(&mut self.format);
            }
            free_avio(self.avio);
        }
        // The AVIO callback borrows remote, which Rust drops only afterward.
    }
}

extern "C" fn read(opaque: *mut c_void, dst: *mut u8, len: c_int) -> c_int {
    // Both pointers live inside an open Input for the duration of FFmpeg's
    // synchronous call. The length is the writable chunk supplied by AVIO.
    let remote = unsafe { &mut *opaque.cast::<Remote<'_>>() };
    if remote.checkpoint.check() == Flow::Stop {
        remote.ended = Some(Error::Cancelled);
        return AVERROR_IO;
    }
    if len <= 0 { return AVERROR_IO; }
    let dst = unsafe { slice::from_raw_parts_mut(dst, len as usize) };
    match remote.transport.read_until(dst, None, remote.checkpoint) {
        n if n > 0 => n,
        0 => AVERROR_EOF,
        code => {
            remote.ended = Some(if code == crate::curlio::READ_STOPPED {
                Error::Cancelled
            } else { Error::Read });
            AVERROR_IO
        }
    }
}

#[cfg(test)]
#[path = "ff_original_pcm_tests.rs"]
mod tests;
