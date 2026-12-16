//! Serializes Jellyfin audio reports on a network worker without waiting in the player.

use crate::catalog::ServerId;
use crate::jf::{ids, models::PlaybackReport, music::{self, Binding, PlaybackEvent}, ticks};
use std::hash::{BuildHasher, RandomState};
use std::sync::{Arc, Condvar, Mutex, mpsc::{self, SyncSender}};
use std::thread::JoinHandle;
use std::time::Instant;

const QUEUED_TRACKS: usize = 8;
const PROGRESS_INTERVAL_MS: u64 = 10_000;

#[derive(Clone, Copy)]
pub(crate) struct HistoryStamp {
    pub(crate) sid: ServerId,
    pub(crate) binding: Binding,
    pub(crate) revision: u64,
}

#[derive(Clone, Copy)]
pub(super) struct Reading {
    pub position_ms: u64,
    pub paused: bool,
}

struct State {
    latest: Reading,
    revision: u64,
    finished: Option<bool>,
}

struct Mailbox {
    state: Mutex<State>,
    ready: Condvar,
}

struct Job {
    sid: ServerId,
    binding: Binding,
    track: i64,
    started_at: i64,
    first: Reading,
    updates: Arc<Mailbox>,
}

#[derive(Default)]
pub(super) struct Reporter {
    sender: Option<SyncSender<Job>>,
    worker: Option<JoinHandle<()>>,
    history: Arc<Mutex<Option<HistoryStamp>>>,
}

impl Reporter {
    pub(super) fn history_stamp(&self) -> Option<HistoryStamp> { *self.history.lock().ok()? }

    pub(super) fn start(&mut self, sid: ServerId, binding: Binding, track: i64, first: Reading) -> Option<Track> {
        if self.sender.is_none() {
            let (sender, receiver) = mpsc::sync_channel::<Job>(QUEUED_TRACKS);
            let history = Arc::clone(&self.history);
            self.worker = Some(nj_base::task::spawn_small_keeping("music-reports", move || {
                for job in receiver { job.run(&history); }
            })?);
            self.sender = Some(sender);
        }
        let updates = Arc::new(Mailbox {
            state: Mutex::new(State { latest: first, revision: 0, finished: None }),
            ready: Condvar::new(),
        });
        let job = Job { sid, binding, track, started_at: ticks::now_utc(), first, updates: Arc::clone(&updates) };
        if self.sender.as_ref()?.try_send(job).is_err() {
            // A stalled server may delay at most this many complete tracks.
            nj_base::eventlog::log("music reports: track dropped because the reporting worker is busy");
            return None;
        }
        Some(Track { updates, announced: first })
    }

    pub(super) fn shutdown(&mut self, deadline: Instant) {
        self.sender = None;
        let Some(worker) = self.worker.take() else { return; };
        while !worker.is_finished() && Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        if worker.is_finished() { nj_base::task::join("music-reports", worker); }
    }
}

pub(super) struct Track {
    updates: Arc<Mailbox>,
    announced: Reading,
}

impl Track {
    pub(super) fn progress(&mut self, reading: Reading) {
        if reading.paused == self.announced.paused
            && reading.position_ms.saturating_sub(self.announced.position_ms) < PROGRESS_INTERVAL_MS
        { return; }
        self.announced = reading;
        if let Ok(mut state) = self.updates.state.lock() {
            state.latest = reading;
            state.revision = state.revision.wrapping_add(1);
            self.updates.ready.notify_one();
        }
    }

    pub(super) fn finish(self, reading: Reading, failed: bool) {
        if let Ok(mut state) = self.updates.state.lock() {
            state.latest = reading;
            state.finished = Some(failed);
            self.updates.ready.notify_one();
        }
    }
}

impl Drop for Track {
    fn drop(&mut self) {
        if let Ok(mut state) = self.updates.state.lock() {
            if state.finished.is_none() {
                state.finished = Some(false);
                self.updates.ready.notify_one();
            }
        }
    }
}

impl Job {
    fn run(self, history: &Mutex<Option<HistoryStamp>>) {
        let (Some(session), Some(item_id)) = (music::Session::capture(self.sid, self.binding), ids::guid_of(self.track))
            else { return; };
        let nonce = RandomState::new();
        let mut report = PlaybackReport {
            media_source_id: item_id.clone(),
            item_id,
            play_session_id: format!("{:016x}{:016x}", nonce.hash_one(0u8), nonce.hash_one(1u8)),
            playback_start_time_ticks: Some(self.started_at),
            play_method: "DirectPlay".into(),
            can_seek: false,
            ..Default::default()
        };
        let set_reading = |report: &mut PlaybackReport, reading: Reading| {
            report.position_ticks = ticks::from_ms(i64::try_from(reading.position_ms).unwrap_or(i64::MAX));
            report.is_paused = reading.paused;
        };
        set_reading(&mut report, self.first);
        // A start may have reached the server even when the response was lost. Don't retry a
        // start and potentially count it twice. Still send its stop to close the same session.
        let started = session.report_playback(PlaybackEvent::Started, &report);
        let mut seen = 0;
        loop {
            let Ok(state) = self.updates.state.lock() else { return; };
            let Ok(state) = self.updates.ready.wait_while(state, |s| s.finished.is_none() && s.revision == seen)
                else { return; };
            let (reading, finish) = (state.latest, state.finished);
            seen = state.revision;
            drop(state);
            set_reading(&mut report, reading);
            if let Some(failed) = finish {
                report.failed = failed.then_some(true);
                let accepted = session.report_playback(PlaybackEvent::Stopped, &report);
                if accepted && !failed {
                    if let Ok(mut stamp) = history.lock() {
                        let revision = stamp.map_or(1, |old| old.revision.wrapping_add(1));
                        *stamp = Some(HistoryStamp { sid: self.sid, binding: self.binding, revision });
                    }
                    nj_machine::idle::invalidate();
                }
                return;
            }
            if started { session.report_playback(PlaybackEvent::Progress, &report); }
        }
    }
}
