//! Jellyfin 10.11 SyncPlay v1 control and feedback planes. The server owns group and queue
//! membership; commands describe a stable playlist occurrence, never an item ordinal alone.
//! The socket and all REST requests use one captured viewer/device identity for their lifetime.

use super::signed_in::{RequestError, SignedIn};
use crate::{catalog::ServerId, http::Method};
use nj_net::net::websocket::WebSocket;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// Account-validated media with the original audio metadata preserved for the PCM path.
pub(crate) enum MediaItem {
    Video(Box<crate::catalog::Metadata>),
    Audio(super::music::Row),
}

pub(crate) mod worker;

pub(crate) type Binding = (u32, u32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Error { Changed, Denied, Transport, Protocol, Clock }

impl From<RequestError> for Error {
    fn from(error: RequestError) -> Self {
        match error {
            RequestError::Changed => Self::Changed,
            RequestError::Refused => Self::Denied,
            RequestError::Unavailable => Self::Transport,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Status { #[default] Idle, Loading, Ready, Failed }

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Access { #[default] Denied, Join, Create }

#[derive(Clone, Copy)]
pub(crate) struct View<'a> {
    pub status: Status,
    pub access: Access,
    pub active: bool,
    pub has_queue: bool,
    pub correction_ms: u32,
    pub round_trip_ms: Option<i64>,
    pub groups: &'a [Group],
    pub member: Option<&'a Group>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Group {
    pub group_id: String,
    pub group_name: String,
    pub state: String,
    pub participants: Vec<String>,
    pub last_updated_at: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct QueueItem {
    pub item_id: String,
    pub playlist_item_id: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct PlayQueue {
    pub reason: String,
    pub last_update: String,
    pub playlist: Vec<QueueItem>,
    pub playing_item_index: i32,
    pub start_position_ticks: i64,
    pub is_playing: bool,
    pub shuffle_mode: String,
    pub repeat_mode: String,
}

impl PlayQueue {
    pub(crate) fn current(&self) -> Option<&QueueItem> {
        self.playlist.get(usize::try_from(self.playing_item_index).ok()?)
    }

    /// Jellyfin reuses the occurrence id on RepeatOne, but publishes a fresh
    /// queue update and requires a new Ready report for that occurrence.
    pub(crate) fn restarts_same_occurrence(&self, previous: &Self) -> bool {
        self.current().is_some() && self.current() == previous.current()
            && self.last_update != previous.last_update
            && matches!(self.reason.as_str(), "NextItem" | "PreviousItem" | "SetCurrentItem" | "NewPlaylist")
    }

    pub(crate) fn ends_without_repeat(&self) -> bool {
        self.repeat_mode == "RepeatNone" && self.current().is_some()
            && usize::try_from(self.playing_item_index).is_ok_and(|index| index + 1 == self.playlist.len())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub(crate) enum CommandKind { Unpause, Pause, Stop, Seek }

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Command {
    pub group_id: String,
    pub playlist_item_id: String,
    pub when: String,
    pub position_ticks: Option<i64>,
    pub command: CommandKind,
    pub emitted_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Joined(Group),
    Left { group_id: String },
    Participants { group_id: String, user: String, joined: bool },
    Queue { group_id: String, queue: PlayQueue },
    State { group_id: String, state: String, reason: String },
    Command(Command),
    Rejected { group_id: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Envelope { message_type: String, #[serde(default)] data: Value }

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct GroupUpdate { group_id: String, #[serde(rename = "Type")] kind: String, data: Value }

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct GroupState { state: String, reason: String }

fn decode<T: serde::de::DeserializeOwned>(data: Value) -> Result<T, Error> {
    serde_json::from_value(data).map_err(|_| Error::Protocol)
}

fn parse_event(envelope: Envelope) -> Result<Option<Event>, Error> {
    if envelope.message_type == "SyncPlayCommand" {
        if envelope.data.is_null() { return Ok(None); }
        let command: Command = decode(envelope.data)?;
        if command.position_ticks.is_some_and(|position| position < 0) || parse_utc_ms(&command.when).is_none()
            || parse_utc_ms(&command.emitted_at).is_none() { return Err(Error::Protocol); }
        return Ok(Some(Event::Command(command)));
    }
    if envelope.message_type != "SyncPlayGroupUpdate" { return Ok(None); }
    let update: GroupUpdate = decode(envelope.data)?;
    let group_id = update.group_id;
    let event = match update.kind.as_str() {
        "GroupJoined" | "GroupUpdate" => {
            let group: Group = decode(update.data)?;
            if group.group_id != group_id { return Err(Error::Protocol); }
            Event::Joined(group)
        }
        "GroupLeft" | "NotInGroup" => Event::Left { group_id },
        "UserJoined" | "UserLeft" => Event::Participants { group_id, user: decode(update.data)?, joined: update.kind == "UserJoined" },
        "PlayQueue" => {
            let queue: PlayQueue = decode(update.data)?;
            if queue.start_position_ticks < 0 || parse_utc_ms(&queue.last_update).is_none()
                || (queue.playing_item_index < -1 || queue.playing_item_index >= queue.playlist.len() as i32)
                || (queue.is_playing && queue.current().is_none()) { return Err(Error::Protocol); }
            Event::Queue { group_id, queue }
        }
        "StateUpdate" => {
            let state: GroupState = decode(update.data)?;
            Event::State { group_id, state: state.state, reason: state.reason }
        }
        "SyncPlayIsDisabled" | "GroupDoesNotExist" | "CreateGroupDenied" | "JoinGroupDenied" | "LibraryAccessDenied" =>
            Event::Rejected { group_id },
        _ => return Ok(None),
    };
    Ok(Some(event))
}

/// The server clock, anchored to the device's monotonic clock. The local date can be wrong even
/// hours into a session; scheduling does not depend on it. Timestamps on the wire remain UTC.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock { remote_at_receive_ms: i64, received: Instant, pub round_trip_ms: i64 }

impl Clock {
    fn sample(reception: i64, transmission: i64, sent: Instant, received: Instant) -> Option<Self> {
        let elapsed = i64::try_from(received.checked_duration_since(sent)?.as_millis()).ok()?;
        let processing = transmission.checked_sub(reception)?;
        if processing < 0 || processing > elapsed.saturating_add(5) { return None; }
        let round_trip_ms = elapsed.saturating_sub(processing).max(0);
        Some(Self { remote_at_receive_ms: transmission.checked_add(round_trip_ms / 2)?, received, round_trip_ms })
    }

    pub(crate) fn now_ms(self) -> i64 {
        self.remote_at_receive_ms.saturating_add(self.received.elapsed().as_millis().min(i64::MAX as u128) as i64)
    }
}

pub(crate) fn parse_utc_ms(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() < 20 || bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-')
        || bytes.get(10) != Some(&b'T') || bytes.get(13) != Some(&b':') || bytes.get(16) != Some(&b':') { return None; }
    let tail = value.get(19..)?;
    let suffix = tail.strip_suffix('Z').or_else(|| tail.strip_suffix("+00:00"))?;
    let ms = if suffix.is_empty() { 0 } else {
        let part = suffix.strip_prefix('.')?;
        if part.is_empty() || part.len() > 7 || !part.bytes().all(|b| b.is_ascii_digit()) { return None; }
        part.bytes().take(3).chain(std::iter::repeat(b'0')).take(3)
            .fold(0i64, |sum, digit| sum * 10 + i64::from(digit - b'0'))
    };
    let seconds = super::convert::iso_to_unix(value);
    if seconds <= 0 { return None; }
    let timestamp = seconds.checked_mul(1000)?.checked_add(ms)?;
    // Reject invalid civil dates rather than normalizing them into a different day.
    if super::ticks::format_utc_ms(timestamp).get(..19)? != value.get(..19)? { return None; }
    Some(timestamp)
}


#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ServerTime { request_reception_time: String, response_transmission_time: String }

/// Capture on the frame thread; open and operate on the worker. A stale seat cannot join another
/// profile's group, including when a device switch occurs while an HTTP request is in flight.
pub(crate) struct Seat(SignedIn);

impl Seat {
    pub(crate) fn capture(sid: ServerId, binding: Binding) -> Result<Self, Error> {
        let session = SignedIn::capture(sid)?;
        if session.binding() != binding || !session.is_current() { return Err(Error::Changed); }
        Ok(Self(session))
    }

    pub(crate) fn access(&self) -> Result<Access, Error> {
        let data = self.0.send(Method::Get, "/Users/Me", None)?;
        let user: super::models::UserDto = serde_json::from_slice(&data).map_err(|_| Error::Protocol)?;
        if super::ids::normalize(&user.id) != super::ids::normalize(&self.0.user) { return Err(Error::Changed); }
        Ok(match user.policy.sync_play_access.as_deref() { Some("CreateAndJoinGroups") => Access::Create, Some("JoinGroups") => Access::Join, _ => Access::Denied })
    }

    pub(crate) fn list(&self) -> Result<Vec<Group>, Error> {
        let data = self.0.send(Method::Get, "/SyncPlay/List", None)?;
        serde_json::from_slice(&data).map_err(|_| Error::Protocol)
    }

    pub(crate) fn open(self) -> Result<Connection, Error> {
        let socket = self.0.open_socket()?;
        Ok(Connection { seat: self.0, socket, clock: None, heartbeat: None })
    }
}

pub(crate) struct Connection {
    seat: SignedIn,
    socket: WebSocket,
    clock: Option<Clock>,
    heartbeat: Option<(Instant, Duration)>,
}

impl Connection {
    fn post(&self, path: &str, body: Option<Value>) -> Result<Vec<u8>, Error> {
        let body = body.map(|data| data.to_string());
        Ok(self.seat.send(Method::Post, path, body.as_deref().map(str::as_bytes))?)
    }

    pub(crate) fn list(&self) -> Result<Vec<Group>, Error> {
        let data = self.seat.send(Method::Get, "/SyncPlay/List", None)?;
        serde_json::from_slice(&data).map_err(|_| Error::Protocol)
    }

    pub(crate) fn item(&self, guid: &str) -> Result<MediaItem, Error> {
        if !guid.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-') { return Err(Error::Protocol); }
        let guid = super::ids::normalize(guid);
        if guid.len() != 32 { return Err(Error::Protocol); }
        let path = super::api::Q::new(format!("/Items/{guid}")).s("userId", &self.seat.user).build();
        let data = self.seat.send(Method::Get, &path, None)?;
        let item: super::models::BaseItemDto = serde_json::from_slice(&data).map_err(|_| Error::Protocol)?;
        if super::ids::normalize(&item.id) != guid { return Err(Error::Protocol); }
        if matches!(item.kind.as_str(), "Audio" | "AudioBook") {
            super::music::Row::from_item(item, 0).map(MediaItem::Audio).ok_or(Error::Protocol)
        } else {
            Ok(MediaItem::Video(Box::new(super::convert::item(&item, 0))))
        }
    }

    pub(crate) fn audio_rows(&self, playlist: &[QueueItem]) -> Result<Vec<super::music::Row>, Error> {
        let mut items = std::collections::HashMap::new();
        for chunk in playlist.chunks(60) {
            let ids = chunk.iter().map(|item| super::ids::normalize(&item.item_id)).collect::<Vec<_>>();
            if ids.iter().any(|id| id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_hexdigit())) { return Err(Error::Protocol); }
            let path = super::api::Q::new("/Items").s("UserId", &self.seat.user).s("Ids", &ids.join(","))
                .s("IncludeItemTypes", "Audio,AudioBook").b("Recursive", true).s("Fields", "MediaSources,PrimaryImageAspectRatio").build();
            let data = self.seat.send(Method::Get, &path, None)?;
            let page: super::models::QueryResult<super::models::BaseItemDto> = serde_json::from_slice(&data).map_err(|_| Error::Protocol)?;
            for item in page.items.into_iter().filter(|item| matches!(item.kind.as_str(), "Audio" | "AudioBook")) {
                let id = super::ids::normalize(&item.id);
                if ids.contains(&id) { items.insert(id, item); }
            }
        }
        playlist.iter().enumerate().map(|(index,item)| {
            let row = items.get(&super::ids::normalize(&item.item_id)).cloned().ok_or(Error::Denied)?;
            super::music::Row::from_item(row,index).ok_or(Error::Protocol)
        }).collect()
    }

    pub(crate) fn select_occurrence(&self, occurrence: &str) -> Result<(), Error> {
        self.post("/SyncPlay/SetPlaylistItem", Some(json!({"PlaylistItemId":occurrence}))).map(|_| ())
    }

    pub(crate) fn enqueue(&self, items: &[String], next: bool) -> Result<(), Error> {
        if items.is_empty() { return Err(Error::Protocol); }
        self.post("/SyncPlay/Queue", Some(json!({"ItemIds":items,"Mode":if next {"QueueNext"} else {"Queue"}}))).map(|_| ())
    }

    pub(crate) fn clear_queue(&self) -> Result<(), Error> {
        self.post("/SyncPlay/RemoveFromPlaylist", Some(json!({"PlaylistItemIds":[],"ClearPlaylist":true,"ClearPlayingItem":false}))).map(|_| ())
    }

    pub(crate) fn shuffle_mode(&self, enabled: bool) -> Result<(), Error> {
        self.post("/SyncPlay/SetShuffleMode", Some(json!({"Mode":if enabled {"Shuffle"} else {"Sorted"}}))).map(|_| ())
    }

    pub(crate) fn repeat_mode(&self, mode: &str) -> Result<(), Error> {
        if !matches!(mode,"RepeatNone"|"RepeatAll"|"RepeatOne") { return Err(Error::Protocol); }
        self.post("/SyncPlay/SetRepeatMode", Some(json!({"Mode":mode}))).map(|_| ())
    }

    pub(crate) fn ignore_wait(&self, ignore: bool) -> Result<(), Error> {
        self.post("/SyncPlay/SetIgnoreWait", Some(json!({"IgnoreWait": ignore}))).map(|_| ())
    }

    pub(crate) fn advance(&self, playlist_item_id: &str, previous: bool) -> Result<(), Error> {
        if playlist_item_id.is_empty() { return Err(Error::Protocol); }
        self.post(if previous { "/SyncPlay/PreviousItem" } else { "/SyncPlay/NextItem" },
            Some(json!({"PlaylistItemId": playlist_item_id}))).map(|_| ())
    }

    pub(crate) fn create(&self, name: &str) -> Result<Group, Error> {
        let name = name.trim();
        if name.is_empty() { return Err(Error::Protocol); }
        serde_json::from_slice(&self.post("/SyncPlay/New", Some(json!({"GroupName": name})))?).map_err(|_| Error::Protocol)
    }

    pub(crate) fn join(&self, group_id: &str) -> Result<(), Error> {
        self.post("/SyncPlay/Join", Some(json!({"GroupId": group_id}))).map(|_| ())
    }

    pub(crate) fn leave(&self) -> Result<(), Error> { self.post("/SyncPlay/Leave", None).map(|_| ()) }

    pub(crate) fn set_new_queue(&self, item_ids: &[String], index: usize, position_ticks: i64) -> Result<(), Error> {
        if item_ids.is_empty() || index >= item_ids.len() || position_ticks < 0 { return Err(Error::Protocol); }
        self.post("/SyncPlay/SetNewQueue", Some(json!({"PlayingQueue": item_ids,
            "PlayingItemPosition": index, "StartPositionTicks": position_ticks}))).map(|_| ())
    }

    pub(crate) fn transport(&self, kind: CommandKind, position_ticks: Option<i64>) -> Result<(), Error> {
        let path = match kind {
            CommandKind::Unpause => "/SyncPlay/Unpause", CommandKind::Pause => "/SyncPlay/Pause",
            CommandKind::Stop => "/SyncPlay/Stop", CommandKind::Seek => "/SyncPlay/Seek",
        };
        let body = if kind == CommandKind::Seek {
            Some(json!({"PositionTicks": position_ticks.filter(|&value| value >= 0).ok_or(Error::Protocol)?}))
        } else { None };
        self.post(path, body).map(|_| ())
    }

    pub(crate) fn sync_clock(&mut self) -> Result<Clock, Error> {
        let sent = Instant::now();
        let bytes = self.seat.send(Method::Get, "/GetUtcTime", None)?;
        let received = Instant::now();
        let time: ServerTime = serde_json::from_slice(&bytes).map_err(|_| Error::Protocol)?;
        let sample = Clock::sample(parse_utc_ms(&time.request_reception_time).ok_or(Error::Clock)?,
            parse_utc_ms(&time.response_transmission_time).ok_or(Error::Clock)?, sent, received).ok_or(Error::Clock)?;
        self.clock = Some(sample);
        self.post("/SyncPlay/Ping", Some(json!({"Ping": sample.round_trip_ms})))?;
        Ok(sample)
    }

    pub(crate) fn readiness(&self, buffering: bool, playlist_item_id: &str, position_ticks: i64, playing: bool) -> Result<(), Error> {
        if position_ticks < 0 || playlist_item_id.is_empty() { return Err(Error::Protocol); }
        let now = self.clock.ok_or(Error::Clock)?.now_ms();
        let path = if buffering { "/SyncPlay/Buffering" } else { "/SyncPlay/Ready" };
        self.post(path, Some(json!({"When": super::ticks::format_utc_ms(now), "PositionTicks": position_ticks,
            "IsPlaying": playing, "PlaylistItemId": playlist_item_id}))).map(|_| ())
    }

    pub(crate) fn poll(&mut self, timeout: Duration) -> Result<Option<Event>, Error> {
        if !self.seat.is_current() { return Err(Error::Changed); }
        let deadline = Instant::now().checked_add(timeout).ok_or(Error::Protocol)?;
        loop {
            let now = Instant::now();
            if let Some((due, interval)) = self.heartbeat.filter(|(due, _)| now >= *due) {
                self.socket.send_text("{\"MessageType\":\"KeepAlive\"}", Duration::from_secs(2)).map_err(|_| Error::Transport)?;
                self.heartbeat = Some((due.max(now) + interval, interval));
                continue;
            }
            let mut left = deadline.saturating_duration_since(now);
            if let Some((due, _)) = self.heartbeat { left = left.min(due.saturating_duration_since(now)); }
            if left.is_zero() { return Ok(None); }
            let Some(text) = self.socket.read_text(left).map_err(|_| Error::Transport)? else { continue };
            if !self.seat.is_current() { return Err(Error::Changed); }
            let envelope: Envelope = serde_json::from_str(&text).map_err(|_| Error::Protocol)?;
            if envelope.message_type == "ForceKeepAlive" {
                let seconds = envelope.data.as_u64().ok_or(Error::Protocol)?.clamp(2, 600);
                let interval = Duration::from_secs((seconds / 2).max(1));
                self.heartbeat = Some((Instant::now(), interval));
                continue;
            }
            if let Some(event) = parse_event(envelope)? { return Ok(Some(event)); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_wire_clock_round_trip_and_validation() {
        let at = parse_utc_ms("2026-02-28T23:59:59.9876543Z").unwrap();
        assert_eq!(crate::jf::ticks::format_utc_ms(at), "2026-02-28T23:59:59.987Z");
        assert_eq!(parse_utc_ms("2026-02-28T23:59:59.987+00:00"), Some(at));
        assert!(parse_utc_ms("2026-02-30T23:59:59Z").is_none());
        assert!(parse_utc_ms("2026-02-28T23:59:59-05:00").is_none());
        let now = Instant::now();
        let clock = Clock::sample(at, at + 10, now - Duration::from_millis(50), now).unwrap();
        assert_eq!(clock.round_trip_ms, 40);
        assert_eq!(clock.remote_at_receive_ms, at + 30);
        assert!(Clock::sample(at, at - 1, now, now).is_none());
    }

    #[test]
    fn server_queue_preserves_occurrences_and_rejects_bad_index() {
        let mut data = json!({"MessageType":"SyncPlayGroupUpdate","Data":{"GroupId":"group",
            "Type":"PlayQueue","Data":{"Reason":"NewPlaylist","LastUpdate":"2026-02-28T23:59:59Z",
            "Playlist":[{"ItemId":"movie","PlaylistItemId":"first"},{"ItemId":"movie","PlaylistItemId":"second"}],
            "PlayingItemIndex":1,"StartPositionTicks":0,"IsPlaying":true,"ShuffleMode":"Sorted","RepeatMode":"RepeatNone"}}});
        let Some(Event::Queue { queue, .. }) = parse_event(decode(data.clone()).unwrap()).unwrap() else { panic!("queue event") };
        assert_eq!(queue.current().unwrap().playlist_item_id, "second");
        assert!(queue.ends_without_repeat());
        let mut next=queue.clone();
        next.repeat_mode="RepeatOne".into();
        next.reason="NextItem".into();
        next.last_update="2026-03-01T00:00:00Z".into();
        assert!(next.restarts_same_occurrence(&queue));
        assert!(!next.ends_without_repeat());
        assert!(!next.restarts_same_occurrence(&next));
        next.reason="RepeatMode".into();
        assert!(!next.restarts_same_occurrence(&queue));
        next.reason="NextItem".into();
        next.playing_item_index=0;
        assert!(!next.restarts_same_occurrence(&queue));

        data["Data"]["Data"]["PlayingItemIndex"] = json!(2);
        assert_eq!(parse_event(decode(data).unwrap()), Err(Error::Protocol));
    }
}
