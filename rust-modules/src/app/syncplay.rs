//! Account-scoped SyncPlay state. Network input is reduced on the application thread; the
//! native playback adapter receives only a validated occurrence and scheduled transport effect.
use crate::catalog::ServerId;
use crate::jf::syncplay::{self, Clock, Command, CommandKind, Event, Group, PlayQueue, Status, View, Access, MediaItem};
use crate::jf::syncplay::worker::{Request, Update, Worker};

struct NativeLoad { sid: ServerId, item: MediaItem, occurrence: String, position_ns: i64 }

struct AudioQueue {
    group: String,
    enqueue: Option<bool>,
    response: std::sync::mpsc::Receiver<Option<(Vec<String>, usize)>>,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for AudioQueue {
    fn drop(&mut self) { self.cancelled.store(true, std::sync::atomic::Ordering::Release); }
}

enum PlaybackAction {
    Load(NativeLoad),
    Release,
    Transport { kind: CommandKind, position_ns: Option<i64> },
    Stop,
}

#[derive(Default)]
pub(super) struct Owner {
    worker: Option<Worker>,
    status: Status,
    correction_ms: u32,
    access: Access,
    probe_identity: Option<(ServerId, syncplay::Binding)>,
    probe_result: Option<std::sync::mpsc::Receiver<Option<Access>>>,
    halted: bool,
    local_stop_pending: bool,
    anchor: Option<(i64, i64, bool)>,
    groups: Vec<Group>,
    member: Option<Group>,
    queue: Option<PlayQueue>,
    clock: Option<Clock>,
    loading: Option<String>,
    loaded: Option<String>,
    expected_rk: Option<String>,
    audio: bool,
    initial_audio_seek: Option<u64>,
    audio_queue: Option<AudioQueue>,
    audio_projection: Option<Vec<crate::jf::music::Row>>,
    deferred: Option<NativeLoad>,
    ready: bool,
    correcting: bool,
    advance_pending: bool,
    pending: Option<Command>,
    last_command_ms: Option<i64>,
}

impl Owner {
    pub(super) fn view(&self) -> View<'_> {
        View { status: self.status, access: self.access, active: self.owns_playback(), has_queue: self.queue.as_ref().and_then(PlayQueue::current).is_some(), correction_ms: self.correction_ms(), round_trip_ms: self.clock.map(|clock| clock.round_trip_ms), groups: &self.groups, member: self.member.as_ref() }
    }

    pub(super) fn enabled(&self) -> bool { self.access != Access::Denied }

    fn discover(&mut self, sid: ServerId) {
        let Some(binding) = crate::jf::favorites::binding(sid) else { return };
        let identity = (sid, binding);
        if self.probe_identity != Some(identity) {
            self.access = Access::Denied;
            self.probe_identity = Some(identity);
            let (sender, receiver) = std::sync::mpsc::channel();
            self.probe_result = nj_base::task::spawn("jf-syncplay-policy", move || {
                let answer = syncplay::Seat::capture(sid, binding).ok().and_then(|seat| seat.access().ok());
                let _ = sender.send(answer);
            }).map(|_| receiver);
        }
        if let Some(receiver) = &self.probe_result {
            match receiver.try_recv() {
                Ok(access) => { self.access = access.unwrap_or(Access::Denied); self.probe_result = None;
                    if self.enabled() { nj_base::eventlog::log("syncplay: account access enabled"); }
                    nj_machine::idle::invalidate(); }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.probe_result = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {},
            }
        }
    }

    pub(super) fn open(&mut self, sid: ServerId) {
        let Some(binding) = crate::jf::favorites::binding(sid) else { self.status = Status::Failed; return };
        if self.worker.as_ref().is_some_and(|worker| worker.sid == sid && worker.binding == binding) {
            self.send(Request::List);
            return;
        }
        let access = self.access;
        let correction_ms = self.correction_ms;
        *self = Self { access, correction_ms, probe_identity: Some((sid, binding)), ..Default::default() };
        match Worker::start(sid, binding) {
            Ok(worker) => { self.worker = Some(worker); self.status = Status::Loading; }
            Err(_) => self.status = Status::Failed,
        }
        nj_machine::idle::invalidate();
    }

    fn correction_ms(&self) -> u32 { if self.correction_ms == 0 { 250 } else { self.correction_ms } }
    pub(super) fn set_correction(&mut self, millis: u32) { if [150, 250, 500, 1000].contains(&millis) { self.correction_ms = millis; nj_machine::idle::invalidate(); } }

    pub(super) fn member(&self) -> bool { self.member.is_some() }
    pub(super) fn owns_playback(&self) -> bool { self.member() && self.loaded.is_some() }
    pub(super) fn ready(&self) -> bool { self.ready }
    pub(super) fn owns_audio(&self) -> bool { self.owns_playback() && self.audio }

    fn send(&mut self, request: Request) -> bool {
        if self.worker.as_ref().is_some_and(|worker| worker.send(request)) { return true; }
        self.status = Status::Failed;
        nj_machine::idle::invalidate();
        false
    }

    pub(super) fn create(&mut self, name: String) { if self.access == Access::Create && !self.member() { self.send(Request::Create(name)); } }
    pub(super) fn join(&mut self, group: String) {
        if self.access != Access::Denied && !self.member() && self.groups.iter().any(|candidate| candidate.group_id == group) { self.send(Request::Join(group)); }
    }
    pub(super) fn leave(&mut self) { if self.member() { self.send(Request::Leave); } }

    pub(super) fn halt(&mut self) {
        if self.owns_playback() && self.send(Request::IgnoreWait(true)) {
            self.halted = true;
            self.clear_occurrence();
            self.local_stop_pending = true;
        }
    }

    pub(super) fn resume_group(&mut self) {
        if self.owns_playback() || !self.member() || !self.send(Request::IgnoreWait(false)) { return; }
        self.halted = false;
        let current = self.queue.as_ref().and_then(PlayQueue::current).cloned();
        if let Some(current) = current {
            let occurrence = current.playlist_item_id;
            if self.send(Request::Describe { occurrence: occurrence.clone(), item_id: current.item_id }) { self.loading = Some(occurrence); }
        }
    }

    /// A Play pressed while in a group starts a server-owned queue. The native engine must
    /// wait for the corresponding occurrence to arrive through the socket before loading.
    pub(super) fn play(&mut self, sid: ServerId, rk: &str, position_ns: i64) -> bool {
        if !self.member() { return false; }
        self.audio_queue = None;
        if self.worker.as_ref().is_some_and(|worker| worker.sid == sid) {
            if let Some(item) = crate::jf::ids::guid_of_key(rk) {
                if self.halted && self.send(Request::IgnoreWait(false)) { self.halted = false; }
                self.send(Request::SetQueue { items: vec![item], index: 0, position_ticks: position_ns.max(0) / 100 });
            }
        }
        true
    }

    pub(super) fn play_video_queue(&mut self, sid: ServerId, rows: &[crate::catalog::QueueRow]) -> bool {
        if !self.member() { return false; }
        self.audio_queue = None;
        if self.worker.as_ref().is_some_and(|worker| worker.sid == sid) {
            if let Some(items) = rows.iter().map(|row| crate::jf::ids::guid_of_key(&row.rk)).collect::<Option<Vec<_>>>() {
                if self.halted && self.send(Request::IgnoreWait(false)) { self.halted = false; }
                self.send(Request::SetQueue { items, index: 0, position_ticks: 0 });
            }
        }
        true
    }

    pub(super) fn play_audio(&mut self, sid: ServerId, binding: syncplay::Binding, row: crate::jf::music::Row, source: crate::player::music::QueueSource) -> bool {
        if !self.member() { return false; }
        if !self.worker.as_ref().is_some_and(|worker| worker.sid == sid && worker.binding == binding) { return true; }
        if self.halted && self.send(Request::IgnoreWait(false)) { self.halted = false; }
        let group = self.member.as_ref().map(|group| group.group_id.clone()).unwrap_or_default();
        use crate::player::music::QueueSource;
        if let QueueSource::Resume { position_ms } = source {
            self.audio_queue = None;
            if let Some(item) = crate::jf::ids::guid_of(row.id) {
                let milliseconds = position_ms.min(row.duration_ms.max(1) as u64 - 1);
                self.send(Request::SetQueue { items: vec![item], index: 0,
                    position_ticks: (milliseconds as i64).saturating_mul(10_000) });
            }
            return true;
        }
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        let (reply, response) = std::sync::mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancelled);
        let task = nj_base::task::spawn_small("syncplay-audio-queue", move || {
            let is_cancelled = || flag.load(Ordering::Acquire);
            let result = crate::jf::music::Session::capture(sid, binding).and_then(|session| {
                let (mut rows, index) = match source {
                    QueueSource::Single | QueueSource::Resume { .. } => (vec![row], 0),
                    QueueSource::CapturedRows(rows) => (rows, 0),
                    QueueSource::Listing { listing, .. } if listing.uses_instant_mix() => (session.instant_mix(row.id)?, 0),
                    QueueSource::Listing { listing, query } => session.queue_with_options(listing, &row, query, is_cancelled)?,
                    QueueSource::ListingSuffix { listing, query } => session.queue_suffix(listing, &row, query, is_cancelled)?,
                    QueueSource::WholeListing { listing, shuffle } => {
                        let (mut rows, index) = session.complete_listing(listing, is_cancelled)?;
                        if shuffle {
                            use std::hash::{BuildHasher, RandomState};
                            let seed = RandomState::new();
                            rows.sort_by_cached_key(|row| (seed.hash_one((row.id, row.position)), row.position));
                        }
                        (rows, index)
                    }
                };
                if is_cancelled() || crate::jf::music::binding(sid) != Some(binding) { return None; }
                let items = rows.drain(..).map(|row| crate::jf::ids::guid_of(row.id)).collect::<Option<Vec<_>>>()?;
                (!items.is_empty() && index < items.len()).then_some((items, index))
            });
            let _ = reply.send(result);
            nj_machine::idle::invalidate();
        });
        self.audio_queue = task.then_some(AudioQueue { group, enqueue: None, response, cancelled });
        if !task { self.status = Status::Failed; }
        true
    }

    fn poll_audio_queue(&mut self) {
        let Some(queue) = &self.audio_queue else { return };
        if !self.in_group(&queue.group) { self.audio_queue = None; return; }
        let result = match queue.response.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
        };
        let enqueue = queue.enqueue;
        self.audio_queue = None;
        if let Some((items, index)) = result {
            if let Some(next)=enqueue { self.send(Request::Enqueue{items,next}); }
            else { self.send(Request::SetQueue { items, index, position_ticks: 0 }); }
        }
        else { self.status = Status::Failed; }
    }

    pub(super) fn select_audio(&mut self, index: usize) {
        if !self.owns_audio() { return; }
        if let Some(occurrence)=self.queue.as_ref().and_then(|queue| queue.playlist.get(index)).map(|item| item.playlist_item_id.clone()) {
            self.send(Request::Select(occurrence));
        }
    }

    pub(super) fn enqueue_audio(&mut self, row: &crate::jf::music::Row, next: bool) {
        if self.owns_audio() {
            if let Some(id)=crate::jf::ids::guid_of(row.id) { self.send(Request::Enqueue {items:vec![id],next}); }
        }
    }

    pub(super) fn enqueue_audio_listing(&mut self, sid: ServerId, binding: syncplay::Binding, listing: crate::jf::music::Listing, next: bool) {
        if !self.owns_audio() || !self.worker.as_ref().is_some_and(|worker| worker.sid==sid && worker.binding==binding) { return; }
        let Some(group)=self.member.as_ref().map(|group|group.group_id.clone()) else {return};
        use std::sync::{Arc,atomic::{AtomicBool,Ordering}};
        let (reply,response)=std::sync::mpsc::channel();
        let cancelled=Arc::new(AtomicBool::new(false)); let flag=Arc::clone(&cancelled);
        let task=nj_base::task::spawn_small("syncplay-audio-enqueue",move || {
            let is_cancelled=||flag.load(Ordering::Acquire);
            let result=crate::jf::music::Session::capture(sid,binding).and_then(|session| {
                let (rows,_)=session.complete_listing(listing,is_cancelled)?;
                if is_cancelled() || crate::jf::music::binding(sid)!=Some(binding) {return None;}
                let items=rows.into_iter().map(|row|crate::jf::ids::guid_of(row.id)).collect::<Option<Vec<_>>>()?;
                (!items.is_empty()).then_some((items,0))
            });
            let _=reply.send(result); nj_machine::idle::invalidate();
        });
        self.audio_queue=task.then_some(AudioQueue {group,enqueue:Some(next),response,cancelled});
        if !task {self.status=Status::Failed;}
    }

    pub(super) fn clear_audio_queue(&mut self) { if self.owns_audio() { self.send(Request::ClearQueue); } }

    pub(super) fn shuffle_audio(&mut self) {
        if self.owns_audio() { if let Some(queue)=&self.queue { self.send(Request::Shuffle(queue.shuffle_mode!="Shuffle")); } }
    }

    pub(super) fn repeat_audio(&mut self) {
        if self.owns_audio() { if let Some(queue)=&self.queue {
            let mode=match queue.repeat_mode.as_str() {"RepeatAll"=>"RepeatOne","RepeatOne"=>"RepeatNone",_=>"RepeatAll"};
            self.send(Request::Repeat(mode));
        } }
    }

    pub(super) fn repeat_video(&mut self, mode: crate::catalog::VideoRepeat) -> bool {
        if !self.member() { return false; }
        if self.owns_playback() && !self.audio { self.send(Request::Repeat(mode.as_str())); }
        true
    }

    fn describe_audio_queue(&mut self) {
        if let Some(queue)=&self.queue { self.send(Request::DescribeAudioQueue(queue.playlist.clone())); }
    }

    pub(super) fn transport(&mut self, kind: CommandKind, position_ns: Option<i64>) -> bool {
        if !self.owns_playback() { return false; }
        self.send(Request::Transport { kind, position_ticks: position_ns.map(|position| position.max(0) / 100) });
        true
    }

    pub(super) fn advance(&mut self, previous: bool) -> bool {
        if !self.owns_playback() { return false; }
        if !self.advance_pending {
            if let Some(occurrence) = self.loaded.clone() { self.advance_pending = self.send(Request::Advance { occurrence, previous }); }
        }
        true
    }

    /// EOS is different from the viewer's Next button: the final non-repeating
    /// group occurrence stops the entire group instead of waiting forever.
    pub(super) fn finish_occurrence(&mut self) -> bool {
        if !self.owns_playback() { return false; }
        if self.queue.as_ref().is_some_and(PlayQueue::ends_without_repeat) {
            if !self.advance_pending {
                self.advance_pending = self.send(Request::Transport { kind: CommandKind::Stop, position_ticks: None });
            }
            true
        } else { self.advance(false) }
    }

    pub(super) fn report_readiness(&mut self, buffering: bool, position_ns: i64, playing: bool) {
        let Some(occurrence) = self.loaded.clone() else { return };
        if self.clock.is_none() || self.ready == !buffering { return; }
        if self.send(Request::Readiness { buffering, occurrence, position_ticks: position_ns.max(0) / 100, playing }) {
            self.ready = !buffering;
            nj_base::eventlog::log(&format!("syncplay: local {} position_ns={position_ns}", if buffering { "buffering" } else { "ready" }));
        }
    }

    pub(super) fn abort(&mut self) {
        self.leave();
        self.worker = None;
        self.clear_member();
        self.status = Status::Failed;
        nj_machine::idle::invalidate();
    }

    fn clear_member(&mut self) {
        self.member = None;
        self.audio_queue = None;
        self.queue = None;
        self.clock = None;
        self.halted = false;
        self.anchor = None;
        self.clear_occurrence();
    }

    fn clear_occurrence(&mut self) {
        self.loading = None;
        self.loaded = None;
        self.expected_rk = None;
        self.audio = false;
        self.initial_audio_seek = None;
        self.audio_projection = None;
        self.deferred = None;
        self.ready = false;
        self.correcting = false;
        self.advance_pending = false;
        self.pending = None;
        self.last_command_ms = None;
    }

    fn in_group(&self, id: &str) -> bool { self.member.as_ref().is_some_and(|group| group.group_id == id) }

    fn reduce(&mut self, update: Update, effects: &mut Vec<PlaybackAction>) {
        match update {
            Update::Access(access) => self.access = access,
            Update::Groups(groups) => { self.groups = groups; self.status = Status::Ready; }
            Update::Clock(clock) => self.clock = Some(clock),
            Update::Event(event) => match event {
                Event::Joined(group) => {
                    if !self.in_group(&group.group_id) {
                        if self.owns_playback() { effects.push(PlaybackAction::Stop); }
                        self.clear_member();
                    }
                    self.member = Some(group);
                    self.status = Status::Ready;
                    nj_base::eventlog::log("syncplay: joined group");
                }
                Event::Left { group_id } if self.in_group(&group_id) => {
                    if self.owns_playback() { effects.push(PlaybackAction::Stop); }
                    self.clear_member();
                    nj_base::eventlog::log("syncplay: left group");
                    self.send(Request::List);
                }
                Event::Participants { group_id, user, joined } if self.in_group(&group_id) => {
                    if let Some(group) = &mut self.member {
                        if joined && !group.participants.contains(&user) { group.participants.push(user); }
                        else if !joined { group.participants.retain(|name| name != &user); }
                    }
                }
                Event::State { group_id, state, .. } if self.in_group(&group_id) => {
                    if let Some(group) = &mut self.member { group.state = state; }
                }
                Event::Queue { group_id, queue } if self.in_group(&group_id) => {
                    if let Some(when) = syncplay::parse_utc_ms(&queue.last_update) {
                        self.anchor = Some((queue.start_position_ticks, when, queue.is_playing));
                    }
                    let changed = self.queue.as_ref().and_then(PlayQueue::current) != queue.current();
                    let restart = self.queue.as_ref().is_some_and(|old| queue.restarts_same_occurrence(old));
                    let describing_same = queue.current().is_some_and(|item| self.loading.as_deref() == Some(item.playlist_item_id.as_str())
                        || self.deferred.as_ref().is_some_and(|load| load.occurrence == item.playlist_item_id));
                    let reload = changed || (restart && !describing_same);
                    let projection_changed = self.queue.as_ref().is_none_or(|old| old.playlist!=queue.playlist || old.repeat_mode!=queue.repeat_mode || old.shuffle_mode!=queue.shuffle_mode);
                    if reload {
                        if self.owns_playback() { effects.push(if queue.current().is_some() { PlaybackAction::Release } else { PlaybackAction::Stop }); }
                        self.clear_occurrence();
                        if restart {
                            self.last_command_ms = syncplay::parse_utc_ms(&queue.last_update);
                        }
                        if let Some(current) = queue.current().filter(|_| !self.halted) {
                            let occurrence = current.playlist_item_id.clone();
                            if self.send(Request::Describe { occurrence: occurrence.clone(), item_id: current.item_id.clone() }) {
                                self.loading = Some(occurrence);
                            }
                        }
                    }
                    self.queue = Some(queue);
                    if !reload && projection_changed && self.audio { self.describe_audio_queue(); }
                }
                Event::Command(command) if self.in_group(&command.group_id) => {
                    let current = self.queue.as_ref().and_then(PlayQueue::current);
                    if (command.command == CommandKind::Stop || current.is_some_and(|item| item.playlist_item_id == command.playlist_item_id))
                        && syncplay::parse_utc_ms(&command.emitted_at).is_some_and(|at| self.last_command_ms.is_none_or(|last| at >= last)) {
                        self.last_command_ms = syncplay::parse_utc_ms(&command.emitted_at);
                        if let (Some(ticks), Some(when)) = (command.position_ticks, syncplay::parse_utc_ms(&command.when)) {
                            let playing = command.command == CommandKind::Unpause;
                            self.anchor = Some((ticks, when, playing));
                        }
                        if !self.halted { self.pending = Some(command); }
                    }
                }
                Event::Rejected { .. } => self.status = Status::Failed,
                _ => {},
            },
            Update::Item { occurrence, item } if self.loading.as_ref() == Some(&occurrence) => {
                let Some(worker) = &self.worker else { return };
                let Some(queue) = &self.queue else { return };
                self.loading = None;
                self.loaded = Some(occurrence.clone());
                self.audio = matches!(&item, MediaItem::Audio(_));
                self.expected_rk = Some(match &item {
                    MediaItem::Video(item) => item.rating_key.clone(),
                    MediaItem::Audio(row) => row.id.to_string(),
                });
                self.ready = false;
                let ticks = match (self.anchor, self.clock) {
                    (Some((ticks, when, true)), Some(clock)) => ticks.saturating_add(clock.now_ms().saturating_sub(when).max(0).saturating_mul(10_000)),
                    (Some((ticks, _, false)), _) => ticks,
                    _ => queue.start_position_ticks,
                };
                effects.push(PlaybackAction::Load(NativeLoad { sid: worker.sid, item, occurrence, position_ns: ticks.saturating_mul(100) }));
                if self.audio { self.describe_audio_queue(); }
            }
            Update::AudioRows {playlist,rows} => {
                if self.audio && self.queue.as_ref().is_some_and(|queue| queue.playlist==playlist) { self.audio_projection=Some(rows); }
            }
            Update::Item { .. } => {}, // A response for an occurrence the server has already replaced.
            Update::Refused(_) => {
                self.advance_pending = false;
                if self.loading.is_some() {
                    nj_base::eventlog::log("syncplay: media lookup refused");
                    self.abort(); effects.push(PlaybackAction::Stop);
                } else { self.status = Status::Failed; }
            }
            Update::Disconnected(_) => {
                if self.owns_playback() { effects.push(PlaybackAction::Stop); }
                self.worker = None;
                self.clear_member();
                self.status = Status::Failed;
            }
        }
        nj_machine::idle::invalidate();
    }

    fn poll(&mut self) -> Vec<PlaybackAction> {
        let mut effects = Vec::new();
        if std::mem::take(&mut self.local_stop_pending) { effects.push(PlaybackAction::Stop); }
        if self.worker.as_ref().is_some_and(|worker| crate::catalog::current_server() != worker.sid
            || crate::jf::favorites::binding(worker.sid) != Some(worker.binding)) {
            if self.owns_playback() { effects.push(PlaybackAction::Stop); }
            *self = Self::default();
            return effects;
        }
        for _ in 0..32 {
            let Some(worker) = &self.worker else { break };
            match worker.receive() {
                Ok(Some(update)) => self.reduce(update, &mut effects),
                Ok(None) => break,
                Err(error) => { self.reduce(Update::Disconnected(error), &mut effects); break; }
            }
        }
        self.poll_audio_queue();
        if let (Some(clock), Some(command)) = (self.clock, self.pending.as_ref()) {
            if (self.ready || command.command == CommandKind::Stop) && due(command, clock.now_ms()) {
                let command = self.pending.take().unwrap();
                let position_ns = target_ns(&command, clock.now_ms());
                if command.command == CommandKind::Stop { self.clear_occurrence(); }
                if command.command == CommandKind::Seek { self.ready = false; }
                nj_base::eventlog::log(&format!("syncplay: command {:?} position_ns={}", command.command, position_ns.unwrap_or(-1)));
                effects.push(PlaybackAction::Transport { kind: command.command, position_ns });
            }
        }
        effects
    }
}

/// Land group effects through the existing native player entry points. This runs immediately
/// after the frame's native pump, before ordinary EOS/Up Next can choose a local successor.
pub(super) fn tick(app: &mut super::App) {
    use crate::player::{lifecycle::set_transport_paused, PlaybackState};
    use super::{bridge, playback};
    app.bridge.syncplay.discover(crate::catalog::current_server());
    let mut effects = app.bridge.syncplay.poll();
    if let Some(load) = app.bridge.syncplay.deferred.take() { effects.insert(0, PlaybackAction::Load(load)); }
    for effect in effects {
        match effect {
            PlaybackAction::Load(load) => {
                if app.bridge.syncplay.loaded.as_ref() != Some(&load.occurrence) { continue; }
                let mounted = bridge::player(&app.pages).is_some();
                if !super::content::clear_engine_for_play(&mut app.player.session, &mut app.adapters.player, mounted) {
                    app.bridge.syncplay.deferred = Some(load);
                    continue;
                }
                let item = match load.item {
                    MediaItem::Audio(row) => {
                        let Some(binding) = crate::jf::music::binding(load.sid) else {
                            app.bridge.syncplay.abort(); stop(app); continue;
                        };
                        let page = crate::screens::music::Page::Playing(Box::new(row.clone()));
                        app.bridge.music.start_group(load.sid, binding, row, true);
                        app.bridge.syncplay.initial_audio_seek = (load.position_ns > 0).then_some((load.position_ns / 1_000_000) as u64);
                        if !matches!(app.route(), crate::screens::registry::AppArg::Music { page: crate::screens::music::Page::Playing(_), .. }) {
                            bridge::nav_push(&mut app.pages, crate::screens::registry::AppArg::Music { sid: load.sid, binding: Some(binding), page });
                        }
                        continue;
                    }
                    MediaItem::Video(item) if matches!(item.kind.as_str(), "movie" | "episode" | "clip") => item,
                    MediaItem::Video(_) => { app.bridge.syncplay.abort(); stop(app); continue; }
                };
                app.bridge.music.stop_group();
                let row = crate::catalog_fetch::parse_item(&item, load.sid);
                let context = playback::movie_ctx(&row);
                if !crate::route::request_play_movie(&mut app.player.session, app.bridge.metadata_mut(), &row, &context, load.position_ns) {
                    app.bridge.syncplay.abort(); stop(app); continue;
                }
                app.bridge.metadata_mut().run(crate::stores::metadata::MetadataCmd::RetirePlaying);
                app.bridge.metadata_mut().run(crate::stores::metadata::MetadataCmd::RequestDetail { sid: load.sid, rk: row.rk.clone() });
                playback::start_playback(&mut app.player.session, &mut app.adapters.player, load.position_ns,
                    if mounted { playback::Origin::Unchanged } else { playback::Origin::Here },
                    playback::HUD_LINGER_MS, None, &mut app.pages, &mut app.bridge);
            }
            PlaybackAction::Release => {
                app.bridge.music.stop_group();
                playback::close_player_overlays(&mut app.pages);
                crate::player::stop_bufferfeed(&mut app.player.session, &mut app.adapters.player);
            }
            PlaybackAction::Stop | PlaybackAction::Transport { kind: CommandKind::Stop, .. } => stop(app),
            PlaybackAction::Transport { kind, position_ns } => {
                let pause = kind != CommandKind::Unpause;
                if app.bridge.syncplay.audio {
                    app.bridge.music.pause(Some(pause));
                    if let Some(position) = position_ns {
                        let target = (position.max(0) / 1_000_000) as u64;
                        let drift = app.bridge.music.snapshot().map(|(_, snapshot)| snapshot.position_ms.abs_diff(target)).unwrap_or(u64::MAX);
                        if kind == CommandKind::Seek || drift > u64::from(app.bridge.syncplay.correction_ms()) {
                            app.bridge.syncplay.correcting = kind != CommandKind::Seek;
                            app.bridge.music.seek_to(target);
                        }
                    }
                    continue;
                }
                set_transport_paused(&mut app.adapters.player, pause);
                if let Some(position) = position_ns {
                    let drift = crate::player::playpos_ns().abs_diff(position);
                    if kind == CommandKind::Seek || drift > u64::from(app.bridge.syncplay.correction_ms()) * 1_000_000 {
                        app.bridge.syncplay.correcting = kind != CommandKind::Seek;
                        if pause { playback::commit_seek(position, &mut app.repause_at); }
                        else { playback::request_seek(position); }
                    }
                }
            }
        }
    }
    let group_neighbours = if app.bridge.syncplay.owns_playback() && !app.bridge.syncplay.audio {
        app.bridge.syncplay.queue.as_ref().and_then(|queue| {
            queue.current()?;
            let index = usize::try_from(queue.playing_item_index).ok()?;
            Some((index > 0, index + 1 < queue.playlist.len()))
        })
    } else { None };
    crate::route::set_group_video_neighbours(&mut app.player.session, group_neighbours);
    if !app.bridge.syncplay.owns_playback() || app.bridge.syncplay.deferred.is_some() { return; }
    if app.bridge.syncplay.audio {
        if let Some(rows)=app.bridge.syncplay.audio_projection.take() {
            if let Some(queue)=&app.bridge.syncplay.queue {
                let repeat=match queue.repeat_mode.as_str() {"RepeatOne"=>crate::player::music::Repeat::One,"RepeatAll"=>crate::player::music::Repeat::All,_=>crate::player::music::Repeat::Off};
                if let Ok(index)=usize::try_from(queue.playing_item_index) {
                    app.bridge.music.project_group_queue(rows,index,queue.shuffle_mode=="Shuffle",repeat);
                }
            }
        }
        tick_audio(app); return;
    }
    if let Some(queue) = &app.bridge.syncplay.queue {
        crate::route::set_video_repeat(&mut app.player.session, crate::catalog::VideoRepeat::from_server(&queue.repeat_mode));
    }
    let state = crate::player::state(&app.player.session);
    if state == PlaybackState::Error {
        app.bridge.syncplay.abort(); stop(app); return;
    }
    // Feed the first picture, then hold the clock until the server schedules a shared start.
    let correct_item = app.bridge.syncplay.expected_rk.as_ref().is_some_and(|rk| *rk == crate::route::cur_rk(&app.player.session));
    let landed = correct_item && state == PlaybackState::Playing && crate::player::frames() > 0 && crate::player::seek_pending() < 0;
    if app.bridge.syncplay.correcting {
        if landed { app.bridge.syncplay.correcting = false; }
        return;
    }
    if landed && !app.bridge.syncplay.ready() {
        if set_transport_paused(&mut app.adapters.player, true) {
            app.bridge.syncplay.report_readiness(false, crate::player::playpos_ns(), false);
        }
    } else if app.bridge.syncplay.ready() && matches!(state, PlaybackState::Buffering | PlaybackState::Seeking) {
        app.bridge.syncplay.report_readiness(true, crate::player::playpos_ns(), !crate::player::lifecycle::viewer_paused());
    }
}

fn tick_audio(app: &mut super::App) {
    use crate::player::music::Phase;
    let Some((row, state)) = app.bridge.music.snapshot() else { return };
    if app.bridge.syncplay.expected_rk.as_deref() != Some(row.id.to_string().as_str()) { return; }
    if matches!(state.phase, Phase::Failed(_)) {
        app.bridge.syncplay.abort(); stop(app); return;
    }
    if state.phase == Phase::Ended {
        app.bridge.syncplay.finish_occurrence();
        return;
    }
    if let Some(target) = app.bridge.syncplay.initial_audio_seek {
        if state.seekable {
            app.bridge.music.seek_to(target);
            app.bridge.syncplay.initial_audio_seek = None;
        } else if matches!(state.phase, Phase::Active(_)) && state.position_ms > 0 {
            app.bridge.syncplay.abort(); stop(app);
        }
        return;
    }
    let landed = app.bridge.music.group_ready();
    if app.bridge.syncplay.correcting {
        if landed { app.bridge.syncplay.correcting = false; }
        return;
    }
    let position_ns = i64::try_from(state.position_ms.saturating_mul(1_000_000)).unwrap_or(i64::MAX);
    if landed && !app.bridge.syncplay.ready() {
        app.bridge.music.pause(Some(true));
        app.bridge.syncplay.report_readiness(false, position_ns, false);
    } else if app.bridge.syncplay.ready() && !landed {
        app.bridge.syncplay.report_readiness(true, position_ns, !state.paused);
    }
}

fn stop(app: &mut super::App) {
    if app.bridge.music.stop_group() && matches!(app.route(), crate::screens::registry::AppArg::Music { page: crate::screens::music::Page::Playing(_), .. }) {
        super::bridge::nav_pop(&mut app.pages);
    }
    if super::bridge::player(&app.pages).is_some() {
        super::playback::exit_player(&mut app.player.session, &mut app.adapters.player, &mut app.refresh_hubs_at, &mut app.pages);
    } else { crate::player::stop_bufferfeed(&mut app.player.session, &mut app.adapters.player); }
}

fn due(command: &Command, remote_now_ms: i64) -> bool {
    syncplay::parse_utc_ms(&command.when).is_some_and(|when| remote_now_ms >= when)
}

fn target_ns(command: &Command, remote_now_ms: i64) -> Option<i64> {
    let position = command.position_ticks?.saturating_mul(100);
    if command.command != CommandKind::Unpause { return Some(position); }
    let when = syncplay::parse_utc_ms(&command.when)?;
    Some(position.saturating_add(remote_now_ms.saturating_sub(when).max(0).saturating_mul(1_000_000)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_unpause_compensates_elapsed_server_time_but_pause_does_not() {
        let mut command = Command { group_id: "group".into(), playlist_item_id: "occurrence".into(),
            when: "2026-01-01T00:00:00Z".into(), emitted_at: "2025-12-31T23:59:59Z".into(),
            position_ticks: Some(20_000_000), command: CommandKind::Unpause };
        let when = syncplay::parse_utc_ms(&command.when).unwrap();
        assert!(!due(&command, when - 1));
        assert!(due(&command, when + 150));
        assert_eq!(target_ns(&command, when + 150), Some(2_150_000_000));
        command.command = CommandKind::Pause;
        assert_eq!(target_ns(&command, when + 150), Some(2_000_000_000));
    }
}
