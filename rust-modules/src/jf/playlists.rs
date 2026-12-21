//! Custom Jellyfin video and audio playlists. The media ID opens a title; PlaylistItemId identifies
//! one occurrence for move/remove, even when the same title appears twice.
use super::{api::Q, ids, images, models::BaseItemDto, ticks};
use super::signed_in::{RequestError, SignedIn};
use crate::catalog::{self, ServerId};
use crate::http::Method;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Playlist {
    pub id: String,
    pub name: String,
    pub thumb: String,
    pub overview: String,
    pub count: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Entry {
    pub id: String,
    pub name: String,
    pub rating_key: String,
    pub thumb: String,
    pub overview: String,
    pub year: Option<i32>,
    pub runtime_ms: Option<i64>,
    pub rating: Option<f64>,
    pub certificate: String,
    pub genres: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    List,
    Entries {
        playlist: String,
    },
    Create {
        name: String,
        item: Option<String>,
    },
    CreateAudioQueue { name: String, songs: Vec<i64> },
    Rename {
        playlist: String,
        name: String,
    },
    Delete { playlist: String },
    Add {
        playlist: String,
        item: String,
    },
    Remove {
        playlist: String,
        entry: String,
    },
    Move {
        playlist: String,
        entry: String,
        index: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QueueVerification { Exact, DuplicatesOmitted, Different, Unavailable }

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Reply {
    Lists(Vec<Playlist>),
    Entries(Vec<Entry>),
    Created(Playlist),
    CreatedQueue { playlist: Playlist, verification: QueueVerification },
    AlreadyPresent,
    Saved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Forbidden,
    Failed,
}

impl From<RequestError> for Error {
    fn from(error: RequestError) -> Self {
        match error {
            RequestError::Changed | RequestError::Refused => Self::Forbidden,
            RequestError::Unavailable => Self::Failed,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PlaylistAccess { pub(crate) can_edit: bool, pub(crate) can_delete: bool }

/// A held playlist row captures the visible ordered prefix and total from its page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TrackSelection {
    pub(crate) prefix: Vec<i64>,
    pub(crate) position: usize,
    pub(crate) total: usize,
}

/// The occurrence key includes a fingerprint of all unfiltered membership. Even identical
/// tracks remain individually addressable, and a subsequent edit invalidates this receipt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Occurrence {
    pub(crate) playlist: String,
    pub(crate) entry: String,
    pub(crate) position: usize,
    pub(crate) total: usize,
}

static AUDIO_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn audio_revision() -> u64 {
    AUDIO_REVISION.load(std::sync::atomic::Ordering::Acquire)
}

pub(crate) struct Session(SignedIn);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AudioIntent {
    Edit { playlist: i64, name: String },
    Delete { playlist: i64, name: String },
    Add { song: i64 },
    SaveQueue { songs: Vec<i64> },
}

impl Session {
    pub fn capture(sid: ServerId) -> Result<Self, Error> {
        Ok(Self(SignedIn::capture(sid)?))
    }

    pub fn capture_audio(sid: ServerId, binding: super::music::Binding) -> Result<Self, Error> {
        let session = SignedIn::capture(sid)?;
        if session.binding() != binding { return Err(Error::Forbidden); }
        Ok(Self(session))
    }

    pub(crate) fn audio_access(&self, playlist: i64) -> Result<PlaylistAccess, Error> {
        let id = ids::guid_of(playlist).ok_or(Error::Failed)?;
        playlist_access(&id, &self.0.user, &mut |method, path, payload| {
            let bytes = payload.map(|json| json.to_string());
            Ok(self.0.send(method, path, bytes.as_deref().map(str::as_bytes))?)
        })
    }

    pub(crate) fn audio_occurrence(&self, playlist: i64, selection: TrackSelection) -> Result<Occurrence, Error> {
        let id = ids::guid_of(playlist).ok_or(Error::Failed)?;
        let mut send = |method, path: &str, payload: Option<Value>| {
            let bytes = payload.map(|json| json.to_string());
            Ok(self.0.send(method, path, bytes.as_deref().map(str::as_bytes))?)
        };
        if !playlist_access(&id, &self.0.user, &mut send)?.can_edit { return Err(Error::Forbidden); }
        let path = playlist_path(&id)?;
        let members = membership(&path, &mut send)?;
        let mut occurrence = capture_occurrence(id, &selection, &members)?;
        let visible = read_pages(&format!("{path}/Items"), &self.0.user, "", |item| {
            Some((item.id, item.playlist_item_id.unwrap_or_default()))
        }, &mut send)?;
        // An ordinary server occurrence ID permits an atomic entry-level write. Retain the
        // full-order stamp as well, so a concurrent reorder cannot change the chosen endpoint.
        if visible.len() != members.len() || !visible.iter().zip(&members).all(|((id, _), member)| ids::normalize(id) == ids::normalize(member)) {
            return Err(Error::Failed);
        }
        let (_, wire) = &visible[occurrence.position];
        if !wire.is_empty() && !wire.contains(':') && visible.iter().filter(|(_, other)| other == wire).count() == 1 {
            occurrence.entry.push(':');
            occurrence.entry.push_str(wire);
        }
        Ok(occurrence)
    }

    pub fn execute_audio(self, request: Request) -> Result<Reply, Error> {
        let mutation = !matches!(&request, Request::List | Request::Entries { .. });
        let result = match request {
            Request::Delete { playlist } => self.delete_audio_playlist(&playlist),
            request => request.run_kind(&self.0.user, true, &mut |method, path, payload| {
                let bytes = payload.map(|json| json.to_string());
                Ok(self.0.send(method, path, bytes.as_deref().map(str::as_bytes))?)
            }),
        };
        if mutation && result.is_ok() { AUDIO_REVISION.fetch_add(1, std::sync::atomic::Ordering::AcqRel); }
        result
    }

    fn delete_audio_playlist(&self, playlist: &str) -> Result<Reply, Error> {
        let path = format!("/Items/{}", segment(playlist)?);
        let read_path = Q::new(path.clone()).s("userId", &self.0.user).build();
        let authorize = || {
            playlist_access(playlist, &self.0.user, &mut |method, path, payload| {
                let bytes = payload.map(|json| json.to_string());
                Ok(self.0.send(method, path, bytes.as_deref().map(str::as_bytes))?)
            }).and_then(|access| if access.can_delete { Ok(()) } else { Err(Error::Forbidden) })
        };
        confirm_audio_delete(authorize, |method| {
            let endpoint = if method == Method::Delete { &path } else { &read_path };
            self.0.exchange(method, endpoint, None).map(|reply| reply.status).map_err(Error::from)
        }, || std::thread::sleep(std::time::Duration::from_millis(200)))
    }

    pub fn execute(self, request: Request) -> Result<Reply, Error> {
        request.run(&self.0.user, &mut |method, path, payload| {
            let bytes = payload.map(|json| json.to_string());
            Ok(self.0.send(method, path, bytes.as_deref().map(str::as_bytes))?)
        })
    }
}

/// A freshly populated Jellyfin playlist queues an asynchronous metadata refresh after creation.
/// Deleting during that refresh may temporarily retain or reinsert the item, or return HTTP 500.
/// Verify actual absence under the same signed account. A single retry requires fresh delete
/// permission on the same captured identity. No retry follows a permission or account change.
fn confirm_audio_delete(
    mut authorize: impl FnMut() -> Result<(), Error>,
    mut exchange: impl FnMut(Method) -> Result<i32, Error>,
    mut wait: impl FnMut(),
) -> Result<Reply, Error> {
    for attempt in 0..2 {
        authorize()?;
        match exchange(Method::Delete)? {
            200..=299 | 404 | 500..=599 => {}
            401 | 403 => return Err(Error::Forbidden),
            _ => return Err(Error::Failed),
        }
        let mut absent = false;
        for _ in 0..10 {
            match exchange(Method::Get)? {
                404 if absent => return Ok(Reply::Saved),
                404 => absent = true,
                200..=299 => absent = false,
                401 | 403 => return Err(Error::Forbidden),
                _ => return Err(Error::Failed),
            }
            wait();
        }
        // The second DELETE has the same exact ID and a new authorization check.
        if attempt == 1 { return Err(Error::Failed); }
    }
    Err(Error::Failed)
}

type SendRequest<'a> = dyn FnMut(Method, &str, Option<Value>) -> Result<Vec<u8>, Error> + 'a;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page<T> {
    items: Vec<T>,
    total_record_count: usize,
}

/// Convert each 100-item page before fetching the next. Full server DTOs include fields for
/// every media kind and are much larger than the cards we retain on the TV.
fn read_pages<T>(
    path: &str,
    user: &str,
    fields: &str,
    project: impl Fn(BaseItemDto) -> Option<T>,
    send: &mut SendRequest<'_>,
) -> Result<Vec<T>, Error> {
    let mut rows = Vec::new();
    let mut offset = 0;
    loop {
        let query = Q::new(path)
            .s("userId", user)
            .s("Fields", fields)
            .b("EnableImages", true)
            .s("EnableImageTypes", "Primary")
            .i("ImageTypeLimit", 1)
            .b("EnableUserData", false)
            .i("StartIndex", offset as i64)
            .i("Limit", 100)
            .build();
        let body = send(Method::Get, &query, None)?;
        let page: Page<BaseItemDto> = serde_json::from_slice(&body).map_err(|_| Error::Failed)?;
        if page.items.iter().any(|item| item.id.is_empty()) {
            return Err(Error::Failed);
        }
        if page.items.is_empty() {
            return Ok(rows);
        }
        offset += page.items.len();
        rows.extend(page.items.into_iter().filter_map(&project));
        if offset >= page.total_record_count {
            return Ok(rows);
        }
    }
}

impl From<BaseItemDto> for Playlist {
    fn from(item: BaseItemDto) -> Self {
        Self {
            thumb: images::primary(&item),
            count: item.child_count.and_then(|n| u32::try_from(n).ok()),
            overview: item.overview.unwrap_or_default(),
            id: item.id,
            name: item.name,
        }
    }
}

impl From<BaseItemDto> for Entry {
    fn from(item: BaseItemDto) -> Self {
        let (thumb, _) = images::poster_and_still(&item);
        let name = match (
            item.series_name,
            item.parent_index_number,
            item.index_number,
        ) {
            (Some(series), Some(s), Some(e)) => {
                format!("{series} · S{s:02}E{e:02} · {}", item.name)
            }
            _ => item.name,
        };
        let rating_key = if item.media_type.as_deref() == Some("Audio") {
            String::new()
        } else {
            ids::rating_key(&item.id)
        };
        Self {
            id: item.playlist_item_id.unwrap_or_default(),
            name,
            rating_key,
            thumb,
            overview: item.overview.unwrap_or_default(),
            year: item.production_year.and_then(|n| i32::try_from(n).ok()).filter(|n| *n > 0),
            runtime_ms: item.run_time_ticks.map(ticks::to_ms).filter(|n| *n > 0),
            rating: item.community_rating.filter(|n| (0.0..=10.0).contains(n)),
            certificate: item.official_rating.unwrap_or_default(),
            genres: item.genres,
        }
    }
}

/// Some Jellyfin versions give duplicate videos identical PlaylistItemIds. Only those
/// occurrences use positional keys; the order fingerprint ties a key to what the viewer saw.
fn entries(items: Vec<(String, Entry)>) -> Vec<Entry> {
    let mut counts = HashMap::<String, usize>::new();
    for (_, entry) in &items {
        *counts.entry(entry.id.clone()).or_default() += 1;
    }
    let stamp = order_stamp(items.iter().map(|(guid, _)| guid.as_str()));
    items
        .into_iter()
        .enumerate()
        .map(|(index, (_, mut entry))| {
            if entry.id.is_empty() || counts[&entry.id] > 1 {
                // Jellyfin wire IDs are GUIDs. A '#' prefix is local to this editor.
                entry.id = format!("#{index}:{stamp}");
            }
            entry
        })
        .collect()
}

fn order_stamp<'a>(ids: impl Iterator<Item = &'a str>) -> String {
    let joined = ids.map(ids::normalize).collect::<Vec<_>>().join(",");
    nj_base::sha256::sha256(joined.as_bytes())[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn membership(path: &str, send: &mut SendRequest<'_>) -> Result<Vec<String>, Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Membership {
        item_ids: Vec<String>,
    }
    let bytes = send(Method::Get, path, None)?;
    let membership: Membership = serde_json::from_slice(&bytes).map_err(|_| Error::Failed)?;
    Ok(membership.item_ids)
}

fn capture_occurrence(playlist: String, selection: &TrackSelection, members: &[String]) -> Result<Occurrence, Error> {
    if members.len() != selection.total || selection.position >= selection.prefix.len()
        || selection.prefix.len() > members.len()
        || !selection.prefix.iter().zip(members).all(|(key, guid)| {
            ids::guid_of(*key).is_some_and(|id| id == ids::normalize(guid))
        }) {
        return Err(Error::Failed);
    }
    let stamp = order_stamp(members.iter().map(String::as_str));
    let position = selection.position;
    Ok(Occurrence { playlist, entry: format!("#{position}:{stamp}"), position, total: members.len() })
}

/// Jellyfin's ID-based delete can remove both copies, and its move can pick the first.
/// Re-read the full, unfiltered membership before replacing only Ids. If another client
/// changed the order or a parent control hid a row, require the viewer to reload.
fn edit_position(
    path: &str,
    key: &str,
    destination: Option<usize>,
    guard_duplicates: bool,
    send: &mut SendRequest<'_>,
) -> Result<Reply, Error> {
    let (index, stamp) = key.split_once(':').ok_or(Error::Failed)?;
    let (stamp, wire) = stamp.split_once(':').map_or((stamp, None), |(stamp, wire)| (stamp, Some(wire)));
    let index: usize = index.parse().map_err(|_| Error::Failed)?;
    let mut item_ids = membership(path, send)?;
    if index >= item_ids.len()
        || destination.is_some_and(|i| i >= item_ids.len())
        || order_stamp(item_ids.iter().map(String::as_str)) != stamp
    {
        return Err(Error::Failed);
    }
    if let Some(wire) = wire {
        return write_occurrence(path, wire, destination, send);
    }
    let selected = item_ids.remove(index);
    if let Some(i) = destination { item_ids.insert(i, selected); }
    // Stock Jellyfin 10.11.11 filters duplicates when replacing membership. Never send
    // an update whose remaining duplicates could be silently removed by that API.
    if guard_duplicates {
        let normalized = item_ids.iter().map(|id| ids::normalize(id)).collect::<Vec<_>>();
        unique_ids(normalized.iter().map(String::as_str))?;
    }
    send(Method::Post, path, Some(json!({"Ids":item_ids})))?;
    Ok(Reply::Saved)
}

fn write_occurrence(path: &str, entry: &str, destination: Option<usize>, send: &mut SendRequest<'_>) -> Result<Reply, Error> {
    if entry.is_empty() { return Err(Error::Failed); }
    if let Some(index) = destination {
        send(Method::Post, &format!("{path}/Items/{}/Move/{index}", segment(entry)?), None)?;
    } else {
        let path = Q::new(format!("{path}/Items")).s("entryIds", entry).build();
        send(Method::Delete, &path, None)?;
    }
    Ok(Reply::Saved)
}

fn segment(id: &str) -> Result<String, Error> {
    if matches!(id, "" | "." | "..") {
        return Err(Error::Failed);
    }
    Ok(catalog::urlenc_str(id))
}

fn playlist_path(playlist: &str) -> Result<String, Error> {
    Ok(format!("/Playlists/{}", segment(playlist)?))
}

fn playlist_name(name: &str) -> Result<&str, Error> {
    let name = name.trim();
    if name.is_empty() {
        Err(Error::Failed)
    } else {
        Ok(name)
    }
}

// Overlapping pages can appear if another client edits a playlist during the read. An
// ambiguous occurrence must be reloaded before the editor can issue moves by index.
fn unique_ids<'a>(ids: impl Iterator<Item = &'a str>) -> Result<(), Error> {
    let mut seen = HashSet::new();
    for id in ids {
        if id.is_empty() || !seen.insert(id) {
            return Err(Error::Failed);
        }
    }
    Ok(())
}

pub(super) fn can_edit(playlist: &str, user: &str, send: &mut SendRequest<'_>) -> bool {
    let (Ok(path), Ok(user)) = (playlist_path(playlist), segment(user)) else { return false; };
    let path = format!("{path}/Users/{user}");
    let Ok(bytes) = send(Method::Get, &path, None) else { return false; };
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Permission { can_edit: bool }
    serde_json::from_slice::<Permission>(&bytes).is_ok_and(|permission| permission.can_edit)
}

fn playlist_access(playlist: &str, user: &str, send: &mut SendRequest<'_>) -> Result<PlaylistAccess, Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Item {
        id: String,
        #[serde(rename = "Type")]
        kind: String,
        media_type: Option<String>,
        #[serde(default)]
        can_delete: bool,
    }
    let path = Q::new(format!("/Items/{}", segment(playlist)?)).s("userId", user).build();
    let bytes = send(Method::Get, &path, None)?;
    let item: Item = serde_json::from_slice(&bytes).map_err(|_| Error::Failed)?;
    if ids::normalize(&item.id) != ids::normalize(playlist) || item.kind != "Playlist"
        || item.media_type.as_deref() != Some("Audio") { return Err(Error::Forbidden); }
    Ok(PlaylistAccess { can_edit: can_edit(playlist, user, send), can_delete: item.can_delete })
}

fn create_playlist(user: &str, audio: bool, name: &str, ids: &[String], send: &mut SendRequest<'_>)
    -> Result<Reply, Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Created { id: String }
    let name = playlist_name(name)?;
    let data = json!({"Name": name, "Ids": ids, "MediaType": if audio { "Audio" } else { "Video" },
        "UserId": user, "IsPublic": false});
    let bytes = send(Method::Post, "/Playlists", Some(data))?;
    let created: Created = serde_json::from_slice(&bytes).map_err(|_| Error::Failed)?;
    if created.id.is_empty() { return Err(Error::Failed); }
    Ok(Reply::Created(Playlist { id: created.id, name: name.into(),
        count: Some(ids.len() as u32), ..Default::default() }))
}

fn create_audio_queue(user: &str, name: &str, requested: &[String], send: &mut SendRequest<'_>) -> Result<Reply, Error> {
    let Reply::Created(mut playlist) = create_playlist(user, true, name, requested, send)? else {
        return Err(Error::Failed);
    };
    // Creation has committed. Even if verification fails we must return the actual playlist,
    // so the UI can report uncertainty without offering a retry that creates a second list.
    let actual = playlist_path(&playlist.id).and_then(|path| membership(&path, send));
    let verification = match actual {
        Ok(actual) => {
            playlist.count = u32::try_from(actual.len()).ok();
            let requested = requested.iter().map(|id| ids::normalize(id)).collect::<Vec<_>>();
            let actual = actual.iter().map(|id| ids::normalize(id)).collect::<Vec<_>>();
            if actual == requested {
                QueueVerification::Exact
            } else {
                let mut seen = HashSet::new();
                let unique = requested.iter().filter(|id| seen.insert(id.as_str())).cloned().collect::<Vec<_>>();
                if actual == unique { QueueVerification::DuplicatesOmitted } else { QueueVerification::Different }
            }
        }
        Err(_) => {
            playlist.count = None;
            QueueVerification::Unavailable
        }
    };
    Ok(Reply::CreatedQueue { playlist, verification })
}

impl Request {
    fn run(self, user: &str, send: &mut SendRequest<'_>) -> Result<Reply, Error> {
        self.run_kind(user, false, send)
    }

    fn run_kind(self, user: &str, audio: bool, send: &mut SendRequest<'_>) -> Result<Reply, Error> {
        if audio {
            let playlist = match &self {
                Self::Entries { playlist } | Self::Rename { playlist, .. } | Self::Add { playlist, .. }
                | Self::Remove { playlist, .. } | Self::Move { playlist, .. } => Some(playlist.as_str()),
                Self::List | Self::Create { .. } | Self::CreateAudioQueue { .. } | Self::Delete { .. } => None,
            };
            if playlist.is_some_and(|id| !can_edit(id, user, send)) { return Err(Error::Forbidden); }
        }
        match self {
            Self::List => {
                let path = Q::new("/Items")
                    .b("Recursive", true)
                    .s("IncludeItemTypes", "Playlist")
                    .s("SortBy", "SortName")
                    .s("SortOrder", "Ascending")
                    .build();
                let mut lists = read_pages(&path, user, "ChildCount,Overview", |item| {
                    let is_audio = item.media_type.as_deref() == Some("Audio");
                    (is_audio == audio).then(|| Playlist::from(item))
                }, send)?;
                if audio {
                    lists.retain(|playlist| can_edit(&playlist.id, user, send));
                }
                unique_ids(lists.iter().map(|p| p.id.as_str()))?;
                Ok(Reply::Lists(lists))
            }
            Self::Entries { playlist } => {
                let path = format!("{}/Items", playlist_path(&playlist)?);
                let rows = read_pages(&path, user, "Overview,Genres", |item| {
                    let guid = item.id.clone();
                    let mut entry = Entry::from(item);
                    if audio { entry.rating_key = ids::rating_key(&guid); }
                    Some((guid, entry))
                }, send)?;
                Ok(Reply::Entries(entries(rows)))
            }
            Self::Create { name, item } => {
                let ids: Vec<_> = item.map(|key| ids::guid_of_key(&key).ok_or(Error::Failed))
                    .transpose()?.into_iter().collect();
                create_playlist(user, audio, &name, &ids, send)
            }
            Self::CreateAudioQueue { name, songs } => {
                if !audio || songs.is_empty() { return Err(Error::Failed); }
                let ids = songs.into_iter().map(|song| ids::guid_of(song).ok_or(Error::Failed))
                    .collect::<Result<Vec<_>, _>>()?;
                create_audio_queue(user, &name, &ids, send)
            }
            Self::Delete { playlist } => {
                if !audio || !playlist_access(&playlist, user, send)?.can_delete { return Err(Error::Forbidden); }
                send(Method::Delete, &format!("/Items/{}", segment(&playlist)?), None)?;
                Ok(Reply::Saved)
            }
            Self::Rename { playlist, name } => {
                // Omitted fields preserve membership, existing shares and public visibility.
                send(
                    Method::Post,
                    &playlist_path(&playlist)?,
                    Some(json!({"Name": playlist_name(&name)?})),
                )?;
                Ok(Reply::Saved)
            }
            Self::Add { playlist, item } => {
                let guid = ids::guid_of_key(&item).ok_or(Error::Failed)?;
                let playlist = playlist_path(&playlist)?;
                if !audio && membership(&playlist, send)?.iter().any(|id| ids::normalize(id) == guid) {
                    return Ok(Reply::AlreadyPresent);
                }
                let path = Q::new(format!("{playlist}/Items"))
                    .s("ids", &guid)
                    .build();
                send(Method::Post, &path, None)?;
                Ok(Reply::Saved)
            }
            Self::Remove { playlist, entry } => {
                if let Some(key) = entry.strip_prefix('#') {
                    return edit_position(&playlist_path(&playlist)?, key, None, audio, send);
                }
                write_occurrence(&playlist_path(&playlist)?, &entry, None, send)
            }
            Self::Move {
                playlist,
                entry,
                index,
            } => {
                if let Some(key) = entry.strip_prefix('#') {
                    return edit_position(&playlist_path(&playlist)?, key, Some(index), audio, send);
                }
                write_occurrence(&playlist_path(&playlist)?, &entry, Some(index), send)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occurrence_write_uses_the_stamped_wire_id_and_never_replaces_remaining_duplicates() {
        let a = "b1c10000000000000000000000000001";
        let b = "b1c20000000000000000000000000002";
        let members = vec![a, b, a];
        let stamp = order_stamp(members.iter().copied());
        let mut calls = Vec::new();
        let reply = edit_position("/Playlists/p", &format!("1:{stamp}:{b}"), Some(0), true, &mut |method, path, _| {
            calls.push((method, path.to_owned()));
            Ok(serde_json::to_vec(&json!({"ItemIds":members})).unwrap())
        });
        assert_eq!(reply, Ok(Reply::Saved));
        assert_eq!(calls[1], (Method::Post, format!("/Playlists/p/Items/{b}/Move/0")));
        let mut writes = 0;
        let reply = edit_position("/Playlists/p", &format!("1:{stamp}"), None, true, &mut |method, _, _| {
            if method != Method::Get { writes += 1; }
            Ok(serde_json::to_vec(&json!({"ItemIds":members})).unwrap())
        });
        assert_eq!(reply, Err(Error::Failed));
        assert_eq!(writes, 0);
    }

    #[test]
    fn held_duplicate_occurrence_rejects_stale_order_or_hidden_members() {
        let a = "b1c10000000000000000000000000001".to_string();
        let b = "b1c20000000000000000000000000002".to_string();
        let members = vec![a.clone(), b.clone(), a.clone()];
        let selection = TrackSelection { prefix: vec![ids::intern(&a), ids::intern(&b), ids::intern(&a)], position: 2, total: 3 };
        let occurrence = capture_occurrence("p".into(), &selection, &members).unwrap();
        assert_eq!(occurrence.position, 2);
        assert_eq!(occurrence.total, 3);
        assert_eq!(occurrence.entry, format!("#2:{}", order_stamp(members.iter().map(String::as_str))));
        assert_eq!(capture_occurrence("p".into(), &selection, &[a.clone(), a.clone(), b.clone()]), Err(Error::Failed));
        let hidden = TrackSelection { total: 2, ..selection.clone() };
        assert_eq!(capture_occurrence("p".into(), &hidden, &members), Err(Error::Failed));
        let short = TrackSelection { prefix: selection.prefix[..2].to_vec(), ..selection };
        assert_eq!(capture_occurrence("p".into(), &short, &members), Err(Error::Failed));
    }

    #[test]
    fn playlist_delete_waits_for_stable_absence_and_reauthorizes_a_single_retry() {
        let mut allowed = 0;
        let mut responses = std::collections::VecDeque::from([(Method::Delete, 500)]);
        responses.extend(std::iter::repeat((Method::Get, 200)).take(10));
        responses.extend([(Method::Delete, 204), (Method::Get, 404), (Method::Get, 200),
            (Method::Get, 404), (Method::Get, 404)]);
        let result = confirm_audio_delete(|| { allowed += 1; Ok(()) }, |method| {
            let (expected, status) = responses.pop_front().unwrap();
            assert_eq!(method, expected);
            Ok(status)
        }, || {});
        assert_eq!(result, Ok(Reply::Saved));
        assert_eq!(allowed, 2);
        assert!(responses.is_empty());
    }

    #[test]
    fn playlist_delete_never_retries_after_the_signed_permission_is_lost() {
        let mut checks = 0;
        let mut deletes = 0;
        let result = confirm_audio_delete(|| {
            checks += 1;
            if checks == 1 { Ok(()) } else { Err(Error::Forbidden) }
        }, |method| {
            if method == Method::Delete { deletes += 1; Ok(500) } else { Ok(200) }
        }, || {});
        assert_eq!(result, Err(Error::Forbidden));
        assert_eq!(deletes, 1);
    }

    #[test]
    fn deleting_audio_playlist_requires_the_current_item_delete_permission() {
        let id = "e311100000000000000000000000001";
        for allowed in [false, true] {
            let mut deleted = false;
            let reply = Request::Delete { playlist: id.into() }.run_kind("viewer", true, &mut |method, path, _| {
                match method {
                    Method::Get if path.starts_with("/Items/") => Ok(serde_json::to_vec(&json!({"Id":id,"Type":"Playlist","MediaType":"Audio","CanDelete":allowed})).unwrap()),
                    Method::Get if path.starts_with("/Playlists/") => Ok(serde_json::to_vec(&json!({"CanEdit":true})).unwrap()),
                    Method::Delete => { assert_eq!(path, format!("/Items/{id}")); deleted = true; Ok(Vec::new()) }
                    _ => panic!("unexpected playlist request"),
                }
            });
            assert_eq!(deleted, allowed);
            assert_eq!(reply, if allowed { Ok(Reply::Saved) } else { Err(Error::Forbidden) });
        }
    }

    #[test]
    fn audio_playlist_creation_and_duplicate_addition_are_audio_and_permission_bound() {
        let song = "e311100000000000000000000000001";
        let key = ids::rating_key(song);
        let mut requests = Vec::new();
        let reply = Request::Create { name: "Mix".into(), item: Some(key.clone()) }.run_kind("viewer", true,
            &mut |method, path, body| {
                assert_eq!(method, Method::Post);
                assert_eq!(path, "/Playlists");
                let body = body.unwrap();
                assert_eq!(body["MediaType"], "Audio");
                assert_eq!(body["Ids"], json!([song]));
                Ok(json!({"Id":"fixture"}).to_string().into_bytes())
            }).unwrap();
        assert!(matches!(reply, Reply::Created(_)));
        let reply = Request::Add { playlist: "fixture".into(), item: key }.run_kind("viewer", true,
            &mut |method, path, body| {
                requests.push((method, path.to_owned()));
                assert!(body.is_none());
                if path.ends_with("/Users/viewer") { return Ok(br#"{"CanEdit":true}"#.to_vec()); }
                assert!(path.contains("/Items?ids="));
                Ok(Vec::new())
            }).unwrap();
        assert_eq!(reply, Reply::Saved);
        assert_eq!(requests.len(), 2);
        let denied = Request::Rename { playlist: "fixture".into(), name: "Changed".into() }.run_kind("viewer", true,
            &mut |method, path, _| {
                assert_eq!(method, Method::Get);
                assert!(path.ends_with("/Users/viewer"));
                Ok(br#"{"CanEdit":false}"#.to_vec())
            });
        assert_eq!(denied, Err(Error::Forbidden));
    }

    #[test]
    fn audio_queue_creation_verifies_actual_order_and_repeated_occurrences() {
        let first = "e311100000000000000000000000001";
        let second = "e311100000000000000000000000002";
        let songs = vec![ids::intern(first), ids::intern(second), ids::intern(first)];
        for (actual, expected, count) in [
            (Some(vec![first, second, first]), QueueVerification::Exact, Some(3)),
            (Some(vec![first, second]), QueueVerification::DuplicatesOmitted, Some(2)),
            (Some(vec![second, first]), QueueVerification::Different, Some(2)),
            (None, QueueVerification::Unavailable, None),
        ] {
            let reply = Request::CreateAudioQueue { name: "Queue".into(), songs: songs.clone() }.run_kind("viewer", true,
                &mut |method, path, body| {
                    if method == Method::Get {
                        assert_eq!(path, "/Playlists/fixture");
                        return actual.as_ref().map(|ids| json!({"ItemIds":ids}).to_string().into_bytes()).ok_or(Error::Failed);
                    }
                    assert_eq!(method, Method::Post);
                    assert_eq!(path, "/Playlists");
                    let body = body.unwrap();
                    assert_eq!(body["MediaType"], "Audio");
                    assert_eq!(body["Ids"], json!([first, second, first]));
                    assert_eq!(body["IsPublic"], false);
                    Ok(br#"{"Id":"fixture"}"#.to_vec())
                }).unwrap();
            let Reply::CreatedQueue { playlist, verification } = reply else { panic!("created playlist"); };
            assert_eq!(verification, expected);
            assert_eq!(playlist.count, count);
        }
    }

    #[test]
    fn audio_playlist_picker_only_returns_editable_audio_lists() {
        let lists = Request::List.run_kind("viewer", true, &mut |_method, path, _| {
            if path.starts_with("/Items?") {
                return Ok(json!({"Items":[
                    {"Id":"editable", "Name":"Editable", "MediaType":"Audio"},
                    {"Id":"readonly", "Name":"Read only", "MediaType":"Audio"},
                    {"Id":"video", "Name":"Video", "MediaType":"Video"}
                ],"TotalRecordCount":3}).to_string().into_bytes());
            }
            Ok(json!({"CanEdit":path.contains("editable")}).to_string().into_bytes())
        }).unwrap();
        let Reply::Lists(lists) = lists else { panic!("lists"); };
        assert_eq!(lists.iter().map(|list| list.id.as_str()).collect::<Vec<_>>(), ["editable"]);
    }


    #[test]
    fn list_pages_remain_scoped_to_the_viewer_and_filter_audio() {
        let result = Request::List.run("viewer", &mut |method, path, _| {
            assert_eq!(method, Method::Get);
            assert_eq!(path.matches('?').count(), 1);
            assert!(path.contains("IncludeItemTypes=Playlist"));
            assert!(path.contains("&userId=viewer&"));
            assert!(path.contains("EnableImages=true"));
            assert!(path.contains("ChildCount"));
            let (id, kind) = if path.contains("StartIndex=0") {
                ("a", "Audio")
            } else {
                ("v", "Video")
            };
            Ok(
                json!({"TotalRecordCount":2,"Items":[{"Id":id,"Name":id,"MediaType":kind}]})
                    .to_string()
                    .into_bytes(),
            )
        });
        assert_eq!(
            result,
            Ok(Reply::Lists(vec![Playlist {
                id: "v".into(),
                name: "v".into(),
                ..Default::default()
            }]))
        );
        assert_eq!(unique_ids(["a", "a"].into_iter()), Err(Error::Failed));
        assert_eq!(unique_ids([""].into_iter()), Err(Error::Failed));
    }

    #[test]
    fn creating_with_a_title_is_one_private_video_playlist_request() {
        let item = "22222222222222222222222222222222";
        let key = ids::rating_key(item);
        let request = Request::Create {
            name: " Family & friends ".into(),
            item: Some(key),
        };
        let result = request.run("viewer", &mut |method, path, body| {
            assert_eq!((method, path), (Method::Post, "/Playlists"));
            assert_eq!(
                body,
                Some(json!({"Name":"Family & friends", "UserId":"viewer",
                "MediaType":"Video", "IsPublic":false, "Ids":[item]}))
            );
            Ok(br#"{"Id":"p"}"#.to_vec())
        });
        assert_eq!(
            result,
            Ok(Reply::Created(Playlist {
                id: "p".into(),
                name: "Family & friends".into(),
                count: Some(1),
                ..Default::default()
            }))
        );
        let invalid = Request::Create {
            name: "  ".into(),
            item: None,
        };
        assert_eq!(
            invalid.run("viewer", &mut |_, _, _| unreachable!()),
            Err(Error::Failed)
        );
    }

    #[test]
    fn a_rename_changes_only_the_name() {
        let result = Request::Rename {
            playlist: "p".into(),
            name: "New name".into(),
        }
        .run("viewer", &mut |method, path, body| {
            assert_eq!((method, path), (Method::Post, "/Playlists/p"));
            assert_eq!(body, Some(json!({"Name":"New name"})));
            Ok(vec![])
        });
        assert_eq!(result, Ok(Reply::Saved));
    }

    #[test]
    fn adding_an_existing_title_performs_no_write() {
        let guid = "abcdef01-2345-6789-abcd-0123456789ab";
        let req = Request::Add { playlist: "p".into(), item: ids::rating_key(guid) };
        let mut calls = Vec::new();
        let result = req.run("viewer", &mut |method, path, _| {
            calls.push((method, path.to_owned()));
            Ok(json!({"ItemIds":[guid.to_uppercase()]}).to_string().into_bytes())
        });
        assert_eq!(calls, [(Method::Get, "/Playlists/p".to_string())]);
        assert_eq!(result, Ok(Reply::AlreadyPresent));
    }

    #[test]
    fn adding_a_new_title_posts_once_to_the_selected_playlist() {
        let guid = "abcdef0123456789abcd0123456789ab";
        let req = Request::Add { playlist: "p".into(), item: ids::rating_key(guid) };
        let mut calls = Vec::new();
        let result = req.run("viewer", &mut |method, path, _| {
            calls.push((method, path.to_owned()));
            Ok(br#"{"ItemIds":[]}"#.to_vec())
        });
        assert_eq!(calls, [
            (Method::Get, "/Playlists/p".to_owned()),
            (Method::Post, format!("/Playlists/p/Items?ids={guid}")),
        ]);
        assert_eq!(result, Ok(Reply::Saved));
    }

    #[test]
    fn duplicate_titles_keep_the_entry_id_across_pages_and_edits() {
        let media_id = "11111111111111111111111111111111";
        let mut page = 0;
        let result = Request::Entries { playlist:"p".into() }.run("viewer", &mut |method, path, _| {
            assert_eq!(method, Method::Get);
            assert!(path.starts_with("/Playlists/p/Items?"));
            assert!(path.contains(&format!("StartIndex={page}")));
            let id = format!("occurrence-{page}");
            page += 1;
            Ok(json!({"TotalRecordCount":2,"Items":[{"Id":media_id,"Name":"Pilot","Type":"Episode",
                "PlaylistItemId":id,"SeriesName":"Show","ParentIndexNumber":1,"IndexNumber":1}]}).to_string().into_bytes())
        }).unwrap();
        let Reply::Entries(rows) = result else {
            panic!("expected entries")
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].rating_key, rows[1].rating_key);
        assert_eq!(rows[0].name, "Show · S01E01 · Pilot");
        assert_ne!(rows[0].id, rows[1].id);
        let entry = rows[1].id.clone();
        for (req, method, path) in [
            (
                Request::Move {
                    playlist: "p".into(),
                    entry: entry.clone(),
                    index: 0,
                },
                Method::Post,
                "/Playlists/p/Items/occurrence-1/Move/0",
            ),
            (
                Request::Remove {
                    playlist: "p".into(),
                    entry,
                },
                Method::Delete,
                "/Playlists/p/Items?entryIds=occurrence-1",
            ),
        ] {
            assert_eq!(
                req.run("viewer", &mut |m, p, body| {
                    assert_eq!((m, p, body), (method, path, None));
                    Ok(vec![])
                }),
                Ok(Reply::Saved)
            );
        }
    }

    #[test]
    fn playlist_covers_and_movie_details_use_the_library_image_paths() {
        let film = "12222222222222222222222222222222";
        let entry_rows = Request::Entries { playlist: "p".into() }.run("viewer", &mut |_, path, _| {
            assert!(path.contains("EnableImages=true") && path.contains("Genres") && path.contains("Overview"));
            Ok(json!({"TotalRecordCount":1,"Items":[{"Id":film,"Name":"Dusk","Type":"Movie",
                "PlaylistItemId":"occurrence","ImageTags":{"Primary":"p1"},"ProductionYear":2024,
                "Overview":"Across the mountains.","RunTimeTicks":54000000000i64,
                "CommunityRating":7.7,"OfficialRating":"PG","Genres":["Drama","Mystery"]}]}).to_string().into_bytes())
        });
        let Reply::Entries(rows) = entry_rows.unwrap() else { panic!("expected entries") };
        let movie = &rows[0];
        assert_eq!(movie.id, "occurrence");
        assert_eq!(movie.rating_key, ids::rating_key(film));
        assert_eq!(movie.thumb, images::art_path(film, "thumb", Some("p1")));
        assert_eq!(movie.overview, "Across the mountains.");
        assert_eq!((movie.year, movie.runtime_ms, movie.rating), (Some(2024), Some(5_400_000), Some(7.7)));
        assert_eq!(movie.certificate, "PG");
        assert_eq!(movie.genres, ["Drama", "Mystery"]);

        let dto: BaseItemDto = serde_json::from_value(json!({"Id":film,"Name":"Weekend","ChildCount":2,
            "Overview":"Our favourites","ImageTags":{"Primary":"cover"}})).unwrap();
        let playlist = Playlist::from(dto);
        assert_eq!(playlist.thumb, images::art_path(film, "thumb", Some("cover")));
        assert_eq!(playlist.count, Some(2));
        assert_eq!(playlist.overview, "Our favourites");
    }

    #[test]
    fn episodes_use_show_posters_and_missing_movie_facts_remain_absent() {
        let series = "33333333333333333333333333333333";
        let it: BaseItemDto = serde_json::from_value(json!({"Id":"21111111111111111111111111111111",
            "Name":"Pilot","Type":"Episode","SeriesId":series,"SeriesPrimaryImageTag":"portrait",
            "ImageTags":{"Primary":"still"},"RunTimeTicks":0})).unwrap();
        let entry = Entry::from(it);
        assert_eq!(entry.thumb, images::art_path(series, "thumb", Some("portrait")));
        assert_eq!((entry.year, entry.runtime_ms, entry.rating), (None, None, None));
        assert!(entry.genres.is_empty());
        assert!(entry.certificate.is_empty());
        assert!(entry.overview.is_empty());
    }

    #[test]
    fn repeated_ids_on_jellyfin_12_edit_only_the_selected_occurrence() {
        let a = "123456789abcdef00123456789abcdef";
        let b = "abcdef0123456789abcdef0123456789";
        let rows = [a, b, a].map(|id| json!({"Id":id,"PlaylistItemId":id,"Name":id}));
        let items: Vec<BaseItemDto> = serde_json::from_value(json!(rows)).unwrap();
        let rows = entries(items.into_iter().map(|item| (item.id.clone(), Entry::from(item))).collect());
        assert_ne!(rows[0].id, rows[2].id);
        assert_eq!(rows[1].id, b);
        let playlist = "p".to_owned();
        let entry = rows[2].id.clone();
        for (req, expected) in [
            (
                Request::Move {
                    playlist: playlist.clone(),
                    entry: entry.clone(),
                    index: 0,
                },
                json!([a, a, b]),
            ),
            (
                Request::Remove {
                    playlist: playlist.clone(),
                    entry: entry.clone(),
                },
                json!([a, b]),
            ),
        ] {
            let mut calls = 0;
            assert_eq!(
                req.run("viewer", &mut |method, path, payload| {
                    assert_eq!(path, "/Playlists/p");
                    calls += 1;
                    if calls == 1 {
                        assert_eq!(method, Method::Get);
                        return Ok(json!({"ItemIds":[a,b,a]}).to_string().into_bytes());
                    }
                    assert_eq!(method, Method::Post);
                    assert_eq!(payload, Some(json!({"Ids":expected})));
                    Ok(Vec::new())
                }),
                Ok(Reply::Saved)
            );
            assert_eq!(calls, 2);
        }
        let result = Request::Remove { playlist, entry }.run("viewer", &mut |method, _, _| {
            assert_eq!(
                method,
                Method::Get,
                "a concurrent edit requires another read before writing"
            );
            Ok(json!({"ItemIds":[b,a,a]}).to_string().into_bytes())
        });
        assert_eq!(result, Err(Error::Failed));
    }
}
