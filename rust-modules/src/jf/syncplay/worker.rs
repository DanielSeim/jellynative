//! The persistent socket, all blocking HTTP operations, and group heartbeat live on one worker.
//! Its bounded channels keep the GPU thread responsive even if a server stops answering.
use super::{Access, Binding, Clock, CommandKind, Connection, Error, Event, Group, MediaItem, QueueItem, Seat};
use crate::catalog::ServerId;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(100);
const CLOCK_INTERVAL: Duration = Duration::from_secs(30);

pub(crate) enum Request {
    List,
    Create(String),
    Join(String),
    Leave,
    IgnoreWait(bool),
    SetQueue { items: Vec<String>, index: usize, position_ticks: i64 },
    Transport { kind: CommandKind, position_ticks: Option<i64> },
    Readiness { buffering: bool, occurrence: String, position_ticks: i64, playing: bool },
    Advance { occurrence: String, previous: bool },
    Describe { occurrence: String, item_id: String },
    DescribeAudioQueue(Vec<QueueItem>),
    Select(String),
    Enqueue { items: Vec<String>, next: bool },
    ClearQueue,
    Shuffle(bool),
    Repeat(&'static str),
}

pub(crate) enum Update {
    Access(Access),
    Groups(Vec<Group>),
    Clock(Clock),
    Event(Event),
    Item { occurrence: String, item: MediaItem },
    AudioRows { playlist: Vec<QueueItem>, rows: Vec<crate::jf::music::Row> },
    Refused(Error),
    Disconnected(Error),
}

pub(crate) struct Worker {
    pub sid: ServerId,
    pub binding: Binding,
    requests: SyncSender<Request>,
    updates: Receiver<Update>,
}

impl Worker {
    pub(crate) fn start(sid: ServerId, binding: Binding) -> Result<Self, Error> {
        let seat = Seat::capture(sid, binding)?;
        let (requests, input) = mpsc::sync_channel(32);
        let (output, updates) = mpsc::sync_channel(128);
        if !nj_base::task::spawn_small("jf-syncplay", move || {
            if let Err(error) = run(seat, input, &output) {
                let _ = output.try_send(Update::Disconnected(error));
            }
        }) { return Err(Error::Transport); }
        Ok(Self { sid, binding, requests, updates })
    }

    pub(crate) fn send(&self, request: Request) -> bool { self.requests.try_send(request).is_ok() }

    pub(crate) fn receive(&self) -> Result<Option<Update>, Error> {
        match self.updates.try_recv() {
            Ok(update) => Ok(Some(update)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(Error::Transport),
        }
    }
}

fn publish(out: &SyncSender<Update>, update: Update) -> Result<(), Error> {
    out.try_send(update).map_err(|_| Error::Transport)
}

fn request(connection: &mut Connection, value: Request, out: &SyncSender<Update>) -> Result<(), Error> {
    match value {
        Request::List => publish(out, Update::Groups(connection.list()?)),
        Request::Create(name) => connection.create(&name).map(|_| ()),
        Request::Join(group) => connection.join(&group),
        Request::Leave => connection.leave(),
        Request::IgnoreWait(ignore) => connection.ignore_wait(ignore),
        Request::SetQueue { items, index, position_ticks } => connection.set_new_queue(&items, index, position_ticks),
        Request::Transport { kind, position_ticks } => connection.transport(kind, position_ticks),
        Request::Readiness { buffering, occurrence, position_ticks, playing } => connection.readiness(buffering, &occurrence, position_ticks, playing),
        Request::Advance { occurrence, previous } => connection.advance(&occurrence, previous),
        Request::Describe { occurrence, item_id } => publish(out, Update::Item { occurrence, item: connection.item(&item_id)? }),
        Request::DescribeAudioQueue(playlist) => { let rows = connection.audio_rows(&playlist)?; publish(out,Update::AudioRows{playlist,rows}) },
        Request::Select(occurrence) => connection.select_occurrence(&occurrence),
        Request::Enqueue {items,next} => connection.enqueue(&items,next),
        Request::ClearQueue => connection.clear_queue(),
        Request::Shuffle(enabled) => connection.shuffle_mode(enabled),
        Request::Repeat(mode) => connection.repeat_mode(mode),
    }
}

fn run(seat: Seat, input: Receiver<Request>, out: &SyncSender<Update>) -> Result<(), Error> {
    let access = seat.access()?;
    publish(out, Update::Access(access))?;
    if access == Access::Denied { return Err(Error::Denied); }
    publish(out, Update::Groups(seat.list()?))?;
    let mut connection = seat.open()?;
    let mut group = None::<String>;
    let mut refresh_at = Instant::now();
    let result = loop {
        match input.try_recv() {
            Ok(value) => match request(&mut connection, value, out) {
                Ok(()) => {},
                Err(Error::Changed) => break Err(Error::Changed),
                Err(error) => if let Err(error) = publish(out, Update::Refused(error)) { break Err(error); },
            },
            Err(TryRecvError::Disconnected) => break Ok(()),
            Err(TryRecvError::Empty) => {},
        }
        if group.is_some() && Instant::now() >= refresh_at {
            match connection.sync_clock().and_then(|clock| publish(out, Update::Clock(clock))) {
                Ok(()) => refresh_at = Instant::now() + CLOCK_INTERVAL,
                Err(error) => break Err(error),
            }
        }
        match connection.poll(POLL) {
            Ok(Some(event)) => {
                match &event {
                    Event::Joined(joined) => { group = Some(joined.group_id.clone()); refresh_at = Instant::now(); }
                    Event::Left { group_id } if group.as_ref() == Some(group_id) => { group = None; }
                    _ => {},
                }
                if let Err(error) = publish(out, Update::Event(event)) { break Err(error); }
            }
            Ok(None) => {},
            Err(error) => break Err(error),
        }
    };
    if group.is_some() { let _ = connection.leave(); }
    result
}
