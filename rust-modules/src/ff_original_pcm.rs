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
        mut output: impl FnMut(&[u8], Option<i64>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if avcodec_send_packet(self.context, packet) < 0 { return Err(Error::Decode); }
        loop {
            match avcodec_receive_frame(self.context, self.frame) {
                0 => {
                    let pts = ptr::read_unaligned(self.frame.cast::<u8>().add(OFF_FRAME_PTS).cast::<i64>());
                    let timestamp = (pts != AV_NOPTS_VALUE).then_some(pts);
                    let result = self.samples().and_then(|pcm| output(pcm, timestamp));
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
    offset: i64,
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
    time_base: AVRational,
    origin_samples: Option<i64>,
    seek_sample: Option<i64>,
    landed_sample: Option<i64>,
}

impl<'a> Input<'a> {
    fn empty() -> Self {
        Self { remote: None, avio: ptr::null_mut(), format: ptr::null_mut(), packet: ptr::null_mut(),
            index: -1, decoder: None, exhausted: false, time_base: AVRational { num: 0, den: 1 },
            origin_samples: None, seek_sample: None, landed_sample: None }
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
        input.remote = Some(Box::new(Remote { transport, checkpoint, ended: None, offset: 0 }));
        input.open_remote_demux()?;
        Ok(input)
    }

    fn open_remote_demux(&mut self) -> Result<(), Error> {
        let remote = self.remote.as_mut().expect("remote audio input");
        unsafe {
            let bytes = av_malloc(INPUT_BYTES as usize);
            if bytes.is_null() { return Err(Error::Open); }
            self.avio = avio_alloc_context(
                bytes.cast(), INPUT_BYTES, 0, (&mut **remote as *mut Remote<'_>).cast(),
                Some(read), None,
                if remote.transport.size() > 0 { Some(seek) } else { None },
            );
            if self.avio.is_null() {
                free_ptr(bytes);
                return Err(Error::Open);
            }
            self.format = avformat_alloc_context();
            if self.format.is_null() { return Err(Error::Open); }
            (*self.format).pb = self.avio;
            self.load(ptr::null())
        }
    }

    fn close_demux(&mut self) {
        self.decoder = None;
        unsafe {
            if !self.packet.is_null() { av_packet_free(&mut self.packet); }
            if !self.format.is_null() { avformat_close_input(&mut self.format); }
            free_avio(self.avio);
        }
        self.avio = ptr::null_mut();
    }

    /// The indexed demux seek can fail for a very short, unindexed original.
    /// Reopen the same private transfer at byte zero and decode bounded preroll.
    /// This also discards FFmpeg's EOF/buffer state before the sample comparison.
    fn rewind_remote_demux(&mut self) -> Result<(), Error> {
        let spec = self.spec();
        self.close_demux();
        let remote = self.remote.as_mut().ok_or(Error::Read)?;
        if remote.checkpoint.check() == Flow::Stop { return Err(Error::Cancelled); }
        if !remote.transport.seek(0) { return Err(Error::Read); }
        remote.offset = 0;
        remote.ended = None;
        self.open_remote_demux()?;
        if self.spec() != spec { return Err(Error::InvalidFrame); }
        Ok(())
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
        self.time_base = stream_time_base(stream);
        self.decoder = Some(Decoder::open(stream_codecpar(stream))?);
        self.packet = av_packet_alloc();
        if self.packet.is_null() { return Err(Error::Open); }
        Ok(())
    }

    fn transport_error(&self) -> Option<Error> { self.remote.as_ref().and_then(|remote| remote.ended) }

    pub(crate) fn spec(&self) -> Spec {
        self.decoder.as_ref().expect("an opened audio stream has a decoder").spec()
    }

    pub(crate) fn can_seek(&self) -> bool {
        self.origin_samples.is_some() && self.time_base.num > 0 && self.time_base.den > 0
            && self.remote.as_ref().is_none_or(|remote| remote.transport.size() > 0)
    }

    /// Seek with the stream's original byte ranges and timestamp unit. Discard
    /// any decoded preroll before the requested sample, preserving all PCM bytes
    /// from that sample onward. Only the demux worker calls this.
    pub(crate) fn seek_ms(&mut self, position_ms: u64) -> Result<(), Error> {
        if !self.can_seek() { return Err(Error::Read); }
        let origin = self.origin_samples.ok_or(Error::Read)?;
        let rate = i32::try_from(self.spec().rate).map_err(|_| Error::Read)?;
        let sample = i64::try_from(u128::from(position_ms) * rate as u128 / 1000).map_err(|_| Error::Read)?;
        let absolute = origin.checked_add(sample).ok_or(Error::Read)?;
        let timestamp = unsafe { av_rescale_q(absolute, AVRational { num: 1, den: rate }, self.time_base) };
        if let Some(remote) = &mut self.remote { remote.ended = None; }
        if unsafe { av_seek_frame(self.format, self.index, timestamp, AVSEEK_FLAG_BACKWARD) } < 0 {
            if self.transport_error() == Some(Error::Cancelled) { return Err(Error::Cancelled); }
            // Bound fallback work; a failed random seek into a long recording
            // must not read and decode the entire recording in the background.
            if position_ms > 30_000 || self.remote.is_none() {
                return Err(self.transport_error().unwrap_or(Error::Read));
            }
            self.rewind_remote_demux()?;
        } else {
            let decoder = self.decoder.as_ref().expect("opened audio stream");
            unsafe { avcodec_flush_buffers(decoder.context); }
        }
        self.exhausted = false;
        self.seek_sample = Some(sample);
        self.landed_sample = None;
        Ok(())
    }

    pub(crate) fn take_landed_ms(&mut self) -> Option<u64> {
        self.landed_sample.take().map(|sample| (sample as u64).saturating_mul(1000) / u64::from(self.spec().rate))
    }

    /// Decode one stream packet or report clean EOF. Audio frames are borrowed
    /// for the duration of the callback so the worker can bound pending PCM.
    pub(crate) fn advance(&mut self, mut output: impl FnMut(&[u8]) -> Result<(), Error>) -> Result<bool, Error> {
        if self.exhausted { return Ok(false); }
        let decoder = self.decoder.as_mut().expect("an opened audio stream has a decoder");
        let spec = decoder.spec();
        let time_base = self.time_base;
        let origin = &mut self.origin_samples;
        let seek_sample = &mut self.seek_sample;
        let landed_sample = &mut self.landed_sample;
        let mut consume = |pcm: &[u8], pts: Option<i64>| {
            let frame_sample = pts.map(|pts| unsafe {
                av_rescale_q(pts, time_base, AVRational { num: 1, den: spec.rate as i32 })
            });
            if origin.is_none() { *origin = frame_sample; }
            if let Some(target) = *seek_sample {
                let relative = frame_sample.zip(*origin).and_then(|(frame, origin)| frame.checked_sub(origin))
                    .ok_or(Error::Read)?;
                let frames = pcm.len() / spec.frame_bytes();
                let skip = target.saturating_sub(relative).max(0).min(frames as i64) as usize;
                if skip == frames { return Ok(()); }
                *landed_sample = Some(relative.saturating_add(skip as i64).max(0));
                *seek_sample = None;
                return output(&pcm[skip * spec.frame_bytes()..]);
            }
            output(pcm)
        };
        loop {
            unsafe {
                let status = av_read_frame(self.format, self.packet);
                if status < 0 {
                    if let Some(error) = self.remote.as_ref().and_then(|remote| remote.ended) {
                        return Err(error);
                    }
                    if status != AVERROR_EOF { return Err(Error::Read); }
                    decoder.send(ptr::null(), &mut consume)?;
                    self.exhausted = true;
                    return Ok(false);
                }
                let matches = (*self.packet).stream_index == self.index;
                let result = if matches { decoder.send(self.packet, &mut consume) } else { Ok(()) };
                av_packet_unref(self.packet);
                result?;
                if matches { return Ok(true); }
            }
        }
    }
}

impl Drop for Input<'_> {
    fn drop(&mut self) {
        self.close_demux();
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
    if remote.transport.size() >= 0 && remote.offset >= remote.transport.size() { return AVERROR_EOF; }
    let dst = unsafe { slice::from_raw_parts_mut(dst, len as usize) };
    match remote.transport.read_until(dst, None, remote.checkpoint) {
        n if n > 0 => { remote.offset = remote.offset.saturating_add(i64::from(n)); n },
        0 => AVERROR_EOF,
        code => {
            remote.ended = Some(if code == crate::curlio::READ_STOPPED {
                Error::Cancelled
            } else { Error::Read });
            AVERROR_IO
        }
    }
}

extern "C" fn seek(opaque: *mut c_void, offset: i64, whence: c_int) -> i64 {
    let remote = unsafe { &mut *opaque.cast::<Remote<'_>>() };
    let size = remote.transport.size();
    const AVSEEK_FORCE: c_int = 0x20000;
    let whence = whence & !AVSEEK_FORCE;
    if whence == AVSEEK_SIZE { return size; }
    if remote.checkpoint.check() == Flow::Stop {
        remote.ended = Some(Error::Cancelled);
        return -1;
    }
    let base = match whence {
        libc::SEEK_SET => 0,
        libc::SEEK_CUR => remote.offset,
        libc::SEEK_END if size >= 0 => size,
        _ => return -1,
    };
    let Some(target) = base.checked_add(offset).filter(|target| *target >= 0 && (size < 0 || *target <= size)) else { return -1; };
    if target != remote.offset && target != size && !remote.transport.seek(target) {
        remote.ended = Some(Error::Read);
        return -1;
    }
    remote.offset = target;
    remote.ended = None;
    target
}

#[cfg(test)]
#[path = "ff_original_pcm_tests.rs"]
mod tests;
