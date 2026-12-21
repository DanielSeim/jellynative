//! The Jellyfin operations.
//!
//! `Client::jf()` hands one of these out when the client's origin is a Jellyfin seat
//! ([`super::seat`]). The list stores ask it for Jellyfin results directly — [`JfShelf`]s,
//! [`JfPage`]s, [`JfSearch`] and `BaseItemDto` rows — and build their own screen rows from them.
//! The detail, playback and timeline ops still answer in the catalog record types the player and
//! the route planner read, through `catalog::Client`'s delegation. Requests go through
//! `Client::jf_send` — the one [`crate::http`] door, origin, resolve pin and credential gate —
//! with the `Authorization: MediaBrowser …` header.
use super::models::*;
use super::{convert, ids, seat, url};
use crate::http::Method;
use crate::catalog::collections::CollectionOutcome;
use crate::catalog::{
    Client, Hub, LibrarySection, MediaContainer, Meta, MetaType, Metadata, SectionQuery,
    SortOption, Tag,
};
use serde::de::DeserializeOwned;

/// Keep Jellyfin's wire names consistent with the typed DTOs, including through a proxy.
pub(super) const ACCEPT_JELLYFIN_JSON: &str =
    "Accept: application/json; profile=\"PascalCase\", application/json;q=0.8";

/// One Home or Library shelf as Jellyfin answered it.
#[derive(Debug, Default, Clone)]
pub struct JfShelf {
    /// The locale-independent shelf id Home and the Library key titles and focus memory by
    /// (`home.movies.recent`, `tv.ondeck.{section}`, …).
    pub identifier: String,
    pub title: String,
    pub key: String,
    /// The library the shelf lists, 0 for none; and that library's name.
    pub section: i64,
    pub library: String,
    pub items: Vec<BaseItemDto>,
}

/// Home's Live TV shelf: the server's channels with what each has on now ([`live_shelf`]).
pub const LIVE_SHELF: &str = "home.livetv.onnow";
pub const ACTIVE_RECORDINGS_SHELF: &str = "home.livetv.active";
const ACTIVE_RECORDINGS_PATH: &str = "/LiveTv/Recordings?IsInProgress=true";
pub const HOME_AUDIO_RESUME: &str = "home.audio.resume";
pub const HOME_MUSIC_RECENT: &str = "home.music.recent";
pub const MY_MEDIA_SHELF: &str = "home.mymedia";
pub const NEXT_UP_SHELF: &str = "home.nextup";
const NEXT_UP_PATH: &str = "/Shows/NextUp";

/// The On Now shelf for `channels`, or none when the server has no channel for this user (Live TV
/// off, no tuner, or not enabled for them). Its title is English, like the other server-built shelf
/// titles; `catalog::hub_title` keeps a title it has no translation for.
pub fn live_shelf(channels: Vec<BaseItemDto>) -> Option<JfShelf> {
    (!channels.is_empty()).then(|| JfShelf {
        identifier: LIVE_SHELF.into(),
        title: "On Now".into(),
        key: String::new(),
        section: 0,
        library: String::new(),
        items: channels,
    })
}

/// Home's shelves, and whether the Live TV channel request answered at all: a failed one is not a
/// server without channels, so Home keeps the On Now shelf it had (`catalog_fetch::landed_ok`).
pub struct JfHome {
    pub shelves: Vec<JfHomeShelf>,
    pub live_answered: bool,
}

/// A populated or unanswered Home shelf in the server's view order.
pub enum JfHomeShelf {
    Items(JfShelf),
    Unanswered { identifier: &'static str, key: String },
}

impl JfHomeShelf {
    pub fn identifier(&self) -> &str {
        match self {
            Self::Items(shelf) => &shelf.identifier,
            Self::Unanswered { identifier, .. } => identifier,
        }
    }
}

/// One page of a library listing.
#[derive(Default)]
pub struct JfPage {
    pub items: Vec<BaseItemDto>,
    pub total: i64,
    pub start: i64,
    /// The sort menu, when the query asked for it.
    pub meta: Option<Meta>,
}

/// A search answer: title hits per [`SEARCH_GROUPS`] type, in that order, and person hits.
#[derive(Debug, Default, Clone)]
pub struct JfSearch {
    pub groups: Vec<(&'static str, Vec<BaseItemDto>)>,
    pub people: Vec<BaseItemDto>,
}

/// `(Jellyfin Type, shelf kind, heading)` for each title group a search returns.
pub const SEARCH_GROUPS: [(&str, &str, &str); 4] = [
    ("Movie", "movie", "Movies"),
    ("Series", "show", "Shows"),
    ("Episode", "episode", "Episodes"),
    ("BoxSet", "collection", "Collections"),
];

/// `Fields=` for list endpoints: what a poster grid and a shelf draw, without the per-item
/// `MediaSources` a detail page needs (those make a 50-row page ~40x larger).
pub(super) const LIST_FIELDS: &str =
    "PrimaryImageAspectRatio,Overview,Genres,DateCreated,ChildCount,RecursiveItemCount,ProviderIds,Taglines";
/// …and for rows that may be PLAYED straight from the list (episodes, Up Next, Continue
/// Watching): those need their media sources so the route can pick a part without a detail read.
pub(super) const PLAYABLE_FIELDS: &str =
    "PrimaryImageAspectRatio,Overview,Genres,DateCreated,ChildCount,RecursiveItemCount,ProviderIds,Taglines,MediaSources,Chapters";

/// Percent-encoded query assembly — the JF twin of `plex::QueryBuilder`, over the same encoder.
pub(crate) struct Q {
    path: String,
    parts: Vec<String>,
}

impl Q {
    pub(crate) fn new(path: impl Into<String>) -> Self {
        Self { path: path.into(), parts: Vec::new() }
    }
    pub(crate) fn s(mut self, k: &str, v: &str) -> Self {
        if !v.is_empty() {
            self.parts.push(format!("{k}={}", crate::catalog::urlenc_str(v)));
        }
        self
    }
    pub(crate) fn i(mut self, k: &str, v: i64) -> Self {
        self.parts.push(format!("{k}={v}"));
        self
    }
    pub(crate) fn b(self, k: &str, v: bool) -> Self {
        self.s(k, if v { "true" } else { "false" })
    }
    pub(crate) fn build(self) -> String {
        if self.parts.is_empty() {
            self.path
        } else {
            let sep = if self.path.contains('?') { '&' } else { '?' };
            format!("{}{sep}{}", self.path, self.parts.join("&"))
        }
    }
}

/// The Plex `sort` expression (`titleSort:asc`, `addedAt:desc`, `a:desc,b`) → `(SortBy, SortOrder)`.
pub(crate) fn sort_by(plex_sort: &str) -> (String, &'static str) {
    let mut fields = Vec::new();
    let mut order = "Ascending";
    for (i, part) in plex_sort.split(',').filter(|p| !p.is_empty()).enumerate() {
        let (key, dir) = part.split_once(':').unwrap_or((part, "asc"));
        if i == 0 && dir == "desc" {
            order = "Descending";
        }
        let mapped: &[&str] = match key {
            "titleSort" | "title" => &["SortName"],
            "addedAt" => &["DateCreated"],
            "originallyAvailableAt" | "year" => &["PremiereDate", "ProductionYear"],
            "audienceRating" => &["CommunityRating"],
            "rating" => &["CriticRating"],
            "lastViewedAt" => &["DatePlayed"],
            "viewCount" => &["PlayCount"],
            "duration" => &["Runtime"],
            "random" => &["Random"],
            "showOrder" => &["SeriesSortName", "ParentIndexNumber", "IndexNumber"],
            "seasonOrder" => &["SeriesSortName", "IndexNumber"],
            _ => &[],
        };
        for m in mapped {
            if !fields.contains(m) {
                fields.push(*m);
            }
        }
    }
    if fields.is_empty() {
        fields.push("SortName");
    }
    if !fields.contains(&"SortName") && !fields.contains(&"Random") {
        fields.push("SortName");
    }
    (fields.join(","), order)
}

fn sort_option(key: &str, title: &str, default_direction: &str) -> SortOption {
    SortOption { key: key.into(), desc_key: String::new(), default_direction: default_direction.into(), title: title.into() }
}

/// The sort menu a section advertises for `jf_type` — the server-driven `Meta` PMS sends with
/// `includeMeta=1`, synthesized from what `/Items` can actually order by.
fn sort_menu(jf_type: &str) -> Meta {
    let mut sort = match jf_type {
        "Episode" => vec![SortOption {
            key: "showOrder".into(),
            desc_key: "showOrder:desc".into(),
            default_direction: "asc".into(),
            title: "Show".into(),
        }],
        "Season" => vec![sort_option("seasonOrder", "Show", "asc")],
        _ => Vec::new(),
    };
    sort.extend([
        sort_option("titleSort", "Title", "asc"),
        sort_option("addedAt", "Date Added", "desc"),
        sort_option("originallyAvailableAt", "Release Date", "desc"),
        sort_option("audienceRating", "Rating", "desc"),
        sort_option("lastViewedAt", "Last Played", "desc"),
        sort_option("duration", "Duration", "desc"),
    ]);
    Meta { types: vec![MetaType { active: 1, sort }] }
}

pub struct Jf<'a> {
    c: &'a Client,
    /// The DeviceId basis for a sign-in, before the origin has a seat to hold it.
    device_user: Option<String>,
}

impl<'a> Jf<'a> {
    pub(crate) fn new(c: &'a Client) -> Self {
        Self { c, device_user: None }
    }

    pub(crate) fn for_sign_in(c: &'a Client, device_user: &str) -> Self {
        Self { c, device_user: Some(device_user.to_string()) }
    }

    fn seat(&self) -> seat::Seat {
        seat::get(self.c.origin()).unwrap_or_default()
    }

    pub(crate) fn origin(&self) -> &crate::catalog::Origin {
        self.c.origin()
    }

    pub(crate) fn token(&self) -> String {
        self.c.current_token()
    }

    /// The four device facts plus this user's DeviceId — see [`url::device_id`].
    pub(crate) fn identity(&self) -> url::DeviceIdentity {
        let s = self.seat();
        url::DeviceIdentity {
            client: crate::catalog::identity::PRODUCT.to_string(),
            device: crate::catalog::identity::device_name().to_string(),
            device_id: url::device_id(self.c.client_id(), self.device_user.as_deref().unwrap_or(&s.device_user)),
            version: crate::catalog::identity::VERSION.to_string(),
        }
    }

    pub(crate) fn auth_header(&self) -> String {
        url::authorization(&self.identity(), &self.c.current_token())
    }

    fn send(&self, path: &str, method: Method, body: Option<&[u8]>) -> Option<crate::http::Reply> {
        self.send_as(&self.auth_header(), path, method, body)
    }

    /// A queued edit keeps the credential of the viewer who requested it, even if the TV switches profiles.
    pub(super) fn send_as(&self, auth: &str, path: &str, method: Method, body: Option<&[u8]>) -> Option<crate::http::Reply> {
        let mut headers = vec![ACCEPT_JELLYFIN_JSON, auth];
        if body.is_some() {
            headers.push("Content-Type: application/json");
        }
        self.c.jf_send(path, method, &headers, body)
    }

    /// The whole answer, for a caller that tells refusals and failures apart (`preferences`).
    pub(crate) fn reply(&self, path: &str, method: Method, body: Option<&[u8]>) -> Option<crate::http::Reply> {
        self.send(path, method, body)
    }

    pub(crate) fn status(&self, path: &str, method: Method, body: Option<&[u8]>) -> Option<i32> {
        self.send(path, method, body).map(|r| r.status)
    }

    fn ok(&self, path: &str, method: Method, body: Option<&[u8]>) -> bool {
        self.send(path, method, body).is_some_and(|r| r.ok())
    }

    /// Worker-only bounded preview request. Header authentication also works on private libraries.
    pub(crate) fn preview_bytes(&self, path: &str, max: usize) -> crate::catalog::ArtFetch {
        self.c.jf_preview_get(path, &[&self.auth_header()], max)
    }

    pub(crate) fn get<T: DeserializeOwned>(&self, path: &str) -> Option<T> {
        let r = self.send(path, Method::Get, None)?;
        if !r.ok() {
            return None;
        }
        parse(path, &r.body)
    }

    fn get_status<T: DeserializeOwned>(&self, path: &str) -> (Option<i32>, Option<T>) {
        match self.send(path, Method::Get, None) {
            None => (None, None),
            Some(r) if r.ok() => (Some(r.status), parse(path, &r.body)),
            Some(r) => (Some(r.status), None),
        }
    }

    pub(crate) fn post<T: DeserializeOwned>(&self, path: &str, body: &impl serde::Serialize) -> Option<T> {
        let bytes = serde_json::to_vec(body).ok()?;
        let r = self.send(path, Method::Post, Some(&bytes))?;
        if !r.ok() {
            return None;
        }
        parse(path, &r.body)
    }

    pub(crate) fn post_ok(&self, path: &str, body: Option<&impl serde::Serialize>) -> bool {
        match body {
            Some(b) => match serde_json::to_vec(b) {
                Ok(bytes) => self.ok(path, Method::Post, Some(&bytes)),
                Err(_) => false,
            },
            None => self.ok(path, Method::Post, None),
        }
    }

    /// The signed-in user's id, learned once per seat from `GET /Users/Me`.
    pub(crate) fn user_id(&self) -> Option<String> {
        let s = self.seat();
        if !s.user_id.is_empty() {
            return Some(s.user_id);
        }
        let me: UserDto = self.get("/Users/Me")?;
        if me.id.is_empty() {
            return None;
        }
        let id = me.id.clone();
        seat::update(self.c.origin(), |s| {
            s.user_id = me.id;
            if s.user_name.is_empty() {
                s.user_name = me.name;
            }
            if s.server_id.is_empty() {
                s.server_id = me.server_id;
            }
        });
        Some(id)
    }

    fn items(&self, q: Q) -> Option<QueryResult<BaseItemDto>> {
        let q = match self.user_id() {
            Some(uid) => q.s("userId", &uid),
            None => q,
        };
        self.get(&q.build())
    }

    fn items_container(&self, q: Q, section_id: i64) -> Option<MediaContainer> {
        let r = self.items(q)?;
        let rows = r.items.iter().map(|i| convert::item(i, section_id)).collect();
        Some(convert::container(rows, r.total_record_count, r.start_index))
    }

    /// The GUID behind a key. A key PERSISTED by an earlier run (the cold-open Home cache, a resume
    /// target, a dev `play` trigger) was never minted in this process, and the mapping is one-way;
    /// on such a miss one ids-only sweep of the user's items re-mints every key. Throttled per
    /// origin, so a key that is genuinely gone costs one sweep a minute and not one per lookup.
    pub(crate) fn guid(&self, rk: &str) -> Option<String> {
        if let Some(g) = ids::guid_of_key(rk) {
            return Some(g);
        }
        if rk.is_empty() || !rk.bytes().all(|b| b.is_ascii_digit()) || !self.sweep_due() {
            return None;
        }
        let q = Q::new("/Items")
            .b("Recursive", true)
            .s("IncludeItemTypes", "Movie,Series,Season,Episode,BoxSet,Video,MusicVideo")
            .b("EnableImages", false)
            .b("EnableUserData", false)
            .b("EnableTotalRecordCount", false)
            .s("Fields", "");
        let r = self.items(q)?;
        for i in &r.items {
            ids::intern(&i.id);
        }
        ids::guid_of_key(rk)
    }

    fn sweep_due(&self) -> bool {
        use std::collections::HashMap;
        use std::sync::{Mutex, OnceLock};
        use std::time::{Duration, Instant};
        static LAST: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
        let Ok(mut m) = LAST.get_or_init(Default::default).lock() else { return false };
        let key = self.origin().server_url().to_ascii_lowercase();
        let now = Instant::now();
        if m.get(&key).is_some_and(|t| now.duration_since(*t) < Duration::from_secs(60)) {
            return false;
        }
        m.insert(key, now);
        true
    }

    // ---- server ---------------------------------------------------------------------------

    pub(crate) fn public_info(&self) -> Option<PublicSystemInfo> {
        let info: PublicSystemInfo = self.get("/System/Info/Public")?;
        seat::update(self.c.origin(), |s| {
            s.server_id = info.id.clone();
            s.server_name = info.server_name.clone();
            s.server_version = info.version.clone();
        });
        Some(info)
    }

    pub fn friendly_name(&self) -> Option<String> {
        self.public_info().map(|i| i.server_name).filter(|s| !s.is_empty())
    }

    pub fn machine_identity(&self) -> Option<String> {
        self.public_info().map(|i| ids::normalize(&i.id)).filter(|s| !s.is_empty())
    }

    /// The "server root" read `serverinfo` makes: version only (Jellyfin has no subscription).
    pub fn server_root(&self) -> Option<MediaContainer> {
        let i = self.public_info()?;
        Some(MediaContainer { friendly_name: i.server_name, version: i.version,
            machine_identifier: ids::normalize(&i.id), ..Default::default() })
    }

    // ---- library --------------------------------------------------------------------------

    pub fn sections(&self) -> Option<MediaContainer> {
        let uid = self.user_id()?;
        let views: QueryResult<BaseItemDto> = self.get(&Q::new("/UserViews").s("userId", &uid).build())?;
        let directory: Vec<LibrarySection> = views.items.iter().filter_map(convert::section).collect();
        Some(MediaContainer { size: directory.len() as i64, directory, ..Default::default() })
    }

    /// Use the explicit `type=` filter or read this user's view for its primary listing type.
    /// An unanswered view lookup leaves the query retryable and the previous catalogue intact.
    fn section_type(&self, section_guid: &str, filters: &[(String, String)]) -> Option<&'static str> {
        let filter = filters.iter().find(|(k, _)| k == "type").and_then(|(_, v)| v.parse().ok())
            .and_then(convert::jf_type_of_number);
        filter.or_else(|| convert::view_item_types(&self.view(section_guid)?))
    }

    /// The library view `section_guid` names, or `None` when `/UserViews` could not be read or no
    /// longer lists it.
    fn view(&self, section_guid: &str) -> Option<BaseItemDto> {
        let uid = self.user_id()?;
        let views: QueryResult<BaseItemDto> = self.get(&Q::new("/UserViews").s("userId", &uid).build())?;
        views.items.into_iter().find(|v| ids::normalize(&v.id) == section_guid)
    }

    /// One page of a library grid: `/Items` under the library, typed, sorted, filtered.
    pub fn section_page(&self, q: &SectionQuery) -> Option<JfPage> {
        let section_guid = ids::guid_of(q.section_key)?;
        let jf_type = self.section_type(&section_guid, q.filters)?;
        let (sort, order) = sort_by(if q.sort.is_empty() {
            match jf_type { "Episode" => "showOrder", "Season" => "seasonOrder", _ => "titleSort" }
        } else {
            q.sort
        });
        let mut b = Q::new("/Items")
            .s("IncludeItemTypes", jf_type)
            .b("Recursive", true)
            .s("SortBy", &sort)
            .s("SortOrder", order)
            .s("Fields", if jf_type == "Episode" { PLAYABLE_FIELDS } else { LIST_FIELDS })
            .s("ImageTypeLimit", "1")
            .s("EnableImageTypes", "Primary,Backdrop,Logo,Thumb")
            .b("EnableTotalRecordCount", true)
            .i("StartIndex", q.start)
            .i("Limit", q.size);
        if jf_type != "BoxSet" {
            b = b.s("ParentId", &section_guid);
        }
        let b = with_listing_filters(b, q.filters);
        let r = self.items(b)?;
        Some(JfPage {
            items: r.items,
            total: r.total_record_count,
            start: r.start_index,
            meta: q.include_meta.then(|| sort_menu(jf_type)),
        })
    }

    pub fn section_directory(&self, section_key: i64, directory: &str, metadata_type: Option<i64>, filters: &[(String, String)]) -> Option<MediaContainer> {
        let section_guid = ids::guid_of(section_key)?;
        let jf_type = metadata_type.and_then(convert::jf_type_of_number)
            .or_else(|| self.section_type(&section_guid, &[]))?;
        let rows: Vec<LibrarySection> = match directory {
            "genre" => {
                let f: QueryFilters = self.get(&Q::new("/Items/Filters2")
                    .s("userId", &self.user_id()?)
                    .s("ParentId", &section_guid)
                    .s("IncludeItemTypes", jf_type)
                    .build())?;
                f.genres.iter().map(|g| LibrarySection {
                    key: ids::intern(&g.id).to_string(),
                    kind: "genre".into(),
                    title: g.name.clone(),
                    size: 0,
                    ..Default::default()
                }).collect()
            }
            "firstCharacter" => {
                // One sorted read of every name, grouped by its first character — the server's own
                // SortName order, which is what the grid scrolls through.
                // Under the listing's own filters: these counts are the offsets a letter jumps to.
                let r = self.items(with_listing_filters(Q::new("/Items")
                    .s("ParentId", &section_guid)
                    .s("IncludeItemTypes", jf_type)
                    .b("Recursive", true)
                    .s("SortBy", "SortName")
                    .s("Fields", "SortName")
                    .b("EnableImages", false)
                    .b("EnableUserData", false), filters))?;
                let mut out: Vec<LibrarySection> = Vec::new();
                for it in &r.items {
                    let name = it.sort_name.as_deref().unwrap_or(&it.name);
                    let c = name.chars().next().map(|c| c.to_ascii_uppercase()).unwrap_or('#');
                    let key = if c.is_ascii_alphabetic() { c.to_string() } else { "#".to_string() };
                    match out.last_mut() {
                        Some(last) if last.key == key => last.size += 1,
                        _ => out.push(LibrarySection {
                            key: key.clone(), kind: String::new(), title: key, size: 1, ..Default::default()
                        }),
                    }
                }
                out
            }
            _ => Vec::new(),
        };
        Some(MediaContainer { size: rows.len() as i64, directory: rows, ..Default::default() })
    }

    /// The full item, with its markers (MediaSegments) and — for a show — the next episode.
    pub fn metadata(&self, rk: &str) -> Option<Metadata> {
        let guid = self.guid(rk)?;
        let uid = self.user_id()?;
        let mut it: BaseItemDto = self.get(&Q::new(format!("/Items/{guid}")).s("userId", &uid).build())?;
        // A virtual DVR recording's item DTO can advertise a placeholder media source with
        // no tracks. The same read-only playback-info endpoint used by stock detail obtains
        // the playable source from the server's media-source manager.
        if it.kind == "Recording" {
            let path = Q::new(format!("/Items/{guid}/PlaybackInfo")).s("userId", &uid).build();
            if let Some(info) = self.get::<PlaybackInfoResponse>(&path) {
                if info.error_code.is_none() && !info.media_sources.is_empty() {
                    it.media_sources = info.media_sources;
                }
            }
        }
        let mut m = convert::item(&it, 0);
        if matches!(it.kind.as_str(), "Movie" | "Episode" | "Video") {
            if let Some(segs) = self.get::<QueryResult<MediaSegmentDto>>(&format!("/MediaSegments/{guid}")) {
                m.marker = convert::markers(&segs.items, m.duration);
            }
        }
        if it.kind == "Series" {
            if let Some(next) = self.items(Q::new("/Shows/NextUp").s("SeriesId", &guid).i("Limit", 1)
                .s("Fields", PLAYABLE_FIELDS).b("EnableResumable", true))
                .and_then(|r| r.items.into_iter().next())
            {
                m.on_deck = Some(crate::catalog::OnDeckHub { metadata: Some(Box::new(convert::item(&next, 0))) });
            }
        }
        Some(m)
    }

    /// The stock detail page queries this read-only endpoint for the viewer's per-version
    /// stream defaults. A missing reply leaves the ordinary automatic playback policy intact.
    pub(crate) fn detail_stream_defaults(&self, rk: &str, item: &mut Metadata) {
        let Some(guid) = self.guid(rk) else { return };
        let Some(uid) = self.user_id() else { return };
        let Some(info) = self.get::<PlaybackInfoResponse>(&Q::new(format!("/Items/{guid}/PlaybackInfo")).s("userId", &uid).build()) else { return };
        for part in item.media.iter_mut().flat_map(|media| &mut media.part) {
            let Some(source_id) = convert::media_source_id(&part.key) else { continue };
            let Some(source) = info.media_sources.iter().find(|source| ids::normalize(&source.id) == ids::normalize(&source_id)) else { continue };
            for stream in &mut part.stream {
                stream.selected = i64::from(match stream.stream_type {
                    2 => source.default_audio_stream_index == Some(stream.index),
                    3 => source.default_subtitle_stream_index == Some(stream.index),
                    _ => false,
                });
            }
        }
    }

    pub fn extras(&self, rk: &str) -> Option<MediaContainer> {
        let guid = self.guid(rk)?;
        let uid = self.user_id()?;
        let rows: Vec<BaseItemDto> = self.get(&Q::new(format!("/Items/{guid}/SpecialFeatures")).s("userId", &uid).build())?;
        let mut items: Vec<Metadata> = rows.iter().map(|i| convert::item(i, 0)).collect();
        // A local trailer is listed separately from special features on Jellyfin.
        if let Some(trailers) = self.get::<Vec<BaseItemDto>>(&Q::new(format!("/Items/{guid}/LocalTrailers")).s("userId", &uid).build()) {
            for t in &trailers {
                let mut m = convert::item(t, 0);
                m.kind = "clip".into();
                m.subtype = "trailer".into();
                m.extra_type = 1;
                items.insert(0, m);
            }
        }
        let n = items.len() as i64;
        Some(convert::container(items, n, 0))
    }

    pub fn metadata_many(&self, rks: &[&str]) -> Option<MediaContainer> {
        let guids: Vec<String> = rks.iter().filter_map(|rk| self.guid(rk)).collect();
        if guids.is_empty() {
            return Some(MediaContainer::default());
        }
        let r = self.items(Q::new("/Items").s("Ids", &guids.join(",")).s("Fields", "People"))?;
        // request order, as PMS answers
        let mut rows: Vec<Metadata> = Vec::with_capacity(r.items.len());
        for g in &guids {
            if let Some(it) = r.items.iter().find(|i| ids::normalize(&i.id) == *g) {
                rows.push(convert::item(it, 0));
            }
        }
        let n = rows.len() as i64;
        Some(convert::container(rows, n, 0))
    }

    pub fn children(&self, rk: &str) -> Option<MediaContainer> {
        let guid = self.guid(rk)?;
        let uid = self.user_id()?;
        let it: BaseItemDto = self.get(&Q::new(format!("/Items/{guid}")).s("userId", &uid).s("Fields", "ChildCount").build())?;
        let q = match it.kind.as_str() {
            "Series" => Q::new(format!("/Shows/{guid}/Seasons")).s("Fields", LIST_FIELDS),
            "Season" => Q::new(format!("/Shows/{}/Episodes", ids::normalize(it.series_id.as_deref().unwrap_or(""))))
                .s("SeasonId", &guid).s("Fields", PLAYABLE_FIELDS),
            _ => Q::new("/Items").s("ParentId", &guid).s("Fields", LIST_FIELDS).s("SortBy", "SortName"),
        };
        self.items_container(q.s("ImageTypeLimit", "1").s("EnableImageTypes", "Primary,Backdrop,Logo,Thumb"), 0)
    }

    pub fn all_leaves(&self, rk: &str) -> Option<MediaContainer> {
        let guid = self.guid(rk)?;
        self.items_container(Q::new(format!("/Shows/{guid}/Episodes")).s("Fields", PLAYABLE_FIELDS), 0)
    }

    /// "More Like This": `/Items/{id}/Similar`.
    pub fn similar_items(&self, rk: &str) -> Option<Vec<BaseItemDto>> {
        let guid = self.guid(rk)?;
        Some(self.items(Q::new(format!("/Items/{guid}/Similar")).i("Limit", 20).s("Fields", LIST_FIELDS))?.items)
    }

    /// A person's filmography: every movie and series they are credited in, newest first.
    pub fn person_items(&self, person_id: &str) -> Option<Vec<BaseItemDto>> {
        let guid = if person_id.bytes().all(|b| b.is_ascii_digit()) {
            self.guid(person_id)?
        } else {
            ids::normalize(person_id)
        };
        Some(self.items(Q::new("/Items").s("PersonIds", &guid).b("Recursive", true)
            .s("IncludeItemTypes", "Movie,Series").s("SortBy", "PremiereDate,SortName")
            .s("SortOrder", "Descending").s("Fields", LIST_FIELDS))?.items)
    }

    /// `find_by_guid`: does this server hold the item a portable guid names (`imdb://tt…`)?
    pub fn find_by_guid(&self, guid: &str) -> Option<MediaContainer> {
        let (scheme, id) = guid.split_once("://")?;
        if scheme == "jellyfin" {
            let q = Q::new("/Items").s("Ids", id).s("Fields", PLAYABLE_FIELDS);
            return self.items_container(q, 0);
        }
        let flag = match scheme { "imdb" => "HasImdbId", "tmdb" => "HasTmdbId", "tvdb" => "HasTvdbId", _ => return None };
        // `AnyProviderIdEquals` is the provider-id filter; servers that ignore it answer the
        // provider-id-bearing set, so the result is filtered here too.
        let r = self.items(Q::new("/Items").b("Recursive", true).b(flag, true)
            .s("AnyProviderIdEquals", &format!("{}.{id}", provider_key(scheme)))
            .s("IncludeItemTypes", "Movie,Series,Episode").s("Fields", PLAYABLE_FIELDS).i("Limit", 10))?;
        let key = provider_key(scheme);
        let rows: Vec<Metadata> = r.items.iter()
            .filter(|i| i.provider_ids.get(key).is_some_and(|v| v == id))
            .map(|i| convert::item(i, 0)).collect();
        let n = rows.len() as i64;
        Some(convert::container(rows, n, 0))
    }

    // ---- user data ------------------------------------------------------------------------

    pub fn scrobble(&self, rk: &str) -> bool {
        let (Some(guid), Some(uid)) = (self.guid(rk), self.user_id()) else { return false };
        self.ok(&Q::new(format!("/UserPlayedItems/{guid}")).s("userId", &uid).build(), Method::Post, None)
    }

    pub fn unscrobble(&self, rk: &str) -> bool {
        let (Some(guid), Some(uid)) = (self.guid(rk), self.user_id()) else { return false };
        self.ok(&Q::new(format!("/UserPlayedItems/{guid}")).s("userId", &uid).build(), Method::Delete, None)
    }

    /// **Remove from Continue Watching.** Jellyfin has no hide flag. Clearing the resume point
    /// would modify the viewer's progress and could move an episode to Next Up. Hide the card
    /// on this television only
    /// ([`super::store::DeckHide`]): the series for an episode, the item otherwise. Nothing is
    /// written to the server, so every resume point and the viewing history stay as they were, and
    /// the card comes back once the item or series is played again
    /// (`without_hidden` applies this rule to both Home rows). A removal is not seen by other devices.
    pub fn remove_from_continue_watching(&self, rk: &str) -> bool {
        let (Some(guid), Some(uid)) = (self.guid(rk), self.user_id()) else { return false };
        let Some(item) = self.items(Q::new("/Items").s("Ids", &guid).s("Fields", "")).and_then(|r| r.items.into_iter().next()) else {
            return false;
        };
        let series_last = item.series_id.as_deref().and_then(|s| self.series_last_played(&ids::normalize(s)));
        let server = self.origin().server_url();
        if !super::store::hide_on_deck(&server, &uid, deck_hide(&item, series_last)) {
            return false;
        }
        persist_roster();
        true
    }

    /// The newest `LastPlayedDate` among the episodes of `series` (never-played ones sort last).
    fn series_last_played(&self, series: &str) -> Option<String> {
        let r = self.items(Q::new("/Items").s("ParentId", series).b("Recursive", true).s("IncludeItemTypes", "Episode")
            .s("SortBy", "DatePlayed").s("SortOrder", "Descending").i("Limit", 1).s("Fields", "").b("EnableImages", false))?;
        r.items.into_iter().next()?.user_data?.last_played_date
    }

    /// Drop the cards this user removed on this television, unless the item or its series was
    /// played since; a removal that activity outdated is forgotten.
    fn without_hidden(&self, rows: Vec<BaseItemDto>) -> Vec<BaseItemDto> {
        let Some(uid) = self.user_id() else { return rows };
        let server = self.origin().server_url();
        let hidden = super::store::deck_hidden(&server, &uid);
        if hidden.is_empty() {
            return rows;
        }
        let mut forgot = false;
        let rows = rows.into_iter().filter(|it| {
            let series = it.series_id.as_deref().map(ids::normalize);
            let key = series.clone().unwrap_or_else(|| ids::normalize(&it.id));
            let Some(h) = hidden.iter().find(|h| h.key == key) else { return true };
            let last = match &series {
                Some(s) => self.series_last_played(s),
                None => it.user_data.as_ref().and_then(|u| u.last_played_date.clone()),
            };
            if last.is_some_and(|l| played_after(&l, &h.seen)) {
                forgot |= super::store::unhide_on_deck(&server, &uid, &key);
                return true;
            }
            false
        }).collect();
        if forgot {
            persist_roster();
        }
        rows
    }

    // ---- shelves ---------------------------------------------------------------------------

    /// Home shelves from the signed-in user's views and activity.
    pub fn home_shelves(&self, count: i64) -> Option<JfHome> {
        let uid = self.user_id()?;
        let want_recordings = super::store::home_active_recordings(&self.origin().server_url(), &self.token());
        let (views, latest, channels, next, audio, recordings) = std::thread::scope(|s| {
            let recordings = want_recordings.then(|| nj_base::task::beside(s, "home-active-recordings", || {
                self.get::<QueryResult<BaseItemDto>>(&Q::new("/LiveTv/Recordings").s("UserId", &uid)
                    .i("Limit", count).s("Fields", "PrimaryImageAspectRatio")
                    .b("EnableTotalRecordCount", false).b("IsInProgress", true).build())
            }));
            let audio = nj_base::task::beside(s, "home-resume-audio", || self.continue_listening_items(count));
            let next = nj_base::task::beside(s, "home-next-up", || self.next_up_items(count));
            let user = nj_base::task::beside(s, "home-account", || self.get::<super::models::UserDto>("/Users/Me"));
            let views: QueryResult<BaseItemDto> = self.get(&Q::new("/UserViews").s("userId", &uid).build())?;
            let user = user.finish()?;
            if ids::normalize(&user.id) != ids::normalize(&uid) { return None; }
            let excluded = user.configuration.latest_items_excludes.into_iter().map(|id| ids::normalize(&id))
                .collect::<std::collections::HashSet<_>>();
            // One `/Items/Latest` per library, asked together; the shelves keep the libraries' order.
            // The Live TV channels, asked beside the libraries: with what is on now, in the
            // server's channel order. A server without Live TV answers with none (or an error),
            // and Home simply has no On Now shelf.
            let channels = nj_base::task::beside(s, "home-livetv", || -> Option<QueryResult<BaseItemDto>> {
                self.get(&Q::new("/LiveTv/Channels").s("userId", &uid).b("AddCurrentProgram", true)
                    .i("Limit", count).b("EnableUserData", false).s("ImageTypeLimit", "1")
                    .s("EnableImageTypes", "Primary").build())
            });
            let asks: Vec<_> = views.items.iter().filter_map(|v| {
                let sec = if v.collection_type.as_deref()==Some("music") {
                    crate::catalog::LibrarySection {key:ids::intern(&v.id).to_string(),kind:"music".into(),
                        title:v.name.clone(),size:v.child_count.or(v.recursive_item_count).unwrap_or(0),assorted:false}
                } else {convert::section(v)?};
                let parent = ids::normalize(&v.id);
                if excluded.contains(&parent) { return None; }
                let uid = uid.as_str();
                Some((sec, nj_base::task::beside(s, "home-latest", move || -> Option<Vec<BaseItemDto>> {
                    self.get(&Q::new("/Items/Latest").s("userId", uid)
                        .s("ParentId", &parent).i("Limit", count).b("GroupItems", true)
                        .s("Fields", LIST_FIELDS).s("ImageTypeLimit", "1")
                        .s("EnableImageTypes", "Primary,Backdrop,Logo,Thumb").build())
                })))
            }).collect();
            let latest = asks.into_iter().map(|(sec, ask)| (sec, ask.finish())).collect::<Vec<_>>();
            Some((views.items, latest, channels.finish(), next.finish(), audio.finish(), recordings.map(|ask| ask.finish())))
        })?;
        // The TV home puts live channels and Next Up before the recently added library rows.
        let live_answered = channels.is_some();
        let mut out = Vec::new();
        let libraries: Vec<_> = views.into_iter().filter(|view| {
            matches!(view.collection_type.as_deref(), Some("music" | "playlists" | "livetv"))
                || convert::view_item_types(view).is_some()
        }).collect();
        if !libraries.is_empty() {
            out.push(JfHomeShelf::Items(JfShelf {
                identifier: MY_MEDIA_SHELF.into(),
                title: "My Media".into(),
                key: "/UserViews".into(),
                items: libraries,
                ..Default::default()
            }));
        }
        match recordings {
            Some(Some(result)) if !result.items.is_empty() => out.push(JfHomeShelf::Items(JfShelf {
                identifier: ACTIVE_RECORDINGS_SHELF.into(),
                title: "Active Recordings".into(),
                key: ACTIVE_RECORDINGS_PATH.into(),
                items: result.items,
                ..Default::default()
            })),
            Some(None) => out.push(JfHomeShelf::Unanswered { identifier: ACTIVE_RECORDINGS_SHELF,
                key: ACTIVE_RECORDINGS_PATH.into() }),
            _ => {},
        }
        match audio {
            Some(items) if !items.is_empty() => out.push(JfHomeShelf::Items(JfShelf {
                identifier: HOME_AUDIO_RESUME.into(),
                title: "Continue Listening".into(),
                key: "/UserItems/Resume?MediaTypes=Audio".into(),
                items,
                ..Default::default()
            })),
            Some(_) => {},
            None => out.push(JfHomeShelf::Unanswered { identifier: HOME_AUDIO_RESUME,
                key: "/UserItems/Resume?MediaTypes=Audio".into() }),
        }
        out.extend(live_shelf(channels.map(|r| r.items).unwrap_or_default()).map(JfHomeShelf::Items));
        match next {
            Some(items) if !items.is_empty() => out.push(JfHomeShelf::Items(JfShelf {
                identifier: NEXT_UP_SHELF.into(),
                title: "Next Up".into(),
                key: NEXT_UP_PATH.into(),
                items,
                ..Default::default()
            })),
            Some(_) => {},
            None => out.push(JfHomeShelf::Unanswered { identifier: NEXT_UP_SHELF, key: NEXT_UP_PATH.into() }),
        }
        for (sec, latest) in latest {
            let section: i64 = sec.key.parse().unwrap_or(0);
            let (identifier, type_num) = match sec.kind.as_str() {
                "show" => ("home.television.recent", 2),
                "music" => (HOME_MUSIC_RECENT, 8),
                _ => ("home.movies.recent", 1),
            };
            let key = format!("/hubs/home/recentlyAdded?type={type_num}&sectionID={section}");
            match latest {
                Some(items) if !items.is_empty() => out.push(JfHomeShelf::Items(JfShelf {
                    identifier: identifier.into(),
                    title: format!("Recently Added in {}", sec.title),
                    key,
                    section,
                    library: sec.title,
                    items,
                })),
                Some(_) => {},
                None => out.push(JfHomeShelf::Unanswered { identifier, key }),
            }
        }
        Some(JfHome { shelves: out, live_answered })
    }

    /// What the viewer's whole library looks like right now: its size and its newest item, the two
    /// facts a change moves (`stores::library_poll`). No images, no user data: this runs on a timer.
    pub fn library_signature(&self) -> Option<(i64, String)> {
        let r = self.items(Q::new("/Items").b("Recursive", true).s("IncludeItemTypes", "Movie,Series,Episode")
            .s("SortBy", "DateCreated").s("SortOrder", "Descending").i("Limit", 1)
            .b("EnableTotalRecordCount", true).b("EnableImages", false).b("EnableUserData", false))?;
        Some((r.total_record_count, r.items.first().map(|i| ids::normalize(&i.id)).unwrap_or_default()))
    }

    /// One library's shelves: Continue Watching (`/UserItems/Resume`), Next Up for TV
    /// (`/Shows/NextUp`) and Recently Added (`/Items/Latest`), empty ones dropped.
    pub fn library_shelves(&self, section_key: i64, count: i64) -> Option<Vec<JfShelf>> {
        let guid = ids::guid_of(section_key)?;
        let uid = self.user_id()?;
        let tv = self.view(&guid).is_some_and(|v| v.collection_type.as_deref() == Some("tvshows"));
        let family = if tv { "tv" } else { "movie" };
        let shelf = |identifier: String, title: &str, key: String, items: Vec<BaseItemDto>| JfShelf {
            identifier, title: title.into(), key, section: section_key, library: String::new(), items,
        };
        let mut out = Vec::new();
        if let Some(r) = self.items(Q::new("/UserItems/Resume").s("ParentId", &guid).i("Limit", count)
            .s("Fields", PLAYABLE_FIELDS).s("MediaTypes", "Video"))
        {
            out.push(shelf(format!("{family}.inprogress.{section_key}"), "Continue Watching",
                format!("/hubs/sections/{section_key}/continueWatching/items"), r.items));
        }
        if tv {
            if let Some(r) = self.items(Q::new("/Shows/NextUp").s("ParentId", &guid).i("Limit", count).s("Fields", PLAYABLE_FIELDS)) {
                out.push(shelf(format!("tv.ondeck.{section_key}"), "Next Up", String::new(), r.items));
            }
        }
        let latest: Option<Vec<BaseItemDto>> = self.get(&Q::new("/Items/Latest").s("userId", &uid)
            .s("ParentId", &guid).i("Limit", count).b("GroupItems", true).s("Fields", LIST_FIELDS).build());
        out.push(shelf(format!("{family}.recentlyadded.{section_key}"), "Recently Added", String::new(),
            latest.unwrap_or_default()));
        out.retain(|s| !s.items.is_empty());
        Some(out)
    }

    /// Jellyfin's resume row contains only in-progress videos.
    pub fn continue_watching_items(&self, count: i64) -> Option<Vec<BaseItemDto>> {
        let resume = self.items(Q::new("/UserItems/Resume").i("Limit", count).s("Fields", PLAYABLE_FIELDS)
            .s("MediaTypes", "Video").s("ImageTypeLimit", "1").s("EnableImageTypes", "Primary,Backdrop,Logo,Thumb"))?;
        Some(self.without_hidden(resume.items))
    }

    pub fn continue_listening_items(&self, count: i64) -> Option<Vec<BaseItemDto>> {
        let resume = self.items(Q::new("/UserItems/Resume").i("Limit", count).s("Fields", PLAYABLE_FIELDS)
            .s("MediaTypes", "Audio").s("ImageTypeLimit", "1").s("EnableImageTypes", "Primary"))?;
        Some(self.without_hidden(resume.items).into_iter().filter(|item| matches!(item.kind.as_str(), "Audio" | "AudioBook")
            && item.user_data.as_ref().is_some_and(|data| data.playback_position_ticks > 0)).collect())
    }

    fn next_up_items(&self, count: i64) -> Option<Vec<BaseItemDto>> {
        let preferences = super::store::next_up(&self.origin().server_url(), &self.token());
        let cutoff = super::ticks::next_up_cutoff(preferences.days);
        let next = self.items(Q::new(NEXT_UP_PATH).i("Limit", count).s("Fields", PLAYABLE_FIELDS)
            .s("ImageTypeLimit", "1").s("EnableImageTypes", "Primary,Backdrop,Banner,Thumb")
            .s("NextUpDateCutoff", &cutoff).b("EnableTotalRecordCount", false)
            .b("EnableResumable", false).b("EnableRewatching", preferences.rewatch))?;
        Some(self.without_hidden(next.items))
    }

    pub fn promoted(&self) -> Option<MediaContainer> {
        Some(MediaContainer::default())
    }

    // ---- search ---------------------------------------------------------------------------

    /// Titles matching `query`, grouped Movies / Shows / Episodes / Collections, and the people
    /// whose name matches it.
    pub fn search_results(&self, query: &str, limit: i64) -> Option<JfSearch> {
        let limit = if limit > 0 { limit } else { 10 };
        let combined_limit = limit.saturating_mul(SEARCH_GROUPS.len() as i64);
        let r = self.items(Q::new("/Items").s("searchTerm", query).b("Recursive", true)
            .s("IncludeItemTypes", "Movie,Series,Episode,BoxSet").i("Limit", combined_limit)
            .s("Fields", LIST_FIELDS))?;
        let count = r.items.len() as i64;
        let partial = r.total_record_count > count || (r.total_record_count <= 0 && count >= combined_limit);
        let mut groups: Vec<(&'static str, Vec<BaseItemDto>)> =
            SEARCH_GROUPS.iter().map(|(t, _, _)| (*t, Vec::new())).collect();
        for it in r.items {
            if let Some((_, rows)) = groups.iter_mut().find(|(t, rows)| *t == it.kind && (rows.len() as i64) < limit) {
                rows.push(it);
            }
        }
        if partial {
            // A full combined page can be dominated by one media type. Refill only groups
            // below their limit and keep the combined rows if a targeted request fails.
            std::thread::scope(|scope| {
                let pending: Vec<_> = groups.iter_mut().filter(|(_, rows)| (rows.len() as i64) < limit)
                    .map(|(kind, rows)| {
                        let kind = *kind;
                        let fetch = nj_base::task::beside(scope, "search-item-type", move || {
                            self.items(Q::new("/Items").s("searchTerm", query).b("Recursive", true)
                                .s("IncludeItemTypes", kind).i("Limit", limit).s("Fields", LIST_FIELDS))
                        });
                        (kind, rows, fetch)
                    }).collect();
                for (kind, rows, fetch) in pending {
                    if let Some(page) = fetch.finish() {
                        *rows = page.items.into_iter().filter(|item| item.kind == kind)
                            .take(usize::try_from(limit).unwrap_or(usize::MAX)).collect();
                    }
                }
            });
        }
        let people: Option<QueryResult<BaseItemDto>> = self.get(&Q::new("/Persons").s("searchTerm", query)
            .i("Limit", limit).s("userId", &self.user_id().unwrap_or_default()).build());
        Some(JfSearch { groups, people: people.map(|p| p.items).unwrap_or_default() })
    }

    /// [`Self::search_results`] in the hub shape the person page's identity resolution reads.
    pub fn search(&self, query: &str, limit: i64, _section_id: i64) -> Option<MediaContainer> {
        let found = self.search_results(query, limit)?;
        let mut hubs: Vec<Hub> = found.groups.iter().zip(SEARCH_GROUPS).map(|((_, rows), (_, kind, title))| {
            convert::hub(kind, title, kind, "", rows.iter().map(|i| convert::item(i, 0)).collect())
        }).collect();
        let tags: Vec<Tag> = found.people.iter().map(person_hit).collect();
        hubs.push(Hub {
            kind: "actor".into(),
            hub_identifier: "actor".into(),
            title: "Cast & Crew".into(),
            size: tags.len() as i64,
            total_size: tags.len() as i64,
            directory: tags,
            ..Default::default()
        });
        Some(MediaContainer { size: hubs.len() as i64, hub: hubs, ..Default::default() })
    }

    // ---- collections ----------------------------------------------------------------------

    /// BoxSets are server-wide on Jellyfin, not per library; the section argument is kept so the
    /// rows can be stamped with the library that asked.
    pub(crate) fn section_collections(&self, section: i64, start: i64, size: i64) -> CollectionOutcome {
        let q = Q::new("/Items").s("IncludeItemTypes", "BoxSet").b("Recursive", true).s("SortBy", "SortName")
            .s("Fields", LIST_FIELDS).b("EnableTotalRecordCount", true).i("StartIndex", start).i("Limit", size);
        self.collection_page(q, section)
    }

    pub(crate) fn collection(&self, rk: &str) -> CollectionOutcome {
        let Some(guid) = self.guid(rk) else { return CollectionOutcome::Missing };
        let Some(uid) = self.user_id() else { return CollectionOutcome::Transport };
        let (st, it) = self.get_status::<BaseItemDto>(&Q::new(format!("/Items/{guid}")).s("userId", &uid).build());
        collection_outcome(st, it.map(|i| convert::container(vec![convert::item(&i, 0)], 1, 0)))
    }

    /// One page of a BoxSet's members.
    pub(crate) fn collection_members(&self, rk: &str, start: i64, size: i64) -> CollectionOutcome<QueryResult<BaseItemDto>> {
        let Some(guid) = self.guid(rk) else { return CollectionOutcome::Missing };
        let mut q = Q::new("/Items").s("ParentId", &guid).s("Fields", LIST_FIELDS)
            .s("SortBy", "PremiereDate,SortName").b("EnableTotalRecordCount", true).i("StartIndex", start);
        if size > 0 {
            q = q.i("Limit", size);
        }
        self.collection_query(q)
    }

    fn collection_query(&self, q: Q) -> CollectionOutcome<QueryResult<BaseItemDto>> {
        let q = match self.user_id() {
            Some(uid) => q.s("userId", &uid),
            None => return CollectionOutcome::Transport,
        };
        let (st, r) = self.get_status::<QueryResult<BaseItemDto>>(&q.build());
        collection_outcome(st, r)
    }

    fn collection_page(&self, q: Q, section: i64) -> CollectionOutcome {
        match self.collection_query(q) {
            CollectionOutcome::Ok(r) => {
                let rows = r.items.iter().map(|i| convert::item(i, section)).collect();
                CollectionOutcome::Ok(convert::container(rows, r.total_record_count, r.start_index))
            }
            CollectionOutcome::Denied => CollectionOutcome::Denied,
            CollectionOutcome::Missing => CollectionOutcome::Missing,
            CollectionOutcome::Transport => CollectionOutcome::Transport,
        }
    }

    // ---- subtitles ------------------------------------------------------------------------

    /// An external subtitle stream (the key [`convert::stream`] built) as UTF-8 text; ASS/SSA keep
    /// their own format, everything else is asked for as SubRip.
    pub fn sidecar_subtitle(&self, key: &str, codec: &str) -> Option<Vec<u8>> {
        if !key.starts_with("/Videos/") || !key.contains("/Subtitles/") {
            return None;
        }
        let path = if codec.eq_ignore_ascii_case("ass") || codec.eq_ignore_ascii_case("ssa") {
            key.to_string()
        } else {
            match key.rsplit_once("/Stream.") {
                Some((head, _)) => format!("{head}/Stream.srt"),
                None => key.to_string(),
            }
        };
        let r = self.send(&path, Method::Get, None)?;
        (r.ok() && !r.body.is_empty() && r.body.len() <= crate::catalog::SIDECAR_MAX_BYTES).then_some(r.body)
    }
}

/// A person search hit as the search shelf's tag row.
fn person_hit(p: &BaseItemDto) -> Tag {
    Tag {
        tag: p.name.clone(),
        id: ids::intern(&p.id),
        tag_key: ids::normalize(&p.id),
        thumb: super::images::person_thumb(p),
        ..Default::default()
    }
}

fn collection_outcome<T>(status: Option<i32>, page: Option<T>) -> CollectionOutcome<T> {
    match (status, page) {
        (Some(401 | 403), _) => CollectionOutcome::Denied,
        (Some(404), _) => CollectionOutcome::Missing,
        (Some(200..=299), Some(p)) => CollectionOutcome::Ok(p),
        _ => CollectionOutcome::Transport,
    }
}

/// A listing's filter terms (`SecState::query_filters`), as Jellyfin says them. The grid's page and
/// its letter counts both pass through here, so they cannot count different things.
fn with_listing_filters(mut b: Q, filters: &[(String, String)]) -> Q {
    for (k, v) in filters {
        b = match k.as_str() {
            "unwatched" | "unwatchedLeaves" if v == "1" => b.s("Filters", "IsUnplayed"),
            "genre" => match v.parse::<i64>().ok().and_then(ids::guid_of) {
                Some(g) => b.s("GenreIds", &g),
                None => b.s("Genres", v),
            },
            "firstCharacter" => b.s("NameStartsWith", v),
            _ => b,
        };
    }
    b
}

fn provider_key(scheme: &str) -> &'static str {
    match scheme {
        "imdb" => "Imdb",
        "tmdb" => "Tmdb",
        _ => "Tvdb",
    }
}

pub(super) fn parse<T: DeserializeOwned>(path: &str, body: &[u8]) -> Option<T> {
    match serde_json::from_slice::<T>(body) {
        Ok(v) => Some(v),
        Err(e) => {
            nj_base::eventlog::log(&format!(
                "jf: GET {} answered {} bytes that will not parse — {e}",
                path.split('?').next().unwrap_or(path),
                body.len()
            ));
            None
        }
    }
}

/// What a Remove from Continue Watching keeps for `item`: its series for an episode, the item
/// otherwise, with the newest `LastPlayedDate` the server had. For an episode that is the series'
/// (`series_last`) or, when that could not be read, the episode's own, so a failed lookup never
/// keeps an empty date that the next refresh would take as "played since".
fn deck_hide(item: &BaseItemDto, series_last: Option<String>) -> super::store::DeckHide {
    let own = item.user_data.as_ref().and_then(|u| u.last_played_date.clone());
    match item.series_id.as_deref() {
        Some(series) => super::store::DeckHide {
            key: ids::normalize(series),
            seen: series_last.into_iter().chain(own).max_by(|a, b| a.get(..19).cmp(&b.get(..19))).unwrap_or_default(),
        },
        None => super::store::DeckHide { key: ids::normalize(&item.id), seen: own.unwrap_or_default() },
    }
}

/// Save the Jellyfin roster on the storage worker, reading it when the write runs so that writes
/// queued close together cannot land an older snapshot last.
fn persist_roster() {
    let _ = nj_base::storage_worker::submit_retained(|| super::store::persist(&super::store::roster()));
}

/// Whether `last` is newer than `seen`; both are the server's ISO-8601 UTC dates, compared to the
/// second because Jellyfin writes a varying number of fraction digits.
fn played_after(last: &str, seen: &str) -> bool {
    let sec = |d: &str| d.get(..19).unwrap_or(d).to_owned();
    sec(last) > sec(seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server with Live TV channels gets an On Now shelf of them; one with none (Live TV off,
    /// no tuner, or a user it is not enabled for) gets no shelf at all.
    #[test]
    fn channels_make_an_on_now_shelf_and_none_make_nothing() {
        assert!(live_shelf(Vec::new()).is_none());
        let ch: BaseItemDto = serde_json::from_str(
            r#"{"Id":"0123456789abcdef0123456789abcdef","Name":"NJ Test One","Type":"TvChannel"}"#,
        ).expect("fixture parses");
        let shelf = live_shelf(vec![ch]).expect("a shelf");
        assert_eq!(shelf.identifier, LIVE_SHELF);
        assert_eq!(shelf.title, "On Now");
        assert_eq!((shelf.items.len(), shelf.section), (1, 0));
    }

    fn deck_item(id: &str, series: Option<&str>, last: Option<&str>) -> BaseItemDto {
        BaseItemDto {
            id: id.into(),
            series_id: series.map(Into::into),
            user_data: Some(super::super::models::UserItemData { last_played_date: last.map(Into::into), ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn removing_an_episode_hides_its_series_at_the_newest_date_the_server_had() {
        let ep = deck_item("e1", Some("S1"), Some("2026-11-20T10:00:00.1Z"));
        let h = deck_hide(&ep, Some("2026-11-22T08:00:00.5Z".into()));
        assert_eq!(h.key, ids::normalize("S1"), "an episode is hidden by its series, so Next Up cannot bring it back");
        assert_eq!(h.seen, "2026-11-22T08:00:00.5Z");
    }

    #[test]
    fn a_failed_series_lookup_keeps_the_episodes_own_date_rather_than_none() {
        // An empty `seen` reads as "played since" on the next refresh and brings the card straight
        // back, so the episode's own date is the floor.
        let ep = deck_item("e1", Some("S1"), Some("2026-11-20T10:00:00.1Z"));
        assert_eq!(deck_hide(&ep, None).seen, "2026-11-20T10:00:00.1Z");
        assert!(!played_after("2026-11-20T10:00:00.9Z", &deck_hide(&ep, None).seen));
    }

    #[test]
    fn removing_a_movie_hides_the_movie_at_its_own_date() {
        let h = deck_hide(&deck_item("M1", None, Some("2026-11-23T10:00:00Z")), None);
        assert_eq!((h.key.as_str(), h.seen.as_str()), (ids::normalize("M1").as_str(), "2026-11-23T10:00:00Z"));
    }

    #[test]
    fn played_after_compares_server_dates_to_the_second() {
        assert!(played_after("2026-11-24T12:52:47.1Z", "2026-11-24T12:52:46.9433933Z"));
        assert!(!played_after("2026-11-24T12:52:46.9Z", "2026-11-24T12:52:46.1234567Z"), "same second is not newer");
        assert!(!played_after("2026-11-23T21:22:11Z", "2026-11-24T07:42:56Z"));
        assert!(played_after("2026-11-23T21:22:11Z", ""), "a removal that saw no date yields to any play");
    }

    #[test]
    fn an_unanswered_view_does_not_replace_a_library_with_a_movie_query() {
        use crate::catalog::rendezvous_test_support::Rendezvous;

        fn answer(path: &str) -> String {
            if path.starts_with("/UserViews") { "[]".into() }
            else { r#"{"Items":[],"TotalRecordCount":0}"#.into() }
        }

        let _guard = nj_base::testlock::serial();
        assert!(nj_net::net::global_init());
        let server = Rendezvous::start(&[], answer);
        let client = crate::catalog::client_for(server.sid).unwrap();
        let jellyfin = client.jf().expect("Jellyfin test seat");
        let section = ids::intern("11223344556677889900112233445566");
        let query = SectionQuery {
            section_key: section, sort: "titleSort", filters: &[], start: 0, size: 20, include_meta: true,
        };

        assert!(jellyfin.section_page(&query).is_none());
        assert!(jellyfin.section_directory(section, "firstCharacter", None, &[]).is_none());
        let pending = server.seen();
        assert_eq!(pending.len(), 2);
        assert!(pending.iter().all(|path| path.starts_with("/UserViews?")));

        let episodes = [("type".to_owned(), "4".to_owned())];
        assert!(jellyfin.section_page(&SectionQuery { filters: &episodes, ..query }).is_some());
        let known = server.seen();
        assert_eq!(known.len(), 3);
        assert!(known[2].starts_with("/Items?") && known[2].contains("IncludeItemTypes=Episode"));
    }

    #[test]
    fn a_full_jellyfin_search_page_cannot_hide_a_matching_type() {
        use crate::catalog::rendezvous_test_support::Rendezvous;

        fn answer(path: &str) -> String {
            let show = serde_json::json!({"Id":"11223344556677889900112233445566",
                "Type":"Series", "Name":"Matching Series"});
            if path.starts_with("/Persons?") {
                return r#"{"Items":[],"TotalRecordCount":0}"#.into();
            }
            if path.contains("searchTerm=narrow") || path.contains("IncludeItemTypes=Series") {
                return serde_json::json!({"Items":[show],"TotalRecordCount":1}).to_string();
            }
            if path.contains("IncludeItemTypes=Movie%2C") {
                let movies: Vec<_> = (0..4).map(|i| serde_json::json!({"Id":format!("{:032x}",i + 1),
                    "Type":"Movie", "Name":format!("Matching Movie {i}")})).collect();
                return serde_json::json!({"Items":movies,"TotalRecordCount":5}).to_string();
            }
            r#"{"Items":[],"TotalRecordCount":0}"#.into()
        }

        let _guard = nj_base::testlock::serial();
        assert!(nj_net::net::global_init());
        let server = Rendezvous::start(&[], answer);
        let client = crate::catalog::client_for(server.sid).unwrap();
        let jellyfin = client.jf().expect("Jellyfin test seat");
        let groups = |answer: JfSearch| answer.groups.into_iter()
            .map(|(kind, items)| (kind, items.into_iter().map(|item| item.name).collect::<Vec<_>>()))
            .collect::<std::collections::BTreeMap<_, _>>();

        let wide = groups(jellyfin.search_results("wide", 1).expect("wide search"));
        assert_eq!(wide["Movie"], ["Matching Movie 0"]);
        assert_eq!(wide["Series"], ["Matching Series"]);
        let wide_paths = server.seen();
        assert!(wide_paths.iter().any(|path| path.contains("IncludeItemTypes=Series")));
        assert!(!wide_paths.iter().any(|path| path.contains("IncludeItemTypes=Movie&")));

        let narrow = groups(jellyfin.search_results("narrow", 1).expect("narrow search"));
        assert_eq!(narrow["Series"], ["Matching Series"]);
        let all_paths = server.seen();
        assert_eq!(all_paths.len() - wide_paths.len(), 2,
            "a complete combined page needs no additional type queries");
    }

    #[test]
    fn plex_sort_expressions_translate_to_items_sorts() {
        assert_eq!(sort_by("titleSort:asc"), ("SortName".to_string(), "Ascending"));
        assert_eq!(sort_by("addedAt:desc"), ("DateCreated,SortName".to_string(), "Descending"));
        assert_eq!(sort_by("showOrder:desc").0, "SeriesSortName,ParentIndexNumber,IndexNumber,SortName");
        assert_eq!(sort_by("random").0, "Random");
        assert_eq!(sort_by("").0, "SortName");
        assert_eq!(sort_by("nonsense:desc"), ("SortName".to_string(), "Descending"));
    }

    #[test]
    fn the_query_builder_encodes_values_and_skips_empty_ones() {
        assert_eq!(Q::new("/Items").s("searchTerm", "tom & jerry").s("ParentId", "").i("Limit", 5).build(),
            "/Items?searchTerm=tom%20%26%20jerry&Limit=5");
        assert_eq!(Q::new("/x?a=1").b("Recursive", true).build(), "/x?a=1&Recursive=true");
    }

    #[test]
    fn every_advertised_sort_is_one_the_translator_knows() {
        for t in ["Movie", "Series", "Episode", "Season"] {
            for s in &sort_menu(t).types[0].sort {
                let (fields, _) = sort_by(&format!("{}:asc", s.key));
                assert!(fields != "SortName" || s.key == "titleSort", "{} unmapped", s.key);
            }
        }
    }
}
