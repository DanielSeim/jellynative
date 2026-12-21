//! Audio-only playback belongs to its own session. The video engine,
//! its transport reservation, and its AC-3 compatibility path stay separate.

#[path = "music_sdl.rs"]
mod sdl;

#[path = "music_reporting.rs"]
mod reporting;

#[path = "music_queue.rs"]
mod queue;
pub(crate) use queue::Repeat;
use queue::{Advance, Queue};
pub(crate) use reporting::HistoryStamp;

use crate::catalog::ServerId;
use crate::curlio::{self, PrivateTransferAbort};
use crate::ff::original_pcm::{self, Input, Spec};
use crate::jf::music::{self, AlbumQuery, Binding, Listing, Row};
use nj_base::checkpoint::{Checkpoint, Flow};
use std::sync::{Arc, Mutex, MutexGuard, atomic::{AtomicBool, Ordering}};
use std::time::{Duration, Instant};
use std::thread::JoinHandle;
use std::sync::mpsc::{self, Receiver, TryRecvError};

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct QueueView {
    pub(crate) index: usize,
    pub(crate) len: usize,
    pub(crate) shuffle: bool,
    pub(crate) repeat: Repeat,
    pub(crate) loading: bool,
    pub(crate) failed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub(crate) phase: Phase,
    pub(crate) paused: bool,
    pub(crate) position_ms: u64,
    pub(crate) seekable: bool,
    pub(crate) queue: QueueView,
}

/// Frame-scoped publication of the ordered queue. A selection carries the revision it was drawn from.
#[derive(Clone, Copy)]
pub(crate) struct View<'a> {
    pub(crate) row: &'a Row,
    pub(crate) snapshot: Snapshot,
    pub(crate) revision: u64,
    queue: &'a Queue,
}

impl View<'_> {
    pub(crate) fn row_at(&self, index: usize) -> Option<&Row> { self.queue.row_at(index) }
}

struct Live {
    device: Option<u32>,
    phase: Phase,
    paused: bool,
    position_ms: u64,
    seekable: bool,
    seek: Option<u64>,
    seeking: Option<u64>,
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

#[derive(Default)]
enum Report {
    #[default]
    Waiting,
    Active(reporting::Track),
    Finished,
}

pub(crate) struct Session {
    track: i64,
    report: Report,
    report_queue: Option<queue::QueueReport>,
    report_queue_stamp: Option<(u64, Repeat, bool)>,
    sid: ServerId,
    binding: Binding,
    abort: PrivateTransferAbort,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl Session {
    pub(crate) fn start(sid: ServerId, binding: Binding, track: i64, paused: bool, resume_ms: u64) -> Result<Self, Error> {
        let target = music::original_audio(sid, binding, track).ok_or(Error::Account)?;
        let (reservation, abort) = curlio::reserve_private_transfer().map_err(|_| Error::Network)?;
        let shared = Arc::new(Shared {
            stopped: AtomicBool::new(false),
            live: Mutex::new(Live { device: None, phase: Phase::Opening, paused, position_ms: 0, seekable: false, seek: None, seeking: None }),
        });
        let mut tenure = Tenure { sid, binding, shared: Arc::clone(&shared) };
        let output_tenure = Tenure { sid, binding, shared: Arc::clone(&shared) };
        let worker = Arc::clone(&shared);
        let handle = nj_base::task::spawn("music-playback", move || {
            if !tenure.valid() {
                worker.phase(Phase::Failed(Error::Account));
                return;
            }
            let result = Input::open(&target.to_url(), reservation, &mut tenure)
                .map_err(classify)
                .and_then(|input| play(input, &output_tenure, resume_ms));
            if worker.stopped() { return; }
            let phase = match result {
                Ok(()) => Phase::Ended,
                Err(error) => {
                    nj_base::eventlog::log(&format!("music playback failed: {error:?}"));
                    Phase::Failed(error)
                },
            };
            worker.phase(phase);
        }).ok_or(Error::OutputUnavailable)?;
        Ok(Self { track, report: Report::default(), report_queue: None, report_queue_stamp: None, sid, binding, abort, shared, worker: Some(handle) })
    }

    pub(crate) fn is_current(&self) -> bool { music::binding(self.sid) == Some(self.binding) }

    pub(crate) fn snapshot(&self) -> Snapshot {
        let live = self.shared.lock();
        Snapshot { phase: live.phase, paused: live.paused, position_ms: live.position_ms, seekable: live.seekable, queue: QueueView::default() }
    }

    fn update_report_queue(&mut self, queue: &Queue, revision: u64) {
        if queue.current().id != self.track { return; }
        let stamp = (revision, queue.repeat(), queue.shuffle_enabled());
        if self.report_queue_stamp == Some(stamp) { return; }
        self.report_queue = queue.report(revision);
        self.report_queue_stamp = Some(stamp);
    }

    fn report(&mut self, reporter: &mut reporting::Reporter, retiring: bool) {
        if matches!(self.report, Report::Finished) { return; }
        let sample = self.snapshot();
        let failed = matches!(sample.phase, Phase::Failed(_));
        let finished = retiring || failed || sample.phase == Phase::Ended;
        let reading = reporting::Reading { position_ms: sample.position_ms, paused: sample.paused, seekable: sample.seekable };
        if matches!(self.report, Report::Waiting) && self.is_current() && sample.position_ms > 0 {
            self.report = reporter.start(self.sid, self.binding, self.track, reading, self.report_queue.as_ref())
                .map_or(Report::Finished, Report::Active);
        }
        if finished {
            if let Report::Active(ticket) = std::mem::replace(&mut self.report, Report::Finished) {
                ticket.finish(reading, self.report_queue.as_ref(), failed);
            }
        } else if let Report::Active(ticket) = &mut self.report {
            ticket.progress(reading, self.report_queue.as_ref());
        }
    }

    fn request_seek(&self, relative_ms: i64, duration_ms: u64) {
        let mut live = self.shared.lock();
        if !live.seekable || !matches!(live.phase, Phase::Opening | Phase::Active(_)) || duration_ms == 0 { return; }
        let base = live.seek.or(live.seeking).unwrap_or(live.position_ms);
        live.seek = Some(base.saturating_add_signed(relative_ms).min(duration_ms.saturating_sub(1)));
        nj_machine::idle::invalidate();
    }

    fn request_seek_to(&self, position_ms: u64, duration_ms: u64) {
        let mut live = self.shared.lock();
        if !live.seekable || !matches!(live.phase, Phase::Opening | Phase::Active(_)) || duration_ms == 0 { return; }
        live.seek = Some(position_ms.min(duration_ms.saturating_sub(1)));
        nj_machine::idle::invalidate();
    }

    fn set_paused(&self, desired: Option<bool>) {
        let mut live = self.shared.lock();
        if !matches!(live.phase, Phase::Opening | Phase::Active(_)) { return; }
        let paused = desired.unwrap_or(!live.paused);
        if live.paused == paused { return; }
        live.paused = paused;
        if let Some(device) = live.device { sdl::pause(device, paused); }
        nj_machine::idle::invalidate();
    }
}

#[derive(Clone, Copy)]
struct DeferredStart {
    video_clear: bool,
    paused: bool,
    shuffle: bool,
}

struct QueueLoad {
    start: Option<DeferredStart>,
    receipt: Receiver<Option<(Vec<Row>, usize)>>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for QueueLoad {
    fn drop(&mut self) { self.cancelled.store(true, Ordering::Release); }
}

/// Source of a new native playback queue.
pub(crate) enum QueueSource {
    Single,
    Resume { position_ms: u64 },
    CapturedRows(Vec<Row>),
    Listing { listing: Listing, query: AlbumQuery },
    ListingSuffix { listing: Listing, query: AlbumQuery },
    WholeListing { listing: Listing, shuffle: bool },
}

#[derive(Clone, Copy)]
enum DeferredQueue { Whole(Listing), Mix }

/// Main-thread owner. Screen navigation never owns the audio worker.
#[derive(Default)]
pub(crate) struct Owner {
    active: Option<Result<Session, Error>>,
    binding: Option<(ServerId, Binding)>,
    queue: Option<Queue>,
    queue_revision: u64,
    pending: Option<QueueLoad>,
    additions: std::collections::VecDeque<(QueueLoad, bool)>,
    deferred_queue: Option<DeferredQueue>,
    appended_while_loading: Vec<Row>,
    queue_failed: bool,
    group_owned: bool,
    theme_owned: bool,
    retiring: Vec<JoinHandle<()>>,
    reporter: reporting::Reporter,
}

impl Owner {
    pub(crate) fn history_stamp(&self) -> Option<HistoryStamp> { self.reporter.history_stamp() }

    pub(crate) fn snapshot(&self) -> Option<(&Row, Snapshot)> {
        let queue = self.queue.as_ref()?;
        let (sid, binding) = self.binding?;
        if music::binding(sid) != Some(binding) { return None; }
        let mut snapshot = match self.active.as_ref() {
            Some(Ok(session)) => session.snapshot(),
            Some(Err(error)) => Snapshot { phase: Phase::Failed(*error), paused: false, position_ms: 0, seekable: false,
                queue: QueueView::default() },
            None => Snapshot { phase: Phase::Opening, paused: self.pending.as_ref()?.start?.paused,
                position_ms: 0, seekable: false, queue: QueueView::default() },
        };
        snapshot.queue = QueueView { index: queue.place(), len: queue.len(), shuffle: queue.shuffle_enabled(),
            repeat: queue.repeat(), loading: self.pending.is_some() || !self.additions.is_empty(), failed: self.queue_failed };
        Some((queue.current(), snapshot))
    }

    pub(crate) fn bound_to(&self, sid: ServerId, binding: Binding) -> bool {
        self.binding == Some((sid, binding)) && self.snapshot().is_some()
    }

    pub(crate) fn view(&self) -> Option<View<'_>> {
        let (row, snapshot) = self.snapshot()?;
        Some(View { row, snapshot, revision: self.queue_revision, queue: self.queue.as_ref()? })
    }

    pub(crate) fn select(&mut self, revision: u64, index: usize) {
        if self.pending.is_some() || self.deferred_queue.is_some() || self.queue_revision != revision || self.snapshot().is_none() {
            return;
        }
        if self.queue.as_mut().is_some_and(|queue| queue.select(index)) { self.start_current(true, false); }
    }

    pub(crate) fn start(&mut self, sid: ServerId, binding: Binding, row: Row, source: QueueSource, video_clear: bool) {
        self.stop();
        self.reap();
        use std::hash::{BuildHasher, RandomState};
        let seed = RandomState::new().hash_one((sid.raw(), row.id, row.position));
        self.queue = Queue::new(vec![row.clone()], 0, seed);
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.binding = Some((sid, binding));
        let resume_ms = match source {
            QueueSource::Resume { position_ms } => position_ms.min(row.duration_ms.max(1) as u64 - 1),
            _ => 0,
        };
        let (listing, query, whole_listing, shuffle, suffix) = match source {
            QueueSource::Single | QueueSource::Resume { .. } => (None, AlbumQuery::default(), None, false, false),
            QueueSource::CapturedRows(rows) => {
                if rows.first().is_none_or(|first| first.id != row.id) {
                    self.active = Some(Err(Error::Network));
                    nj_machine::idle::invalidate();
                    return;
                }
                self.queue = Queue::new(rows, 0, seed);
                self.start_current(video_clear, false);
                return;
            }
            QueueSource::Listing { listing, query } => (Some(listing), query, None, false, false),
            QueueSource::ListingSuffix { listing, query } => (Some(listing), query, None, false, true),
            QueueSource::WholeListing { listing, shuffle } => (None, AlbumQuery::default(), Some(listing), shuffle, false),
        };
        let listing = listing.filter(|listing| listing.is_track_list());
        let mix = !suffix && listing.is_some_and(Listing::uses_instant_mix);
        self.deferred_queue = whole_listing.map(DeferredQueue::Whole).or_else(|| mix.then_some(DeferredQueue::Mix));
        let deferred = self.deferred_queue.is_some();
        if shuffle {
            if let Some(queue) = &mut self.queue { queue.toggle_shuffle(); }
        }
        if !deferred { self.start_current_at(video_clear, false, resume_ms); }
        if listing.is_none() && whole_listing.is_none() { return; }
        let (reply, receipt) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        if nj_base::task::spawn_small("music-queue", move || {
            let cancelled = || worker_cancelled.load(Ordering::Acquire);
            if cancelled() { return; }
            let rows = music::Session::capture(sid, binding).and_then(|session| {
                if let Some(listing) = whole_listing { session.complete_listing(listing, cancelled) }
                else if mix { session.instant_mix(row.id).map(|rows| (rows, 0)) }
                else if suffix { session.queue_suffix(listing?, &row, query, cancelled) }
                else { session.queue_with_options(listing?, &row, query, cancelled) }
            });
            let _ = reply.send(rows);
            nj_machine::idle::invalidate();
        }) {
            let start = deferred.then_some(DeferredStart { video_clear, paused: false, shuffle: whole_listing.is_some() });
            self.pending = Some(QueueLoad { receipt, cancelled, start });
        } else {
            self.queue_failed = true;
            if deferred { self.start_current(video_clear, false); }
        }
    }

    /// Background themes use the original native audio path and never replace a user queue.
    pub(crate) fn start_theme(&mut self, sid: ServerId, binding: Binding, rows: Vec<Row>) -> bool {
        if self.queue.is_some() || music::binding(sid) != Some(binding) { return false; }
        let Some(first) = rows.first().cloned() else { return false; };
        self.start(sid, binding, first, QueueSource::CapturedRows(rows), true);
        self.theme_owned = self.queue.is_some();
        self.theme_owned
    }

    pub(crate) fn is_theme(&self) -> bool { self.theme_owned && self.queue.is_some() }

    /// Opening the fullscreen music player is an explicit adoption of its current queue.
    pub(crate) fn adopt_theme(&mut self) { self.theme_owned = false; }

    /// Leaving a detail page retires only an automatically created theme queue.
    pub(crate) fn stop_theme(&mut self) {
        if self.theme_owned { self.stop(); }
    }

    /// The group owns EOS and occurrence advancement. Start the native original PCM output
    /// paused and hold it at the requested position until the shared clock schedules playback.
    pub(crate) fn start_group(&mut self, sid: ServerId, binding: Binding, row: Row, video_clear: bool) {
        self.stop();
        self.reap();
        self.queue = Queue::new(vec![row], 0, 0);
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.binding = Some((sid, binding));
        self.group_owned = true;
        self.start_current(video_clear, true);
    }

    pub(crate) fn project_group_queue(&mut self, rows: Vec<Row>, selected: usize, shuffle: bool, repeat: Repeat,
        occurrences: Vec<String>) -> bool {
        if !self.group_owned { return false; }
        let Some(mut queue) = Queue::new(rows,selected,0) else { return false };
        if self.queue.as_ref().is_none_or(|current| current.current().id != queue.current().id) { return false; }
        if !queue.group_modes(shuffle, repeat, occurrences) { return false; }
        self.queue=Some(queue);
        self.queue_revision=self.queue_revision.wrapping_add(1);
        nj_machine::idle::invalidate();
        true
    }

    pub(crate) fn stop_group(&mut self) -> bool {
        if !self.group_owned { return false; }
        self.stop();
        true
    }

    pub(crate) fn group_ready(&self) -> bool {
        let Some(Ok(session)) = &self.active else { return false; };
        let live = session.shared.lock();
        matches!(live.phase, Phase::Active(_)) && live.seek.is_none() && live.seeking.is_none()
    }

    fn start_current(&mut self, video_clear: bool, paused: bool) {
        self.start_current_at(video_clear, paused, 0);
    }

    fn start_current_at(&mut self, video_clear: bool, paused: bool, resume_ms: u64) {
        // Deferred sources may carry a display-only album or library row. Never
        // pass that non-audio identifier to Session::start after a failed fetch.
        if self.deferred_queue.is_some() {
            self.active = Some(Err(Error::Network));
            nj_machine::idle::invalidate();
            return;
        }
        self.retire_session();
        self.reap();
        let (Some((sid, binding)), Some(queue)) = (self.binding, self.queue.as_ref()) else { return; };
        let result = if video_clear && self.retiring.len() < 2 {
            Session::start(sid, binding, queue.current().id, paused, resume_ms).map(|mut session| {
                session.update_report_queue(queue, self.queue_revision);
                session
            })
        } else { Err(Error::OutputUnavailable) };
        self.active = Some(result);
        nj_machine::idle::invalidate();
    }

    pub(crate) fn restart(&mut self) {
        if let (Some(deferred), Some((sid, binding)), Some(queue)) = (self.deferred_queue, self.binding, self.queue.as_ref()) {
            if self.pending.is_none() {
                let row = queue.current().clone();
                let source = match deferred {
                    DeferredQueue::Whole(listing) => QueueSource::WholeListing { listing, shuffle: queue.shuffle_enabled() },
                    DeferredQueue::Mix => QueueSource::Listing { listing: Listing::InstantMix, query: AlbumQuery::default() },
                };
                self.start(sid, binding, row, source, true);
            }
        } else if self.active.is_some() { self.start_current(true, false); }
    }

    pub(crate) fn pause(&mut self, desired: Option<bool>) {
        if let Some(start) = self.pending.as_mut().and_then(|pending| pending.start.as_mut()) {
            start.paused = desired.unwrap_or(!start.paused);
            nj_machine::idle::invalidate();
            return;
        }
        if let Some(Ok(session)) = &self.active {
            if session.is_current() { session.set_paused(desired); }
        }
    }

    pub(crate) fn clear_queue(&mut self) {
        // The current occurrence and its decoder/session remain intact. A dropped
        // pending receipt cannot publish an old list after the viewer clears it.
        if self.snapshot().is_none() || self.deferred_queue.is_some() { return; }
        if let Some(queue) = &mut self.queue {
            queue.clear_except_current();
            self.pending = None;
            self.additions.clear();
            self.appended_while_loading.clear();
            self.queue_failed = false;
            self.queue_revision = self.queue_revision.wrapping_add(1);
            nj_machine::idle::invalidate();
        }
    }

    pub(crate) fn append(&mut self, row: Row) {
        if self.snapshot().is_none() || (self.deferred_queue.is_some() && self.pending.is_none()) { return; }
        self.theme_owned = false;
        if self.pending.is_some() { self.appended_while_loading.push(row.clone()); }
        if let Some(queue) = &mut self.queue {
            queue.append(vec![row]);
            self.queue_revision = self.queue_revision.wrapping_add(1);
        }
        nj_machine::idle::invalidate();
    }

    /// A captured single track joins the same ordered addition queue as complete lists.
    pub(crate) fn queue_row(&mut self, sid: ServerId, binding: Binding, row: Row, next: bool) {
        if self.binding != Some((sid, binding)) || self.snapshot().is_none()
            || (self.deferred_queue.is_some() && self.pending.is_none()) { return; }
        self.theme_owned = false;
        let (reply, receipt) = mpsc::channel();
        let _ = reply.send(Some((vec![row], 0)));
        self.additions.push_back((QueueLoad { receipt, cancelled: Arc::new(AtomicBool::new(false)), start: None }, next));
        nj_machine::idle::invalidate();
    }

    /// Read a complete track list before changing the current queue. The owned receipt
    /// is cancelled on stop or a new binding, and additions publish in request order.
    pub(crate) fn queue_track_list(&mut self, sid: ServerId, binding: Binding, listing: Listing, next: bool) {
        if self.binding != Some((sid, binding)) || self.snapshot().is_none()
            || (self.deferred_queue.is_some() && self.pending.is_none()) { return; }
        self.theme_owned = false;
        let (reply, receipt) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        if nj_base::task::spawn_small("music-queue-add", move || {
            let rows = music::Session::capture(sid, binding).and_then(|session|
                session.complete_listing(listing, || worker_cancelled.load(Ordering::Acquire)));
            let _ = reply.send(rows);
            nj_machine::idle::invalidate();
        }) {
            self.additions.push_back((QueueLoad { receipt, cancelled, start: None }, next));
        } else {
            self.queue_failed = true;
        }
        nj_machine::idle::invalidate();
    }

    fn receive_additions(&mut self) {
        if self.pending.is_some() { return; }
        while let Some((pending, _)) = self.additions.front() {
            let response = match pending.receipt.try_recv() {
                Ok(response) => response,
                Err(TryRecvError::Disconnected) => None,
                Err(TryRecvError::Empty) => break,
            };
            let (_, next) = self.additions.pop_front().expect("pending track list addition");
            if let (Some((tracks, _)), Some(queue), None) = (response, self.queue.as_mut(), self.deferred_queue) {
                if next { queue.insert_next(tracks); } else { queue.append(tracks); }
                self.queue_revision = self.queue_revision.wrapping_add(1);
            } else {
                self.queue_failed = true;
            }
            nj_machine::idle::invalidate();
        }
    }

    pub(crate) fn seek_relative(&mut self, milliseconds: i64) {
        if let (Some(Ok(session)), Some(queue)) = (&self.active, &self.queue) {
            session.request_seek(milliseconds, queue.current().duration_ms.max(0) as u64);
        }
    }

    pub(crate) fn seek_to(&mut self, milliseconds: u64) {
        if let (Some(Ok(session)), Some(queue)) = (&self.active, &self.queue) {
            session.request_seek_to(milliseconds, queue.current().duration_ms.max(0) as u64);
        }
    }

    pub(crate) fn next(&mut self) { self.advance(Advance::Manual); }

    fn advance(&mut self, reason: Advance) {
        if self.pending.is_some() || self.deferred_queue.is_some() { return; }
        if self.queue.as_mut().is_some_and(|queue| queue.next(reason).is_some()) {
            self.start_current(true, false);
        }
    }

    pub(crate) fn previous(&mut self) {
        if self.active.is_none() || self.deferred_queue.is_some() { return; }
        if let Some((_, state)) = self.snapshot() {
            if state.position_ms <= 3000 {
                if let Some(queue) = &mut self.queue { queue.previous(); }
            }
            self.start_current(true, false);
        }
    }

    pub(crate) fn shuffle(&mut self) {
        if let Some(queue) = &mut self.queue {
            queue.toggle_shuffle();
            self.queue_revision = self.queue_revision.wrapping_add(1);
        }
        nj_machine::idle::invalidate();
    }

    pub(crate) fn repeat(&mut self) {
        if let Some(queue) = &mut self.queue { queue.cycle_repeat(); }
        nj_machine::idle::invalidate();
    }

    fn retire_session(&mut self) {
        if let Some(Ok(mut session)) = self.active.take() {
            session.report(&mut self.reporter, true);
            if let Some(worker) = session.worker.take() { self.retiring.push(worker); }
            // Drop asks the worker to stop and also pauses the device immediately.
        }
    }

    pub(crate) fn stop(&mut self) {
        self.theme_owned = false;
        if let (Some(Ok(session)), Some(queue)) = (&mut self.active, &self.queue) {
            session.update_report_queue(queue, self.queue_revision);
        }
        if self.queue.take().is_none() { return; }
        self.binding = None;
        self.group_owned = false;
        self.pending = None;
        self.additions.clear();
        self.deferred_queue = None;
        self.queue_failed = false;
        self.appended_while_loading.clear();
        self.retire_session();
        nj_machine::idle::invalidate();
    }

    pub(crate) fn tick(&mut self) {
        if self.binding.is_some_and(|(sid, binding)| music::binding(sid) != Some(binding)) {
            self.stop();
        }
        self.reap();
        self.receive_queue();
        self.receive_additions();
        if let Some(Ok(session)) = &mut self.active {
            if let Some(queue) = &self.queue { session.update_report_queue(queue, self.queue_revision); }
            session.report(&mut self.reporter, false);
        }
        if !self.group_owned && self.snapshot().is_some_and(|(_, state)| state.phase == Phase::Ended) {
            self.advance(Advance::Ended);
        }
    }

    fn receive_queue(&mut self) {
        let Some(pending) = &self.pending else { return; };
        let response = match pending.receipt.try_recv() {
            Ok(response) => response,
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => return,
        };
        let start = pending.start;
        self.pending = None;
        if let Some((tracks, selected)) = response {
            self.deferred_queue = None;
            if let Some(queue) = &mut self.queue {
                queue.replace(tracks, selected);
                if start.is_some_and(|start| start.shuffle) && queue.shuffle_enabled() {
                    queue.shuffle_all();
                }
                self.queue_revision = self.queue_revision.wrapping_add(1);
                queue.append(std::mem::take(&mut self.appended_while_loading));
            }
        } else {
            self.appended_while_loading.clear();
            self.queue_failed = true;
        }
        if let Some(start) = start {
            self.start_current(start.video_clear, start.paused);
        }
        nj_machine::idle::invalidate();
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
        self.reporter.shutdown(deadline);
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

fn classify(error: original_pcm::Error) -> Error {
    match error {
        original_pcm::Error::Unsupported => Error::Unsupported,
        original_pcm::Error::Open | original_pcm::Error::Read => Error::Network,
        original_pcm::Error::Cancelled => Error::Account,
        original_pcm::Error::InvalidFrame | original_pcm::Error::Decode => Error::Decode,
        original_pcm::Error::Output => Error::OutputUnavailable,
    }
}

fn play(mut stream: Input<'_>, tenure: &Tenure, resume_ms: u64) -> Result<(), Error> {
    if resume_ms != 0 {
        // Establish the original first-sample timestamp without opening the PCM output.
        // A resumed track must never briefly emit samples from its beginning.
        for _ in 0..64 {
            if stream.can_seek() { break; }
            if !tenure.valid() { return Err(Error::Account); }
            if !stream.advance(|_| Ok(())).map_err(classify)? { break; }
        }
        stream.seek_ms(resume_ms).map_err(classify)?;
    }
    let spec = stream.spec();
    let mut output = sdl::Output::open(spec, tenure)?;
    let frame_bytes = spec.frame_bytes();
    let limit = (spec.rate as usize / 5).max(1) * frame_bytes;
    let bytes_per_second = frame_bytes as u64 * u64::from(spec.rate);
    let mut submitted = 0u64;
    let mut base_ms = resume_ms;
    let mut active = false;
    let position = |base: u64, submitted: u64, queued: usize| base.saturating_add(
        submitted.saturating_sub(queued as u64).saturating_mul(1000) / bytes_per_second);
    let seek_requested = || tenure.shared.lock().seek.is_some();

    loop {
        if !tenure.valid() { return Err(Error::Account); }
        let request = {
            let mut live = tenure.shared.lock();
            let request = live.seek.take();
            if request.is_some() { live.seeking = request; }
            request
        };
        if let Some(target) = request {
            // Closing the old native queue drops only samples that were waiting
            // for playback. The same account, track, decoder format and report
            // continue across the seek.
            drop(output);
            tenure.shared.phase(Phase::Opening);
            stream.seek_ms(target).map_err(classify)?;
            output = sdl::Output::open(spec, tenure)?;
            submitted = 0;
            base_ms = target;
            active = false;
            tenure.shared.position(target);
        }

        let mut sink_error = None;
        let mut interrupted = false;
        let next = stream.advance(|mut pcm| {
            while !pcm.is_empty() {
                if !tenure.valid() {
                    sink_error = Some(Error::Account);
                    return Err(original_pcm::Error::Output);
                }
                if seek_requested() {
                    interrupted = true;
                    return Err(original_pcm::Error::Output);
                }
                let queued = output.queued();
                let available = (limit.saturating_sub(queued) / frame_bytes) * frame_bytes;
                let count = pcm.len().min(available);
                if count == 0 {
                    tenure.shared.position(position(base_ms, submitted, queued));
                    std::thread::sleep(Duration::from_millis(8));
                    continue;
                }
                if let Err(error) = output.queue(&pcm[..count]) {
                    sink_error = Some(error);
                    return Err(original_pcm::Error::Output);
                }
                if !active {
                    output.arm();
                    tenure.shared.phase(Phase::Active(spec));
                    active = true;
                }
                submitted += count as u64;
                pcm = &pcm[count..];
            }
            tenure.shared.position(position(base_ms, submitted, output.queued()));
            Ok(())
        });
        if interrupted { continue; }
        if let Some(landing) = stream.take_landed_ms() {
            tenure.shared.lock().seeking = None;
            base_ms = landing;
            tenure.shared.position(position(base_ms, submitted, output.queued()));
        }
        if stream.can_seek() {
            let changed = {
                let mut live = tenure.shared.lock();
                let changed = !live.seekable;
                live.seekable = true;
                changed
            };
            if changed { nj_machine::idle::invalidate(); }
        }
        match next {
            Ok(true) => {}
            Ok(false) => {
                if !active { return Err(Error::Decode); }
                while output.queued() != 0 && !seek_requested() {
                    if !tenure.valid() { return Err(Error::Account); }
                    tenure.shared.position(position(base_ms, submitted, output.queued()));
                    std::thread::sleep(Duration::from_millis(8));
                }
                if seek_requested() { continue; }
                tenure.shared.position(position(base_ms, submitted, output.queued()));
                return Ok(());
            }
            Err(error) => return Err(sink_error.unwrap_or_else(|| classify(error))),
        }
    }
}
