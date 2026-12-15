//! Audio-only playback belongs to its own session. The video engine,
//! its transport reservation, and its AC-3 compatibility path stay separate.

#[path = "music_sdl.rs"]
mod sdl;

use crate::catalog::ServerId;
use crate::curlio::{self, PrivateTransferAbort};
use crate::ff::lossless_pcm::{self, Input, Spec};
use crate::jf::music::{self, Binding, Row};
use nj_base::checkpoint::{Checkpoint, Flow};
use std::sync::{Arc, Mutex, MutexGuard, atomic::{AtomicBool, Ordering}};
use std::time::{Duration, Instant};
use std::thread::JoinHandle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Account,
    Network,
    Unsupported,
    Decode,
    OutputUnavailable,
    OutputFormat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Opening,
    Active(Spec),
    Ended,
    Failed(Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub(crate) phase: Phase,
    pub(crate) paused: bool,
    pub(crate) position_ms: u64,
}

struct Live {
    device: Option<u32>,
    phase: Phase,
    paused: bool,
    position_ms: u64,
}

struct Shared {
    stopped: AtomicBool,
    live: Mutex<Live>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Live> { self.live.lock().unwrap_or_else(|error| error.into_inner()) }
    fn stopped(&self) -> bool { self.stopped.load(Ordering::Acquire) }

    fn phase(&self, phase: Phase) {
        self.lock().phase = phase;
        nj_machine::idle::invalidate();
    }

    fn position(&self, ms: u64) {
        let changed = {
            let mut live = self.lock();
            let changed = live.position_ms / 250 != ms / 250;
            live.position_ms = ms;
            changed
        };
        if changed { nj_machine::idle::invalidate(); }
    }
}

struct Tenure {
    sid: ServerId,
    binding: Binding,
    shared: Arc<Shared>,
}

impl Tenure {
    fn valid(&self) -> bool {
        !self.shared.stopped() && music::binding(self.sid) == Some(self.binding)
    }
}

impl Checkpoint for Tenure {
    fn check(&mut self) -> Flow {
        if self.valid() {
            Flow::Continue { next_check: Some(Instant::now() + Duration::from_millis(40)) }
        } else {
            Flow::Stop
        }
    }
}

pub(crate) struct Session {
    sid: ServerId,
    binding: Binding,
    abort: PrivateTransferAbort,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl Session {
    pub(crate) fn start(sid: ServerId, binding: Binding, track: i64) -> Result<Self, Error> {
        let target = music::original_audio(sid, binding, track).ok_or(Error::Account)?;
        let (reservation, abort) = curlio::reserve_private_transfer().map_err(|_| Error::Network)?;
        let shared = Arc::new(Shared {
            stopped: AtomicBool::new(false),
            live: Mutex::new(Live { device: None, phase: Phase::Opening, paused: false, position_ms: 0 }),
        });
        let mut tenure = Tenure { sid, binding, shared: Arc::clone(&shared) };
        let output_tenure = Tenure { sid, binding, shared: Arc::clone(&shared) };
        let worker = Arc::clone(&shared);
        let handle = nj_base::task::spawn_small_keeping("music-playback", move || {
            if !tenure.valid() {
                worker.phase(Phase::Failed(Error::Account));
                return;
            }
            let result = Input::open(&target.to_url(), reservation, &mut tenure)
                .map_err(classify)
                .and_then(|input| play(input, &output_tenure));
            if worker.stopped() { return; }
            let phase = match result {
                Ok(()) => Phase::Ended,
                Err(error) => Phase::Failed(error),
            };
            worker.phase(phase);
        }).ok_or(Error::OutputUnavailable)?;
        Ok(Self { sid, binding, abort, shared, worker: Some(handle) })
    }

    pub(crate) fn is_current(&self) -> bool { music::binding(self.sid) == Some(self.binding) }

    pub(crate) fn snapshot(&self) -> Snapshot {
        let live = self.shared.lock();
        Snapshot { phase: live.phase, paused: live.paused, position_ms: live.position_ms }
    }

    pub(crate) fn toggle_pause(&self) {
        let mut live = self.shared.lock();
        if !matches!(live.phase, Phase::Opening | Phase::Active(_)) { return; }
        live.paused = !live.paused;
        if let Some(device) = live.device { sdl::pause(device, live.paused); }
        nj_machine::idle::invalidate();
    }
}

/// Main-thread owner. Screen navigation never owns the audio worker.
#[derive(Default)]
pub(crate) struct Owner {
    active: Option<(Box<Row>, Result<Session, Error>)>,
    retiring: Vec<JoinHandle<()>>,
}

impl Owner {
    pub(crate) fn snapshot(&self) -> Option<(&Row, Snapshot)> {
        let (row, result) = self.active.as_ref()?;
        let snapshot = match result {
            Ok(session) if session.is_current() => session.snapshot(),
            Ok(_) => return None,
            Err(error) => Snapshot { phase: Phase::Failed(*error), paused: false, position_ms: 0 },
        };
        Some((row, snapshot))
    }

    pub(crate) fn start(&mut self, sid: ServerId, binding: Binding, row: Box<Row>, video_clear: bool) {
        self.stop();
        self.reap();
        let session = if video_clear && self.retiring.len() < 2 { Session::start(sid, binding, row.id) }
            else { Err(Error::OutputUnavailable) };
        self.active = Some((row, session));
    }

    pub(crate) fn pause(&self) {
        if let Some((_, Ok(session))) = &self.active {
            if session.is_current() { session.toggle_pause(); }
        }
    }

    pub(crate) fn stop(&mut self) {
        let Some((_, session)) = self.active.take() else { return; };
        if let Ok(mut session) = session {
            if let Some(worker) = session.worker.take() { self.retiring.push(worker); }
            // Drop asks the worker to stop and also pauses the device immediately.
        }
        nj_machine::idle::invalidate();
    }

    pub(crate) fn tick(&mut self) {
        if self.active.as_ref().is_some_and(|(_, session)| session.as_ref().is_ok_and(|session| !session.is_current())) {
            self.stop();
        }
        self.reap();
    }

    fn reap(&mut self) {
        let mut i = 0;
        while i < self.retiring.len() {
            if self.retiring[i].is_finished() {
                nj_base::task::join("music-playback", self.retiring.swap_remove(i));
            } else {
                i += 1;
            }
        }
    }

    /// Do not tear down SDL underneath an overdue native audio thread.
    pub(crate) fn shutdown(&mut self) -> bool {
        self.stop();
        let deadline = Instant::now() + Duration::from_millis(400);
        while !self.retiring.is_empty() && Instant::now() < deadline {
            self.reap();
            if !self.retiring.is_empty() { std::thread::sleep(Duration::from_millis(5)); }
        }
        self.retiring.is_empty()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Release);
        if let Some(device) = self.shared.lock().device { sdl::pause(device, true); }
        self.abort.cancel();
    }
}

fn classify(error: lossless_pcm::Error) -> Error {
    match error {
        lossless_pcm::Error::Unsupported => Error::Unsupported,
        lossless_pcm::Error::Open | lossless_pcm::Error::Read => Error::Network,
        lossless_pcm::Error::Cancelled => Error::Account,
        lossless_pcm::Error::InvalidFrame | lossless_pcm::Error::Decode => Error::Decode,
        lossless_pcm::Error::Output => Error::OutputUnavailable,
    }
}

fn play(mut stream: Input<'_>, tenure: &Tenure) -> Result<(), Error> {
    let spec = stream.spec();
    let output = sdl::Output::open(spec, Arc::clone(&tenure.shared))?;
    let frame_bytes = spec.frame_bytes();
    let limit = (spec.rate as usize / 5).max(1) * frame_bytes;
    let bytes_per_second = frame_bytes as u64 * u64::from(spec.rate);
    let mut submitted = 0u64;
    let mut sink_error = None;
    let mut active = false;
    let position = |submitted: u64| submitted.saturating_sub(output.queued() as u64)
        .saturating_mul(1000) / bytes_per_second;

    loop {
        if !tenure.valid() { return Err(Error::Account); }
        let next = stream.advance(|mut pcm| {
            while !pcm.is_empty() {
                if !tenure.valid() {
                    sink_error = Some(Error::Account);
                    return Err(lossless_pcm::Error::Output);
                }
                let queued = output.queued();
                let available = (limit.saturating_sub(queued) / frame_bytes) * frame_bytes;
                let count = pcm.len().min(available);
                if count == 0 {
                    tenure.shared.position(position(submitted));
                    std::thread::sleep(Duration::from_millis(8));
                    continue;
                }
                if let Err(error) = output.queue(&pcm[..count]) {
                    sink_error = Some(error);
                    return Err(lossless_pcm::Error::Output);
                }
                if !active {
                    output.arm();
                    tenure.shared.phase(Phase::Active(spec));
                    active = true;
                }
                submitted += count as u64;
                pcm = &pcm[count..];
            }
            tenure.shared.position(position(submitted));
            Ok(())
        });
        match next {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => return Err(sink_error.unwrap_or_else(|| classify(error))),
        }
    }
    if !active { return Err(Error::Decode); }
    while output.queued() != 0 {
        if !tenure.valid() { return Err(Error::Account); }
        tenure.shared.position(position(submitted));
        std::thread::sleep(Duration::from_millis(8));
    }
    tenure.shared.position(position(submitted));
    Ok(())
}
