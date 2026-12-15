//! SDL's queued PCM output for the original audio-only route.
//!
//! SDL normally inserts a conversion when the device changes a requested
//! format. Report every negotiable change instead, then refuse anything that
//! would change the rate, channel count, or integer sample representation.

use super::{Error, Shared, Tenure};
use crate::ff::original_pcm::{Spec, Width};
use std::ffi::{c_char, c_int, c_void};
use std::ptr;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::Duration;

// Some SDL drivers expose only one playback device. Hold ownership until
// the outgoing worker closes it, even when the next track opens on a new worker.
static AUDIO_SUBSYSTEM: Mutex<()> = Mutex::new(());

const SDL_INIT_AUDIO: u32 = 0x10;
const SDL_AUDIO_ALLOW_RATE_FORMAT_CHANNELS: c_int = 0x07;
const NATIVE_ENDIAN: u16 = if cfg!(target_endian = "big") { 0x1000 } else { 0 };

// SDL2 public ABI in include/SDL2/SDL_audio.h. The firmware symbol inventory
// exports every function used here on webOS 4.4.2 through 11.2.0.
#[derive(Clone, Copy)]
#[repr(C)]
struct AudioSpec {
    freq: c_int,
    format: u16,
    channels: u8,
    silence: u8,
    samples: u16,
    padding: u16,
    size: u32,
    callback: Option<extern "C" fn(*mut c_void, *mut u8, c_int)>,
    userdata: *mut c_void,
}

impl AudioSpec {
    fn for_pcm(pcm: Spec) -> Self {
        let bits = match pcm.width { Width::S16 => 16, Width::S32 => 32 };
        Self { freq: pcm.rate as c_int, format: 0x8000 | NATIVE_ENDIAN | bits,
            channels: pcm.channels, silence: 0, samples: 1024, padding: 0, size: 0,
            callback: None, userdata: ptr::null_mut() }
    }

    fn matches(self, other: Self) -> bool {
        self.freq == other.freq && self.format == other.format && self.channels == other.channels
    }
}

extern "C" {
    fn SDL_InitSubSystem(flags: u32) -> c_int;
    fn SDL_QuitSubSystem(flags: u32);
    fn SDL_OpenAudioDevice(name: *const c_char, capture: c_int, want: *const AudioSpec,
        got: *mut AudioSpec, allowed_changes: c_int) -> u32;
    fn SDL_CloseAudioDevice(device: u32);
    fn SDL_QueueAudio(device: u32, data: *const c_void, len: u32) -> c_int;
    fn SDL_GetQueuedAudioSize(device: u32) -> u32;
    fn SDL_PauseAudioDevice(device: u32, pause: c_int);
}

pub(super) fn pause(device: u32, paused: bool) {
    // The caller holds the shared device slot across this call. Drop clears
    // that slot before closing, so the handle cannot have been released.
    unsafe { SDL_PauseAudioDevice(device, c_int::from(paused)) }
}

pub(super) struct Output {
    device: u32,
    shared: Arc<Shared>,
    _device_lease: MutexGuard<'static, ()>,
}

impl Output {
    pub(super) fn open(spec: Spec, tenure: &Tenure) -> Result<Self, Error> {
        let device_lease = loop {
            if !tenure.valid() {
                return Err(Error::Account);
            }
            match AUDIO_SUBSYSTEM.try_lock() {
                Ok(lease) => break lease,
                Err(TryLockError::Poisoned(err)) => break err.into_inner(),
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(8)),
            }
        };
        let want = AudioSpec::for_pcm(spec);
        let mut got = want;
        if unsafe { SDL_InitSubSystem(SDL_INIT_AUDIO) } != 0 { return Err(Error::OutputUnavailable); }
        let device = unsafe { SDL_OpenAudioDevice(ptr::null(), 0, &want, &mut got, SDL_AUDIO_ALLOW_RATE_FORMAT_CHANNELS) };
        if device == 0 {
            unsafe { SDL_QuitSubSystem(SDL_INIT_AUDIO); }
            return Err(Error::OutputUnavailable);
        }
        let output = Self {
            device,
            shared: Arc::clone(&tenure.shared),
            _device_lease: device_lease,
        };
        if !want.matches(got) { return Err(Error::OutputFormat); }
        Ok(output)
    }

    pub(super) fn queued(&self) -> usize { unsafe { SDL_GetQueuedAudioSize(self.device) as usize } }

    pub(super) fn queue(&self, pcm: &[u8]) -> Result<(), Error> {
        let len = u32::try_from(pcm.len()).map_err(|_| Error::OutputUnavailable)?;
        if unsafe { SDL_QueueAudio(self.device, pcm.as_ptr().cast(), len) } == 0 {
            Ok(())
        } else {
            Err(Error::OutputUnavailable)
        }
    }

    /// Publish the handle only after the first queued sample block. An SDL
    /// output starts paused, and the app can have requested Pause meanwhile.
    pub(super) fn arm(&self) {
        let mut state = self.shared.lock();
        if state.device.is_none() && !self.shared.stopped() {
            state.device = Some(self.device);
            pause(self.device, state.paused);
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        {
            let mut state = self.shared.lock();
            if state.device == Some(self.device) { state.device = None; }
        }
        unsafe {
            SDL_CloseAudioDevice(self.device);
            SDL_QuitSubSystem(SDL_INIT_AUDIO);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_sdl_conversion_to_a_different_rate_depth_or_channel_count() {
        let want = AudioSpec::for_pcm(Spec { codec: crate::ff::original_pcm::Codec::Flac, rate: 96_000, channels: 2, bits: 24, width: Width::S32 });
        assert!(want.matches(AudioSpec { samples: 2048, ..want }));
        assert!(!want.matches(AudioSpec { freq: 48_000, ..want }));
        assert!(!want.matches(AudioSpec { format: (want.format & !0xff) | 16, ..want }));
        assert!(!want.matches(AudioSpec { channels: 1, ..want }));
    }
}
