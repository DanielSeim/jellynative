//! Signed DVR browse and editor data. Recordings are media item IDs; timer IDs have their own
//! namespace and must never be treated as media item identities.
use super::{can_manage, capture, get, guid, Error};
use crate::catalog::ServerId;
use crate::http::Method;
use crate::jf::{
    api::Q,
    convert::iso_to_unix,
    ids, images,
    models::{BaseItemDto, QueryResult},
};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tab {
    Recordings,
    Schedule,
    Series,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Recording,
    Folder,
    Timer,
    SeriesTimer,
}

#[derive(Clone, Debug)]
pub(crate) struct Tile {
    pub kind: Kind,
    pub id: String,
    pub name: String,
    pub secondary: String,
    pub artwork: String,
    pub channel: String,
    pub channel_art: String,
    pub any_time: bool,
    pub any_channel: bool,
    pub start: Option<i64>,
    pub end: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Latest,
    Folders,
    Active,
    Scheduled,
    Series,
}

#[derive(Clone, Debug)]
pub(crate) struct Shelf {
    pub section: Section,
    pub cards: Vec<Tile>,
}

#[derive(Clone, Debug)]
pub(crate) struct Catalogue {
    pub shelves: Vec<Shelf>,
    pub can_manage: bool,
    pub total: usize,
    pub start: usize,
    pub received: usize,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "PascalCase")]
struct Timer {
    id: String,
    name: String,
    channel_id: Option<String>,
    channel_name: Option<String>,
    channel_primary_image_tag: Option<String>,
    channel_number: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    program_id: Option<String>,
    parent_thumb_item_id: Option<String>,
    parent_thumb_image_tag: Option<String>,
    image_tags: std::collections::HashMap<String, String>,
    record_any_time: bool,
    record_any_channel: bool,
    record_new_only: bool,
    skip_episodes_in_library: bool,
    keep_up_to: i64,
    pre_padding_seconds: i64,
    post_padding_seconds: i64,
}

fn time(value: Option<&str>) -> Option<i64> {
    value.map(iso_to_unix).filter(|time| *time > 0)
}

fn media(item: BaseItemDto, kind: Kind) -> Option<Tile> {
    let identity = guid(&item.id).ok()?;
    let artwork = [images::thumb(&item), images::backdrop(&item)]
        .into_iter()
        .find(|art| !art.is_empty())
        .unwrap_or_default();
    let mut name = item.name.clone();
    let mut secondary = item
        .production_year
        .map(|year| year.to_string())
        .unwrap_or_default();
    if let Some(series) = item.series_name.as_deref().filter(|name| !name.is_empty()) {
        name = series.to_owned();
        if let (Some(season), Some(episode)) = (item.parent_index_number, item.index_number) {
            secondary = format!("S{season}:E{episode} - {}", item.name);
        } else {
            secondary = item.name.clone();
        }
    }
    let channel_art = images::art_path(
        item.channel_id.as_deref().unwrap_or(""),
        "thumb",
        item.channel_primary_image_tag.as_deref(),
    );
    let id = ids::rating_key(&identity);
    if id.is_empty() {
        return None;
    }
    Some(Tile {
        kind,
        id,
        name,
        secondary,
        artwork,
        channel: item.channel_name.unwrap_or_default(),
        channel_art,
        any_time: false,
        any_channel: false,
        start: time(item.start_date.as_deref()),
        end: time(item.end_date.as_deref()),
    })
}

fn timer(item: Timer, kind: Kind) -> Option<Tile> {
    let identity = guid(&item.id).ok()?;
    let artwork = images::art_path(
        item.program_id.as_deref().unwrap_or(""),
        "thumb",
        item.image_tags.get("Primary").map(String::as_str),
    );
    let artwork = if artwork.is_empty() {
        images::art_path(
            item.parent_thumb_item_id.as_deref().unwrap_or(""),
            "thumb",
            item.parent_thumb_image_tag.as_deref(),
        )
    } else {
        artwork
    };
    let channel_art = images::art_path(
        item.channel_id.as_deref().unwrap_or(""),
        "thumb",
        item.channel_primary_image_tag.as_deref(),
    );
    let channel = item
        .channel_name
        .or(item.channel_number)
        .unwrap_or_default();
    Some(Tile {
        kind,
        id: identity,
        name: item.name,
        secondary: String::new(),
        artwork,
        channel,
        channel_art,
        any_time: item.record_any_time,
        any_channel: item.record_any_channel,
        start: time(item.start_date.as_deref()),
        end: time(item.end_date.as_deref()),
    })
}

const RECORDING_FIELDS: &str = "CanDelete,PrimaryImageAspectRatio";
const RECORDING_IMAGES: &str = "Primary,Thumb,Backdrop";

pub(crate) fn list(sid: ServerId, binding: (u32, u32), tab: Tab) -> Result<Catalogue, Error> {
    let session = capture(sid, binding)?;
    let managed = can_manage(&session)?;
    let recording_query = Q::new("/LiveTv/Recordings")
        .s("UserId", &session.user)
        .s("Fields", RECORDING_FIELDS)
        .s("EnableImageTypes", RECORDING_IMAGES)
        .b("EnableTotalRecordCount", false);
    let shelves = match tab {
        Tab::Recordings => {
            let recent: QueryResult<BaseItemDto> =
                get(&session, &recording_query.i("Limit", 12).build())?;
            let folders: QueryResult<BaseItemDto> = get(
                &session,
                &Q::new("/LiveTv/Recordings/Folders")
                    .s("UserId", &session.user)
                    .build(),
            )?;
            vec![
                Shelf {
                    section: Section::Latest,
                    cards: recent
                        .items
                        .into_iter()
                        .filter_map(|row| media(row, Kind::Recording))
                        .collect(),
                },
                Shelf {
                    section: Section::Folders,
                    cards: folders
                        .items
                        .into_iter()
                        .filter_map(|row| media(row, Kind::Folder))
                        .collect(),
                },
            ]
        }
        Tab::Schedule => {
            let active: QueryResult<BaseItemDto> =
                get(&session, &recording_query.b("IsInProgress", true).build())?;
            let upcoming: QueryResult<Timer> = get(
                &session,
                &Q::new("/LiveTv/Timers")
                    .b("IsActive", false)
                    .b("IsScheduled", true)
                    .build(),
            )?;
            vec![
                Shelf {
                    section: Section::Active,
                    cards: active
                        .items
                        .into_iter()
                        .filter_map(|row| media(row, Kind::Recording))
                        .collect(),
                },
                Shelf {
                    section: Section::Scheduled,
                    cards: upcoming
                        .items
                        .into_iter()
                        .filter_map(|row| timer(row, Kind::Timer))
                        .collect(),
                },
            ]
        }
        Tab::Series => {
            let timers: QueryResult<Timer> = get(
                &session,
                &Q::new("/LiveTv/SeriesTimers")
                    .s("SortBy", "SortName")
                    .s("SortOrder", "Ascending")
                    .build(),
            )?;
            vec![Shelf {
                section: Section::Series,
                cards: timers
                    .items
                    .into_iter()
                    .filter_map(|row| timer(row, Kind::SeriesTimer))
                    .collect(),
            }]
        }
    };
    let received = shelves.iter().map(|shelf| shelf.cards.len()).sum();
    Ok(Catalogue {
        shelves,
        can_manage: managed,
        total: received,
        start: 0,
        received,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Settings {
    pub kind: Kind,
    pub id: String,
    pub name: String,
    pub channel: String,
    pub start: Option<i64>,
    pub pre_seconds: i64,
    pub post_seconds: i64,
    pub new_only: bool,
    pub skip_existing: bool,
    pub any_channel: bool,
    pub any_time: bool,
    pub keep_up_to: i64,
}

fn timer_path(kind: Kind, id: &str) -> Result<String, Error> {
    let id = guid(id)?;
    let route = match kind {
        Kind::Timer => "Timers",
        Kind::SeriesTimer => "SeriesTimers",
        _ => return Err(Error::Failed),
    };
    Ok(format!("/LiveTv/{route}/{id}"))
}

fn settings(kind: Kind, id: &str, raw: &serde_json::Value) -> Result<Settings, Error> {
    let item: Timer = serde_json::from_value(raw.clone()).map_err(|_| Error::Failed)?;
    if guid(&item.id)? != guid(id)? {
        return Err(Error::Failed);
    }
    Ok(Settings {
        kind,
        id: guid(id)?,
        name: item.name,
        channel: item
            .channel_name
            .or(item.channel_number)
            .unwrap_or_default(),
        start: time(item.start_date.as_deref()),
        pre_seconds: item.pre_padding_seconds,
        post_seconds: item.post_padding_seconds,
        new_only: item.record_new_only,
        skip_existing: item.skip_episodes_in_library,
        any_channel: item.record_any_channel,
        any_time: item.record_any_time,
        keep_up_to: item.keep_up_to,
    })
}

pub(crate) fn load(
    sid: ServerId,
    binding: (u32, u32),
    kind: Kind,
    id: &str,
) -> Result<Settings, Error> {
    let session = capture(sid, binding)?;
    if !can_manage(&session)? {
        return Err(Error::Forbidden);
    }
    let raw: serde_json::Value = get(&session, &timer_path(kind, id)?)?;
    settings(kind, id, &raw)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Listing {
    Tab(Tab),
    Latest,
    Folder(String),
}

pub(crate) fn page(
    sid: ServerId,
    binding: (u32, u32),
    listing: Listing,
    start: usize,
) -> Result<Catalogue, Error> {
    if let Listing::Tab(tab) = listing {
        return list(sid, binding, tab);
    }
    let session = capture(sid, binding)?;
    let managed = can_manage(&session)?;
    let query = match listing {
        Listing::Latest => Q::new("/LiveTv/Recordings")
            .s("UserId", &session.user)
            .b("IsInProgress", false),
        Listing::Folder(key) => {
            let id = ids::guid_of_key(&key).ok_or(Error::Failed)?;
            Q::new("/Items")
                .s("UserId", &session.user)
                .s("ParentId", &id)
                .b("Recursive", false)
                .s("SortBy", "SortName")
                .s("SortOrder", "Ascending")
        }
        Listing::Tab(_) => unreachable!(),
    };
    let result: QueryResult<BaseItemDto> = get(
        &session,
        &query
            .i("StartIndex", start as i64)
            .i("Limit", 300)
            .s("Fields", RECORDING_FIELDS)
            .s("EnableImageTypes", RECORDING_IMAGES)
            .build(),
    )?;
    let received = result.items.len();
    let total = (result.total_record_count.max(0) as usize).max(start.saturating_add(received));
    let cards = result
        .items
        .into_iter()
        .filter_map(|row| {
            let kind = if row.is_folder {
                Kind::Folder
            } else {
                Kind::Recording
            };
            media(row, kind)
        })
        .collect();
    Ok(Catalogue {
        shelves: vec![Shelf {
            section: Section::Latest,
            cards,
        }],
        can_manage: managed,
        total,
        start,
        received,
    })
}

fn patch<T: PartialEq + serde::Serialize>(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    field: &str,
    before: &T,
    after: &T,
    current: &T,
) -> Result<(), Error> {
    if before != after {
        if current != before {
            return Err(Error::Failed);
        }
        obj.insert(
            field.into(),
            serde_json::to_value(after).map_err(|_| Error::Failed)?,
        );
    }
    Ok(())
}

/// Update only stock form fields; preserve fresh server-owned identity and unrelated preferences.
pub(crate) fn save(
    sid: ServerId,
    binding: (u32, u32),
    before: &Settings,
    after: &Settings,
) -> Result<Settings, Error> {
    let session = capture(sid, binding)?;
    if !can_manage(&session)? {
        return Err(Error::Forbidden);
    }
    if before.id != after.id || before.kind != after.kind {
        return Err(Error::Failed);
    }
    let path = timer_path(before.kind, &before.id)?;
    let mut raw: serde_json::Value = get(&session, &path)?;
    let current = settings(before.kind, &before.id, &raw)?;
    let obj = raw.as_object_mut().ok_or(Error::Failed)?;
    if after.pre_seconds < 0
        || after.post_seconds < 0
        || after.pre_seconds > i32::MAX as i64
        || after.post_seconds > i32::MAX as i64
        || !(0..=50).contains(&after.keep_up_to)
    {
        return Err(Error::Failed);
    }
    patch(
        obj,
        "PrePaddingSeconds",
        &before.pre_seconds,
        &after.pre_seconds,
        &current.pre_seconds,
    )?;
    patch(
        obj,
        "PostPaddingSeconds",
        &before.post_seconds,
        &after.post_seconds,
        &current.post_seconds,
    )?;
    if before.kind == Kind::SeriesTimer {
        patch(
            obj,
            "RecordNewOnly",
            &before.new_only,
            &after.new_only,
            &current.new_only,
        )?;
        patch(
            obj,
            "SkipEpisodesInLibrary",
            &before.skip_existing,
            &after.skip_existing,
            &current.skip_existing,
        )?;
        patch(
            obj,
            "RecordAnyChannel",
            &before.any_channel,
            &after.any_channel,
            &current.any_channel,
        )?;
        patch(
            obj,
            "RecordAnyTime",
            &before.any_time,
            &after.any_time,
            &current.any_time,
        )?;
        patch(
            obj,
            "KeepUpTo",
            &before.keep_up_to,
            &after.keep_up_to,
            &current.keep_up_to,
        )?;
    }
    let body = serde_json::to_vec(&raw).map_err(|_| Error::Failed)?;
    session.send(Method::Post, &path, Some(&body))?;
    for _ in 0..5 {
        let updated: serde_json::Value = get(&session, &path)?;
        let observed = settings(before.kind, &before.id, &updated)?;
        let matches = |before: i64, after: i64, actual: i64| before == after || after == actual;
        let number_ok = matches(before.pre_seconds, after.pre_seconds, observed.pre_seconds)
            && matches(
                before.post_seconds,
                after.post_seconds,
                observed.post_seconds,
            )
            && matches(before.keep_up_to, after.keep_up_to, observed.keep_up_to);
        let boolean_ok = (before.new_only == after.new_only || after.new_only == observed.new_only)
            && (before.skip_existing == after.skip_existing
                || after.skip_existing == observed.skip_existing)
            && (before.any_channel == after.any_channel
                || after.any_channel == observed.any_channel)
            && (before.any_time == after.any_time || after.any_time == observed.any_time);
        if number_ok && boolean_ok {
            return Ok(observed);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(Error::Failed)
}

pub(crate) fn cancel(
    sid: ServerId,
    binding: (u32, u32),
    kind: Kind,
    id: &str,
) -> Result<(), Error> {
    let session = capture(sid, binding)?;
    if !can_manage(&session)? {
        return Err(Error::Forbidden);
    }
    let path = timer_path(kind, id)?;
    let raw: serde_json::Value = get(&session, &path)?;
    let _ = settings(kind, id, &raw)?;
    session.send(Method::Delete, &path, None)?;
    let listing = if kind == Kind::Timer {
        "/LiveTv/Timers"
    } else {
        "/LiveTv/SeriesTimers"
    };
    let id = guid(id)?;
    for _ in 0..5 {
        let result: QueryResult<Timer> = get(&session, listing)?;
        if !result
            .items
            .iter()
            .any(|item| ids::normalize(&item.id) == id)
        {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(Error::Failed)
}

#[derive(Clone, Debug)]
pub(crate) enum Edit {
    Load { kind: Kind, id: String },
    Save { before: Settings, after: Settings },
    Cancel { kind: Kind, id: String },
}
#[derive(Clone, Debug)]
pub(crate) enum Edited {
    Settings(Settings),
    Cancelled,
}

pub(crate) fn edit(sid: ServerId, binding: (u32, u32), command: Edit) -> Result<Edited, Error> {
    match command {
        Edit::Load { kind, id } => load(sid, binding, kind, &id).map(Edited::Settings),
        Edit::Save { before, after } => save(sid, binding, &before, &after).map(Edited::Settings),
        Edit::Cancel { kind, id } => cancel(sid, binding, kind, &id).map(|_| Edited::Cancelled),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_timer_patch_retains_unrelated_server_fields_and_rejects_a_concurrent_change() {
        let mut raw =
            serde_json::json!({"PrePaddingSeconds":60,"Name":"Fixture","KeepUntil":"UntilDeleted"});
        let obj = raw.as_object_mut().unwrap();
        assert_eq!(patch(obj, "PrePaddingSeconds", &60, &120, &60), Ok(()));
        assert_eq!(raw["PrePaddingSeconds"], 120);
        assert_eq!(raw["KeepUntil"], "UntilDeleted");
        let obj = raw.as_object_mut().unwrap();
        assert_eq!(
            patch(obj, "PrePaddingSeconds", &60, &180, &120),
            Err(Error::Failed)
        );
        assert_eq!(raw["PrePaddingSeconds"], 120);
    }
    #[test]
    fn returned_timer_identity_must_match_the_selected_timer() {
        let id = "11111111111111111111111111111111";
        let other = "22222222222222222222222222222222";
        let raw = serde_json::json!({"Id":id,"Name":"Fixture","PrePaddingSeconds":90});
        assert_eq!(settings(Kind::Timer, other, &raw), Err(Error::Failed));
        assert_eq!(settings(Kind::Timer, id, &raw).unwrap().pre_seconds, 90);
    }
}
