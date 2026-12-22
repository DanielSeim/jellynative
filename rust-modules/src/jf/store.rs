//! **The Jellyfin sign-in this install keeps**: which server, and the access token it minted for
//! this television. Kept inside the session record (`session::set_jellyfin_sign_in`), so on a
//! television it reaches the DB8 helper with the Plex credentials; read once at boot and replaced
//! on every sign-in. Its own file (`paths::jellyfin_candidates`, 0600, the session file's atomic
//! door) is the fallback for a record that cannot take it, and the one earlier builds wrote.
//!
//! The process also holds the live copy ([`current`]), because the account chip and the sign-out
//! path ask "who is signed in" every frame and must not read storage to answer it. Only [`load`]
//! and the memory writers ([`set_live`], [`remember`], [`activate`], [`forget_user`]) change it,
//! so a test that never calls them sees nobody signed in. The storage half ([`persist`],
//! [`erase`]) is IO and belongs on the storage worker.
//!
//! **More than one user and server** can be kept ([`Roster`]): every sign-in this
//! television has made, each with its own token and DeviceId basis, and which of them is
//! active. The record is written so that an OLDER build reading it still finds a sign-in: the
//! active user's own fields stay at the top level, exactly where a version-1 record kept them,
//! and the whole list rides beside them under `users` — a field an older build ignores. A
//! version-1 record reads back as a roster of one.
//!
//! **The server survives a sign-out** ([`RecentServer`]): its address, name and id — never a
//! token or a user — stay behind when the last user signs out, so the sign-in screen can offer
//! it as *Recent*. Only Delete all local data ([`forget_everything`] + [`erase`]) removes it. A
//! record holding nothing else carries no top-level sign-in fields, so no build reads it as one.
use super::auth::SignedIn;
use super::seat::Seat;
use crate::catalog::session::Session;
use crate::catalog::Origin;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

/// The record shape this build writes: version 2 is version 1's fields for the ACTIVE user plus
/// `users`, the whole roster.
const VERSION: u32 = 2;

/// At most this many users are kept. A sign-in past it replaces the user signed in longest ago.
pub const MAX_USERS: usize = 12;

/// At most this many Continue Watching removals are kept per user; past it the oldest goes.
const MAX_DECK_HIDDEN: usize = 32;
/// Keep the most recently adjusted music libraries, avoiding unbounded local account data.
const MAX_MUSIC_LIBRARIES: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MusicBrowse {
    library: String,
    preferences: super::music::BrowsePreferences,
}

/// Invalid or future optional preference entries must never invalidate a usable sign-in.
fn read_music_browse<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<MusicBrowse>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let Some(entries) = value.as_array() else { return Ok(Vec::new()); };
    let mut result = Vec::new();
    for entry in entries.iter().rev() {
        let Ok(mut entry) = serde_json::from_value::<MusicBrowse>(entry.clone()) else { continue; };
        entry.library = super::ids::normalize(&entry.library);
        if entry.library.len() != 32 || result.iter().any(|old: &MusicBrowse| old.library == entry.library) { continue; }
        entry.preferences.normalize();
        if entry.preferences != super::music::BrowsePreferences::default() { result.push(entry); }
        if result.len() >= MAX_MUSIC_LIBRARIES { break; }
    }
    result.reverse();
    Ok(result)
}

const MAX_VIDEO_BROWSE_ENTRIES: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct VideoBrowse {
    library: String,
    tab: super::video_library::Tab,
    preferences: super::video_library::BrowsePreferences,
}

fn read_video_browse<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<VideoBrowse>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let Some(entries) = value.as_array() else { return Ok(Vec::new()); };
    let mut result = Vec::new();
    let mut keys = Vec::new();
    for value in entries.iter().rev() {
        let Ok(mut entry) = serde_json::from_value::<VideoBrowse>(value.clone()) else { continue; };
        entry.library = super::ids::normalize(&entry.library);
        if entry.library.len() != 32 || !entry.library.bytes().all(|byte| byte.is_ascii_hexdigit())
            || keys.iter().any(|(library, tab)| library == &entry.library && *tab == entry.tab) { continue; }
        keys.push((entry.library.clone(), entry.tab));
        entry.preferences.normalize();
        if entry.preferences != super::video_library::BrowsePreferences::defaults(entry.tab) { result.push(entry); }
        if result.len() >= MAX_VIDEO_BROWSE_ENTRIES { break; }
    }
    result.reverse();
    Ok(result)
}

/// **One card taken off Continue Watching on this television** — Jellyfin has no hide flag, so the
/// removal is kept here. `key` is the series (for an episode) or the item, normalized; `seen` is
/// the newest `LastPlayedDate` the server had for it when it was removed. Activity newer than that
/// brings the card back, so both sides of the comparison are the server's clock.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckHide {
    pub key: String,
    #[serde(default)]
    pub seen: String,
}

fn read_skip_lengths<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<super::video_preferences::SkipLengths>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

fn read_video_channels<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<super::video_preferences::AudioChannels>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

fn read_home_layout<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<super::home_preferences::Layout>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

fn read_home_orientation<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<super::home_preferences::Orientation>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LibraryLanding {
    pub library: String,
    pub choice: super::home_preferences::Landing,
}

fn read_live_tv_landing<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<super::home_preferences::Landing>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).ok().filter(|choice| super::home_preferences::LandingKind::LiveTv.options().contains(choice)))
}

fn read_library_landing<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<LibraryLanding>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stored {
    #[serde(default)]
    pub version: u32,
    /// `Origin::server_url()` of the server — scheme, host and port, and the path its API is
    /// mounted at when it is not the root (`https://host/jellyfin`, issue #52).
    pub server: String,
    pub token: String,
    pub user_id: String,
    #[serde(default)]
    pub user_name: String,
    #[serde(default)]
    pub server_id: String,
    #[serde(default)]
    pub server_name: String,
    #[serde(default)]
    pub server_version: String,
    /// The DeviceId basis the token was minted under ([`Seat::device_user`]). Restored verbatim:
    /// a different basis would present the token from a device the server never issued it to.
    #[serde(default)]
    pub device_user: String,
    /// Install identity used when this access token was issued. Older accounts inherit the boot identity.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub install_id: String,
    /// The user's picture as the server tagged it (`PrimaryImageTag`); `""` when they have none
    /// or a build that did not record it kept them. Not written while empty, so a record with no
    /// picture is byte-for-byte what an earlier build wrote.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub image_tag: String,
    /// Cards this user removed from Continue Watching ([`DeckHide`]). Not written while empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deck_hidden: Vec<DeckHide>,
    #[serde(default, deserialize_with = "read_music_browse", skip_serializing_if = "Vec::is_empty")]
    pub(crate) music_browse: Vec<MusicBrowse>,
    #[serde(default, deserialize_with = "read_video_browse", skip_serializing_if = "Vec::is_empty")]
    pub(crate) video_browse: Vec<VideoBrowse>,
    #[serde(default, deserialize_with = "read_home_layout", skip_serializing_if = "Option::is_none")]
    pub(crate) home_layout: Option<super::home_preferences::Layout>,
    #[serde(default, deserialize_with = "read_home_orientation", skip_serializing_if = "Option::is_none")]
    pub(crate) home_orientation: Option<super::home_preferences::Orientation>,
    #[serde(default, deserialize_with = "read_library_landing", skip_serializing_if = "Vec::is_empty")]
    pub(crate) library_landing: Vec<LibraryLanding>,
    #[serde(default, deserialize_with = "read_live_tv_landing", skip_serializing_if = "Option::is_none")]
    pub(crate) live_tv_landing: Option<super::home_preferences::Landing>,
    #[serde(default, deserialize_with = "read_video_channels", skip_serializing_if = "Option::is_none")]
    pub(crate) video_audio_channels: Option<super::video_preferences::AudioChannels>,
    #[serde(default, deserialize_with = "read_skip_lengths", skip_serializing_if = "Option::is_none")]
    pub(crate) playback_skip_lengths: Option<super::video_preferences::SkipLengths>,
    #[serde(default, skip_serializing_if = "nj_platform::i18n::DateLocale::is_auto")]
    pub(crate) date_locale: nj_platform::i18n::DateLocale,
    #[serde(default, deserialize_with = "read_video_bitrates", skip_serializing_if = "Option::is_none")]
    pub(crate) video_bitrates: Option<super::video_preferences::VideoBitrates>,
    #[serde(default, deserialize_with = "read_segment_actions", skip_serializing_if = "Option::is_none")]
    pub(crate) segment_actions: Option<super::video_preferences::SegmentActions>,
    #[serde(default, deserialize_with = "read_optional_bool", skip_serializing_if = "Option::is_none")]
    pub(crate) next_video_overlay: Option<bool>,
    #[serde(default, deserialize_with = "read_optional_bool", skip_serializing_if = "Option::is_none")]
    pub(crate) episode_home_images: Option<bool>,
    #[serde(default, deserialize_with = "read_optional_bool", skip_serializing_if = "Option::is_none")]
    pub(crate) detail_backdrops: Option<bool>,
    #[serde(default, deserialize_with = "read_next_up", skip_serializing_if = "Option::is_none")]
    pub(crate) next_up: Option<super::home_preferences::NextUp>,
    #[serde(default, deserialize_with = "read_library_page_size", skip_serializing_if = "Option::is_none")]
    pub(crate) library_page_size: Option<u16>,
    #[serde(default, deserialize_with = "read_screensaver", skip_serializing_if = "Option::is_none")]
    pub(crate) screensaver: Option<super::preferences::ScreensaverPreferences>,
    #[serde(default, deserialize_with = "read_artwork", skip_serializing_if = "Option::is_none")]
    pub(crate) artwork: Option<super::preferences::ArtworkPreferences>,
    #[serde(default, deserialize_with = "read_theme", skip_serializing_if = "Option::is_none")]
    pub(crate) theme: Option<super::preferences::DisplayTheme>,
    #[serde(default, deserialize_with = "read_theme_media", skip_serializing_if = "Option::is_none")]
    pub(crate) theme_media: Option<super::preferences::ThemeMediaPreferences>,
    #[serde(default, deserialize_with = "read_live_guide", skip_serializing_if = "Option::is_none")]
    pub(crate) live_guide: Option<super::livetv::guide_options::Settings>,
    #[serde(default, deserialize_with = "read_program_options", skip_serializing_if="Option::is_none")]
    pub(crate) live_program_options: Option<[super::livetv::program_preferences::Options;6]>,
}

impl Stored {
    /// The profile key this user's pins, searches and offsets are filed under.
    pub fn profile_key(&self) -> String {
        crate::catalog::session::jellyfin_profile_key(&super::ids::normalize(&self.user_id))
    }

    pub fn new(origin: &Origin, s: &SignedIn) -> Self {
        Self {
            version: VERSION,
            server: origin.server_url(),
            token: s.token.clone(),
            user_id: s.user_id.clone(),
            user_name: s.user_name.clone(),
            server_id: s.server_id.clone(),
            server_name: s.server_name.clone(),
            server_version: s.server_version.clone(),
            device_user: s.device_user.clone(),
            install_id: s.install_id.clone(),
            image_tag: s.image_tag.clone(),
            deck_hidden: Vec::new(),
            music_browse: Vec::new(),
            video_browse: Vec::new(),
            home_layout: None,
            home_orientation: None,
            library_landing: Vec::new(),
            live_tv_landing: None,
            video_audio_channels: None,
            playback_skip_lengths: None,
            date_locale: Default::default(),
            video_bitrates: None,
            segment_actions: None,
            next_video_overlay: None,
            episode_home_images: None,
            detail_backdrops: None,
            next_up: None,
            library_page_size: None,
            screensaver: None,
            artwork: None,
            theme: None,
            theme_media: None,
            live_guide: None,
            live_program_options: None,
        }
    }

    /// The user's picture as an artwork path ([`super::images::user_image`]), `""` without one.
    pub fn image(&self) -> String {
        super::images::user_image(&self.user_id, &self.image_tag)
    }

    pub fn origin(&self) -> Option<Origin> {
        Origin::parse_server(&self.server)
    }

    pub fn seat(&self) -> Seat {
        Seat {
            user_id: self.user_id.clone(),
            server_id: super::ids::normalize(&self.server_id),
            server_name: self.server_name.clone(),
            server_version: self.server_version.clone(),
            user_name: self.user_name.clone(),
            device_user: self.device_user.clone(),
        }
    }

    fn usable(&self) -> bool {
        !self.token.is_empty() && self.origin().is_some()
    }

    /// Whether `self` and `other` are the same person on the same server — the roster's identity.
    /// The server is compared by origin AND by its own id when both know it, so one server reached
    /// at two addresses is still one server's user.
    pub fn same_user(&self, other: &Stored) -> bool {
        let ids = |a: &str, b: &str| super::ids::normalize(a) == super::ids::normalize(b);
        let same_server = self.server == other.server
            || (!self.server_id.is_empty() && !other.server_id.is_empty() && ids(&self.server_id, &other.server_id));
        same_server && !self.user_id.is_empty() && ids(&self.user_id, &other.user_id)
    }
}

/// **The server this television last signed in to**: what names it and reaches it, nothing that
/// signs anyone in. Kept after a sign-out for the sign-in screen's *Recent* row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentServer {
    /// `Origin::server_url()` of the server.
    pub server: String,
    #[serde(default)]
    pub server_id: String,
    #[serde(default)]
    pub server_name: String,
}

impl RecentServer {
    fn of(s: &Stored) -> Self {
        Self { server: s.server.clone(), server_id: s.server_id.clone(), server_name: s.server_name.clone() }
    }

    pub fn origin(&self) -> Option<Origin> {
        Origin::parse_server(&self.server)
    }
}

/// **The person's answer about connecting to one Jellyfin server without encryption** — by the
/// server's own id (normalized) AND the exact plaintext origin they were asked about, so the same
/// server at another address, or another server at this one, is asked again. No user, no token:
/// it outlives every sign-out, and only Delete all local data (or Settings) removes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaintextAllow {
    pub server_id: String,
    /// `Origin::server_url()` of the plaintext origin.
    pub server: String,
    #[serde(default)]
    pub server_name: String,
    pub allowed: bool,
}

/// **Every Jellyfin user this television keeps a sign-in for**, which one is active, and the
/// server signed in to last.
///
/// Ordered most recently signed in first; `active` indexes `users` and is `None` while nobody is
/// signed in (a roster of users kept for the who's-watching picker, with none of them chosen yet).
/// `recent` outlives the users: signing everyone out leaves it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roster {
    pub users: Vec<Stored>,
    pub active: Option<usize>,
    pub recent: Option<RecentServer>,
    /// The person's answers about unencrypted connections, one per (server, origin).
    pub plaintext: Vec<PlaintextAllow>,
}

impl Roster {
    /// The active user, if any.
    pub fn current(&self) -> Option<&Stored> {
        self.active.and_then(|i| self.users.get(i))
    }

    /// Keep `s` and make it the active user: it replaces the same user's older sign-in (a fresh
    /// token) and moves to the front. Past [`MAX_USERS`] the user at the back is dropped.
    pub fn remember(&mut self, mut s: Stored) {
        if let Some(old) = self.users.iter().find(|u| u.same_user(&s)) {
            if s.deck_hidden.is_empty() {
                s.deck_hidden = old.deck_hidden.clone();
            }
            if s.music_browse.is_empty() { s.music_browse = old.music_browse.clone(); }
            if s.video_browse.is_empty() { s.video_browse = old.video_browse.clone(); }
            if s.home_layout.is_none() { s.home_layout = old.home_layout.clone(); }
            if s.home_orientation.is_none() { s.home_orientation = old.home_orientation; }
            if s.library_landing.is_empty() { s.library_landing = old.library_landing.clone(); }
            if s.live_tv_landing.is_none() { s.live_tv_landing = old.live_tv_landing; }
            if s.video_audio_channels.is_none() { s.video_audio_channels = old.video_audio_channels; }
            if s.playback_skip_lengths.is_none() { s.playback_skip_lengths = old.playback_skip_lengths; }
            if s.date_locale.is_auto() { s.date_locale = old.date_locale; }
            if s.video_bitrates.is_none() { s.video_bitrates = old.video_bitrates; }
            if s.segment_actions.is_none() { s.segment_actions = old.segment_actions; }
            if s.next_video_overlay.is_none() { s.next_video_overlay = old.next_video_overlay; }
            if s.episode_home_images.is_none() { s.episode_home_images = old.episode_home_images; }
            if s.detail_backdrops.is_none() { s.detail_backdrops = old.detail_backdrops; }
            if s.next_up.is_none() { s.next_up = old.next_up; }
            if s.library_page_size.is_none() { s.library_page_size = old.library_page_size; }
            if s.screensaver.is_none() { s.screensaver = old.screensaver; }
            if s.artwork.is_none() { s.artwork = old.artwork; }
            if s.theme.is_none() { s.theme = old.theme; }
            if s.theme_media.is_none() { s.theme_media = old.theme_media; }
            if s.live_guide.is_none() { s.live_guide = old.live_guide; }
            if s.live_program_options.is_none() { s.live_program_options = old.live_program_options; }
        }
        self.users.retain(|u| !u.same_user(&s));
        self.recent = Some(RecentServer::of(&s));
        self.users.insert(0, s);
        self.users.truncate(MAX_USERS);
        self.active = Some(0);
    }

    /// Make the kept user `user_id` (on `server`) the active one. `false` when no such user is kept.
    pub fn activate(&mut self, server: &str, user_id: &str) -> bool {
        let probe = Stored { server: server.to_owned(), user_id: user_id.to_owned(), ..Stored::default() };
        match self.users.iter().position(|u| u.same_user(&probe)) {
            Some(i) => {
                self.active = Some(i);
                true
            }
            None => false,
        }
    }

    /// Stop keeping the user `user_id` (on `server`). The active one leaves nobody active.
    pub fn forget(&mut self, server: &str, user_id: &str) -> bool {
        let probe = Stored { server: server.to_owned(), user_id: user_id.to_owned(), ..Stored::default() };
        let Some(i) = self.users.iter().position(|u| u.same_user(&probe)) else { return false };
        self.users.remove(i);
        self.active = match self.active {
            Some(a) if a == i => None,
            Some(a) if a > i => Some(a - 1),
            a => a,
        };
        true
    }

    /// Record the kept user `user_id`'s (on `server`) picture tag as the server has it now.
    /// `false` when no such user is kept or the tag is unchanged — nothing to write.
    pub fn set_image_tag(&mut self, server: &str, user_id: &str, tag: &str) -> bool {
        let probe = Stored { server: server.to_owned(), user_id: user_id.to_owned(), ..Stored::default() };
        match self.users.iter_mut().find(|u| u.same_user(&probe)) {
            Some(u) if u.image_tag != tag => {
                u.image_tag = tag.to_owned();
                true
            }
            _ => false,
        }
    }

    /// The kept user `user_id` (on `server`), for a change to it.
    fn user_mut(&mut self, server: &str, user_id: &str) -> Option<&mut Stored> {
        let probe = Stored { server: server.to_owned(), user_id: user_id.to_owned(), ..Stored::default() };
        self.users.iter_mut().find(|u| u.same_user(&probe))
    }

    /// Keep `hide` for the user, replacing an earlier one for the same key. `false` when no such
    /// user is kept.
    pub fn hide_on_deck(&mut self, server: &str, user_id: &str, hide: DeckHide) -> bool {
        let Some(u) = self.user_mut(server, user_id) else { return false };
        u.deck_hidden.retain(|h| h.key != hide.key);
        u.deck_hidden.push(hide);
        let over = u.deck_hidden.len().saturating_sub(MAX_DECK_HIDDEN);
        u.deck_hidden.drain(..over);
        true
    }

    fn music_preferences(&self, server: &str, user_id: &str, library: &str) -> super::music::BrowsePreferences {
        self.current().filter(|user| user.server == server && user.user_id == user_id)
            .and_then(|user| user.music_browse.iter().find(|entry| entry.library == library))
            .map(|entry| entry.preferences.clone()).unwrap_or_default()
    }

    fn update_music_preferences(&mut self, server: &str, user_id: &str, library: &str,
        category: super::music::Category, query: super::music::AlbumQuery, view: super::music::ArtistView) -> bool {
        let Some(index) = category.browse_option_index() else { return false; };
        let mut preferences = self.music_preferences(server, user_id, library);
        if category == super::music::Category::Tracks {
            preferences.songs = query;
        } else {
            preferences.queries[index] = query;
            preferences.artist_views[index] = view;
        }
        self.remember_music_preferences(server, user_id, library, preferences)
    }

    fn remember_music_preferences(&mut self, server: &str, user_id: &str, library: &str,
        mut preferences: super::music::BrowsePreferences) -> bool {
        let Some(user) = self.active.and_then(|index| self.users.get_mut(index)) else { return false; };
        if user.server != server || user.user_id != user_id || library.len() != 32 { return false; }
        preferences.normalize();
        let old = user.music_browse.iter().position(|entry| entry.library == library);
        if old.is_some_and(|index| user.music_browse[index].preferences == preferences) { return false; }
        if let Some(index) = old { user.music_browse.remove(index); }
        if preferences == super::music::BrowsePreferences::default() { return old.is_some(); }
        user.music_browse.push(MusicBrowse { library: library.to_owned(), preferences });
        let over = user.music_browse.len().saturating_sub(MAX_MUSIC_LIBRARIES);
        user.music_browse.drain(..over);
        true
    }

    /// Drop the user's removal of `key`. `false` when there was none.
    pub fn unhide_on_deck(&mut self, server: &str, user_id: &str, key: &str) -> bool {
        let Some(u) = self.user_mut(server, user_id) else { return false };
        let before = u.deck_hidden.len();
        u.deck_hidden.retain(|h| h.key != key);
        u.deck_hidden.len() != before
    }

    /// Sign every user out and keep only the server signed in to last.
    pub fn sign_out_all(&mut self) {
        self.users.clear();
        self.active = None;
    }

    /// The record this roster is kept as: the active user's fields at the top (where a version-1
    /// reader looks), the whole list under `users`, the last server under `recent_server`. With no
    /// users it is `version` and `recent_server` alone — no field an older build reads as a
    /// sign-in. `None` when there is nothing at all to keep.
    fn to_value(&self) -> Option<serde_json::Value> {
        let recent = self.recent.as_ref().map(serde_json::to_value).transpose().ok()?;
        let plaintext = (!self.plaintext.is_empty()).then(|| serde_json::to_value(&self.plaintext).ok()).flatten();
        if self.users.is_empty() {
            if recent.is_none() && plaintext.is_none() {
                return None;
            }
            let mut value = serde_json::json!({ "version": VERSION });
            let object = value.as_object_mut()?;
            if let Some(recent) = recent {
                object.insert("recent_server".into(), recent);
            }
            if let Some(plaintext) = plaintext {
                object.insert("plaintext".into(), plaintext);
            }
            return Some(value);
        }
        let top = self.current().cloned().unwrap_or_default();
        let mut value = serde_json::to_value(Stored { version: VERSION, ..top }).ok()?;
        let users: Vec<Stored> = self.users.iter().map(|u| Stored { version: VERSION, ..u.clone() }).collect();
        let object = value.as_object_mut()?;
        object.insert("users".into(), serde_json::to_value(users).ok()?);
        if let Some(recent) = recent {
            object.insert("recent_server".into(), recent);
        }
        if let Some(plaintext) = plaintext {
            object.insert("plaintext".into(), plaintext);
        }
        Some(value)
    }

    /// Read a kept record of either version. A version-1 record is a roster of one, active; in a
    /// version-2 record the active user is the one whose fields sit at the top. Entries without a
    /// token or a server are not anyone and are dropped. A record without `recent_server` (one
    /// written before it existed) takes the active user's server, else the newest user's.
    fn from_value(value: &serde_json::Value) -> Option<Roster> {
        let top = serde_json::from_value::<Stored>(value.clone()).ok();
        let listed = value
            .get("users")
            .and_then(|u| serde_json::from_value::<Vec<Stored>>(u.clone()).ok())
            .unwrap_or_default();
        let mut users: Vec<Stored> = if listed.is_empty() { top.iter().cloned().collect() } else { listed };
        users.retain(Stored::usable);
        users.truncate(MAX_USERS);
        let active = top.filter(Stored::usable).and_then(|t| users.iter().position(|u| u.same_user(&t)));
        let recent = value
            .get("recent_server")
            .and_then(|r| serde_json::from_value::<RecentServer>(r.clone()).ok())
            .filter(|r| r.origin().is_some())
            .or_else(|| active.or(if users.is_empty() { None } else { Some(0) }).map(|i| RecentServer::of(&users[i])));
        let plaintext: Vec<PlaintextAllow> = value
            .get("plaintext")
            .and_then(|p| serde_json::from_value::<Vec<PlaintextAllow>>(p.clone()).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|p| !p.server_id.is_empty() && Origin::parse_server(&p.server).is_some())
            .collect();
        if users.is_empty() && recent.is_none() && plaintext.is_empty() {
            return None;
        }
        Some(Roster { users, active, recent, plaintext })
    }
}

static ROSTER: Mutex<Roster> = Mutex::new(Roster { users: Vec::new(), active: None, recent: None, plaintext: Vec::new() });

/// Every change to the live roster goes through here, so the profile key the rest of the app
/// files history under (`session::current_profile_key`) always names the active user.
fn with_roster<T>(f: impl FnOnce(&mut Roster) -> T) -> T {
    let mut roster = ROSTER.lock().unwrap_or_else(|e| e.into_inner());
    let previous_date = roster.current().map_or_else(Default::default, |user| user.date_locale);
    let out = f(&mut roster);
    let active_date = roster.current().map_or_else(Default::default, |user| user.date_locale);
    if active_date != previous_date { nj_platform::i18n::set_date_locale(active_date); }
    let active = roster.current().map(|u| super::ids::normalize(&u.user_id));
    crate::catalog::session::set_jellyfin_profile(active.as_deref());
    out
}

/// Make `s` the sign-in this process runs on, keeping it in the roster (`None`: nobody is signed
/// in and no user is kept; the server signed in to last stays, for *Recent*). Memory only.
pub fn set_live(s: Option<Stored>) {
    with_roster(|r| match s {
        Some(s) => r.remember(s),
        None => r.sign_out_all(),
    });
}

/// Forget every user AND the server signed in to last — Delete all local data. Memory only; the
/// caller removes the stored copies ([`erase`]).
pub fn forget_everything() {
    with_roster(|r| *r = Roster::default());
}

/// The server signed in to last, kept through a sign-out for the sign-in screen's *Recent* row.
pub fn recent_server() -> Option<RecentServer> {
    with_roster(|r| r.recent.clone())
}

/// The person's answer about the server `server_id` (normalized) at `origin`, if they gave one.
pub fn plaintext_choice(server_id: &str, origin: &Origin) -> Option<bool> {
    let base = origin.server_url();
    with_roster(|r| r.plaintext.iter().find(|p| p.server_id == server_id && p.server == base).map(|p| p.allowed))
}

/// Record the person's answer about `server_id` at `origin`. Memory only; [`persist`] writes it.
pub fn set_plaintext(server_id: &str, server_name: &str, origin: &Origin, allowed: bool) {
    let base = origin.server_url();
    with_roster(|r| {
        r.plaintext.retain(|p| !(p.server_id == server_id && p.server == base));
        r.plaintext.push(PlaintextAllow { server_id: server_id.to_owned(), server: base, server_name: server_name.to_owned(), allowed });
    });
}

/// Every answer given, for Settings' *Unencrypted connections*.
pub fn plaintext_answers() -> Vec<PlaintextAllow> {
    with_roster(|r| r.plaintext.clone())
}

/// Keep `s` beside the users already kept and make it the active one. Memory only.
pub fn remember(s: Stored) {
    with_roster(|r| r.remember(s));
}

/// Make the kept user `user_id` on `server` the active one. Memory only.
pub fn activate(server: &str, user_id: &str) -> bool {
    with_roster(|r| r.activate(server, user_id))
}

/// Record the kept user's picture tag ([`Roster::set_image_tag`]). Memory only; `true` means it
/// changed and [`persist`] should write it.
pub fn set_image_tag(server: &str, user_id: &str, tag: &str) -> bool {
    with_roster(|r| r.set_image_tag(server, user_id, tag))
}

/// Keep a Continue Watching removal ([`Roster::hide_on_deck`]). Memory only.
pub fn hide_on_deck(server: &str, user_id: &str, hide: DeckHide) -> bool {
    with_roster(|r| r.hide_on_deck(server, user_id, hide))
}

/// Drop a Continue Watching removal ([`Roster::unhide_on_deck`]). Memory only.
pub fn unhide_on_deck(server: &str, user_id: &str, key: &str) -> bool {
    with_roster(|r| r.unhide_on_deck(server, user_id, key))
}

/// The user's Continue Watching removals.
pub fn deck_hidden(server: &str, user_id: &str) -> Vec<DeckHide> {
    with_roster(|r| r.user_mut(server, user_id).map(|u| u.deck_hidden.clone()).unwrap_or_default())
}

pub(crate) fn music_preferences(server: &str, user_id: &str, library: &str) -> super::music::BrowsePreferences {
    with_roster(|roster| roster.music_preferences(server, user_id, library))
}

pub(crate) fn update_music_preferences(server: &str, user_id: &str, library: &str,
    category: super::music::Category, query: super::music::AlbumQuery, view: super::music::ArtistView) -> bool {
    with_roster(|roster| roster.update_music_preferences(server, user_id, library, category, query, view))
}

pub(crate) fn video_browse(server: &str, user_id: &str, library: &str, tab: super::video_library::Tab)
    -> super::video_library::BrowsePreferences {
    let key = super::ids::normalize(library);
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().filter(|user| user.server == server && user.user_id == user_id)
        .and_then(|user| user.video_browse.iter().find(|entry| entry.library == key && entry.tab == tab))
        .map_or_else(|| super::video_library::BrowsePreferences::defaults(tab), |entry| entry.preferences.clone())
}

pub(crate) fn set_video_browse(server: &str, user_id: &str, library: &str, tab: super::video_library::Tab,
    mut preferences: super::video_library::BrowsePreferences) -> bool {
    let key = super::ids::normalize(library);
    if key.len() != 32 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) { return false; }
    preferences.normalize();
    with_roster(|roster| {
        let Some(index) = roster.active else { return false; };
        let Some(user) = roster.users.get(index) else { return false; };
        if user.server != server || user.user_id != user_id { return false; }
        let old = user.video_browse.clone();
        let default = super::video_library::BrowsePreferences::defaults(tab);
        let previous = old.iter().find(|entry| entry.library == key && entry.tab == tab).map_or(&default, |entry| &entry.preferences);
        if previous == &preferences { return true; }
        let mut next = old.clone();
        next.retain(|entry| entry.library != key || entry.tab != tab);
        if preferences != default { next.push(VideoBrowse { library: key, tab, preferences }); }
        let over = next.len().saturating_sub(MAX_VIDEO_BROWSE_ENTRIES);
        next.drain(..over);
        roster.users[index].video_browse = next;
        if persist(roster) { true } else { roster.users[index].video_browse = old; false }
    })
}

pub(crate) fn video_audio_channels(server: &str, user_id: &str) -> super::video_preferences::AudioChannels {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().filter(|user| user.server == server && user.user_id == user_id)
        .and_then(|user| user.video_audio_channels).unwrap_or_default()
}

pub(crate) fn current_video_audio_channels() -> super::video_preferences::AudioChannels {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().and_then(|user| user.video_audio_channels).unwrap_or_default()
}

pub(crate) fn set_video_audio_channels(server: &str, user_id: &str, channels: super::video_preferences::AudioChannels) -> bool {
    with_roster(|roster| {
        let Some(index) = roster.active else { return false };
        let Some(user) = roster.users.get(index) else { return false };
        if user.server != server || user.user_id != user_id { return false; }
        let old = user.video_audio_channels;
        if old.unwrap_or_default() == channels { return true; }
        roster.users[index].video_audio_channels = Some(channels);
        if persist(roster) { true } else {
            roster.users[index].video_audio_channels = old;
            false
        }
    })
}

fn read_video_bitrates<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<super::video_preferences::VideoBitrates>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

pub(crate) fn video_bitrates(server: &str, token: &str) -> super::video_preferences::VideoBitrates {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().filter(|user| user.server == server && !token.is_empty() && user.token == token)
        .and_then(|user| user.video_bitrates).unwrap_or_default()
}

pub(crate) fn current_video_bitrates() -> super::video_preferences::VideoBitrates {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().and_then(|user| user.video_bitrates).unwrap_or_default()
}

pub(crate) fn set_video_bitrate(server: &str, user_id: &str, network: super::video_preferences::VideoNetwork,
    choice: super::video_preferences::VideoBitrate) -> bool {
    with_roster(|roster| {
        let Some(index) = roster.active else { return false; };
        let Some(user) = roster.users.get(index) else { return false; };
        if user.server != server || user.user_id != user_id { return false; }
        let old = user.video_bitrates;
        let updated = old.unwrap_or_default().with(network, choice);
        if old == Some(updated) { return true; }
        roster.users[index].video_bitrates = Some(updated);
        if persist(roster) { true } else {
            roster.users[index].video_bitrates = old;
            false
        }
    })
}

fn read_segment_actions<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<super::video_preferences::SegmentActions>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

pub(crate) fn segment_actions(server: &str, token: &str) -> super::video_preferences::SegmentActions {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().filter(|user| user.server == server && !token.is_empty() && user.token == token)
        .and_then(|user| user.segment_actions).unwrap_or_default()
}

pub(crate) fn current_segment_actions() -> super::video_preferences::SegmentActions {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().and_then(|user| user.segment_actions).unwrap_or_default()
}

pub(crate) fn set_segment_action(server: &str, user_id: &str, kind: super::video_preferences::SegmentKind,
    action: super::video_preferences::SegmentAction) -> bool {
    with_roster(|roster| {
        let Some(index) = roster.active else { return false; };
        let Some(user) = roster.users.get(index) else { return false; };
        if user.server != server || user.user_id != user_id { return false; }
        let old = user.segment_actions;
        let updated = old.unwrap_or_default().with(kind, action);
        if old == Some(updated) { return true; }
        roster.users[index].segment_actions = Some(updated);
        if persist(roster) { true } else {
            roster.users[index].segment_actions = old;
            false
        }
    })
}

fn read_program_options<'de,D:serde::Deserializer<'de>>(d:D)->Result<Option<[super::livetv::program_preferences::Options;6]>,D::Error>{
    let value=serde_json::Value::deserialize(d)?;Ok(serde_json::from_value(value).ok())
}
pub(crate) fn current_program_options(section:super::livetv::ProgramSection)->super::livetv::program_preferences::Options{
    let roster=ROSTER.lock().unwrap_or_else(|error|error.into_inner());
    roster.current().and_then(|user|user.live_program_options).map_or_else(Default::default,|sort|sort[section as usize])
}
pub(crate) fn set_program_options(server:&str,user_id:&str,section:super::livetv::ProgramSection,options:super::livetv::program_preferences::Options)->bool{
    with_roster(|roster|{
        let Some(index)=roster.active else{return false};let Some(user)=roster.users.get(index)else{return false};
        if user.server!=server||user.user_id!=user_id{return false;}
        let old=user.live_program_options;let mut next=old.unwrap_or_default();next[section as usize]=options;
        if old==Some(next){return true;}roster.users[index].live_program_options=Some(next);
        if persist(roster){true}else{roster.users[index].live_program_options=old;false}
    })
}

fn read_live_guide<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<super::livetv::guide_options::Settings>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).ok())
}

pub(crate) fn current_live_guide() -> super::livetv::guide_options::Settings {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().and_then(|user| user.live_guide).unwrap_or_default()
}

pub(crate) fn set_live_guide(server: &str, user_id: &str, settings: super::livetv::guide_options::Settings) -> bool {
    with_roster(|roster| {
        let Some(index) = roster.active else { return false; };
        let Some(user) = roster.users.get(index) else { return false; };
        if user.server != server || user.user_id != user_id { return false; }
        let old = user.live_guide;
        if old == Some(settings) { return true; }
        roster.users[index].live_guide = Some(settings);
        if persist(roster) { true } else {
            roster.users[index].live_guide = old;
            false
        }
    })
}

fn read_next_up<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<super::home_preferences::NextUp>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value::<super::home_preferences::NextUp>(value).ok()
        .filter(|value| value.days <= super::home_preferences::NextUp::MAX_DAYS))
}

fn read_optional_bool<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<bool>, D::Error> {
    Ok(serde_json::Value::deserialize(deserializer)?.as_bool())
}

pub(crate) fn next_video_overlay(server: &str, token: &str) -> Option<bool> {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().filter(|user| user.server == server && !token.is_empty() && user.token == token)
        .and_then(|user| user.next_video_overlay)
}


pub(crate) fn episode_home_images(server: &str, token: &str) -> bool {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().filter(|user| user.server == server && !token.is_empty() && user.token == token)
        .and_then(|user| user.episode_home_images).unwrap_or(false)
}

pub(crate) fn current_episode_home_images() -> bool {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().and_then(|user| user.episode_home_images).unwrap_or(false)
}

fn read_library_page_size<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u16>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value::<u16>(value).ok().filter(|size| *size <= super::preferences::DisplayPreferences::MAX_PAGE_SIZE))
}

fn read_screensaver<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<super::preferences::ScreensaverPreferences>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value::<super::preferences::ScreensaverPreferences>(value).ok().filter(|prefs| prefs.valid()))
}

fn read_artwork<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<super::preferences::ArtworkPreferences>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).ok())
}

fn read_theme<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<super::preferences::DisplayTheme>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).ok())
}

fn read_theme_media<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<super::preferences::ThemeMediaPreferences>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).ok())
}

fn display_preferences(user: &Stored) -> super::preferences::DisplayPreferences {
    super::preferences::DisplayPreferences {
        date_locale: user.date_locale,
        detail_backdrops: user.detail_backdrops.unwrap_or(false),
        next_up: user.next_up.unwrap_or_default(),
        episode_home_images: user.episode_home_images.unwrap_or(false),
        library_page_size: user.library_page_size.unwrap_or(super::preferences::DisplayPreferences::DEFAULT_PAGE_SIZE),
        screensaver: user.screensaver.unwrap_or_default(),
        artwork: user.artwork.unwrap_or_default(),
        theme: user.theme.unwrap_or_default(),
        theme_media: user.theme_media.unwrap_or_default(),
    }
}

pub(crate) fn current_display_preferences() -> super::preferences::DisplayPreferences {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().map_or_else(Default::default, display_preferences)
}

pub(crate) fn set_display_preferences(server: &str, user_id: &str, choices: super::preferences::DisplayPreferences) -> bool {
    if choices.next_up.days > super::home_preferences::NextUp::MAX_DAYS || choices.library_page_size > super::preferences::DisplayPreferences::MAX_PAGE_SIZE || !choices.screensaver.valid() { return false; }
    with_roster(|roster| {
        let Some(index) = roster.active else { return false; };
        let Some(user) = roster.users.get_mut(index) else { return false; };
        if user.server != server || user.user_id != user_id { return false; }
        if display_preferences(user) == choices { return true; }
        let old = (user.date_locale, user.detail_backdrops, user.next_up, user.episode_home_images, user.library_page_size, user.screensaver, user.artwork, user.theme, user.theme_media);
        user.date_locale = choices.date_locale;
        user.detail_backdrops = Some(choices.detail_backdrops);
        user.next_up = Some(choices.next_up);
        user.episode_home_images = Some(choices.episode_home_images);
        user.library_page_size = Some(choices.library_page_size);
        user.screensaver = Some(choices.screensaver);
        user.artwork = Some(choices.artwork);
        user.theme = Some(choices.theme);
        user.theme_media = Some(choices.theme_media);
        if persist(roster) { true } else {
            let user = &mut roster.users[index];
            (user.date_locale, user.detail_backdrops, user.next_up, user.episode_home_images, user.library_page_size, user.screensaver, user.artwork, user.theme, user.theme_media) = old;
            false
        }
    })
}

pub(crate) fn current_detail_backdrops() -> bool {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().and_then(|user| user.detail_backdrops).unwrap_or(false)
}

pub(crate) fn next_up(server: &str, token: &str) -> super::home_preferences::NextUp {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().filter(|user| user.server == server && !token.is_empty() && user.token == token)
        .and_then(|user| user.next_up).unwrap_or_default()
}

pub(crate) fn current_next_up() -> super::home_preferences::NextUp {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().and_then(|user| user.next_up).unwrap_or_default()
}

pub(crate) fn current_date_locale() -> nj_platform::i18n::DateLocale {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().map_or_else(Default::default, |user| user.date_locale)
}

pub(crate) fn set_date_locale(server: &str, user_id: &str, choice: nj_platform::i18n::DateLocale) -> bool {
    with_roster(|roster| {
        let Some(index) = roster.active else { return false; };
        let Some(user) = roster.users.get(index) else { return false; };
        if user.server != server || user.user_id != user_id { return false; }
        let old = user.date_locale;
        if old == choice { return true; }
        roster.users[index].date_locale = choice;
        if persist(roster) { true } else {
            roster.users[index].date_locale = old;
            false
        }
    })
}

pub(crate) fn active_skip_lengths() -> Option<super::video_preferences::SkipLengths> {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().map(|user| user.playback_skip_lengths.unwrap_or_default())
}

pub(crate) fn current_skip_lengths() -> super::video_preferences::SkipLengths {
    active_skip_lengths().unwrap_or_default()
}

pub(crate) fn set_skip_length(server: &str, user_id: &str, direction: super::video_preferences::SkipDirection,
    length: super::video_preferences::SkipLength) -> bool {
    with_roster(|roster| {
        let Some(index) = roster.active else { return false };
        let Some(user) = roster.users.get(index) else { return false };
        if user.server != server || user.user_id != user_id { return false; }
        let old = user.playback_skip_lengths;
        let updated = old.unwrap_or_default().with(direction, length);
        if old.unwrap_or_default() == updated { return true; }
        roster.users[index].playback_skip_lengths = Some(updated);
        if persist(roster) { true } else {
            roster.users[index].playback_skip_lengths = old;
            false
        }
    })
}

/// Stock Live TV uses one landing screen per signed viewer, not a library GUID.
pub(crate) fn current_live_tv_landing() -> Option<super::home_preferences::Landing> {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().and_then(|user| user.live_tv_landing)
}

pub(crate) fn set_live_tv_landing(server: &str, user_id: &str, choice: Option<super::home_preferences::Landing>) -> bool {
    if choice.is_some_and(|choice| !super::home_preferences::LandingKind::LiveTv.options().contains(&choice)) { return false; }
    with_roster(|roster| {
        let Some(index) = roster.active else { return false; };
        let Some(user) = roster.users.get(index) else { return false; };
        if user.server != server || user.user_id != user_id { return false; }
        let old = user.live_tv_landing;
        if old == choice { return true; }
        roster.users[index].live_tv_landing = choice;
        if persist(roster) { true } else {
            roster.users[index].live_tv_landing = old;
            false
        }
    })
}

pub(crate) fn current_library_landing(library: &str) -> Option<super::home_preferences::Landing> {
    let key = super::ids::normalize(library);
    with_roster(|roster| roster.current().and_then(|user| user.library_landing.iter()
        .find(|entry| super::ids::normalize(&entry.library) == key).map(|entry| entry.choice)))
}

pub(crate) fn set_library_landing(server: &str, user_id: &str, library: &str, choice: Option<super::home_preferences::Landing>) -> bool {
    let key = super::ids::normalize(library);
    with_roster(|roster| {
        let Some(index) = roster.users.iter().position(|user| user.server == server
            && super::ids::normalize(&user.user_id) == super::ids::normalize(user_id)) else { return false; };
        let Some(user) = roster.current() else { return false; };
        if !user.same_user(&roster.users[index]) { return false; }
        let old = roster.users[index].library_landing.clone();
        let previous = old.iter().find(|entry| super::ids::normalize(&entry.library) == key).map(|entry| entry.choice);
        if previous == choice { return true; }
        let mut next = old.clone();
        next.retain(|entry| super::ids::normalize(&entry.library) != key);
        if let Some(choice) = choice { next.push(LibraryLanding { library: key.clone(), choice }); }
        if next == old { return true; }
        roster.users[index].library_landing = next;
        if persist(roster) { true } else {
            roster.users[index].library_landing = old;
            false
        }
    })
}

pub(crate) fn current_home_orientation() -> Option<super::home_preferences::Orientation> {
    with_roster(|roster| roster.current().and_then(|user| user.home_orientation))
}

pub(crate) fn set_home_orientation(server: &str, user_id: &str, orientation: super::home_preferences::Orientation) -> bool {
    with_roster(|roster| {
        let Some(index) = roster.users.iter().position(|user| user.server == server
            && super::ids::normalize(&user.user_id) == super::ids::normalize(user_id)) else { return false; };
        let Some(user) = roster.current() else { return false; };
        if !user.same_user(&roster.users[index]) { return false; }
        let old = roster.users[index].home_orientation;
        if old == Some(orientation) { return true; }
        roster.users[index].home_orientation = Some(orientation);
        if persist(roster) { true } else {
            roster.users[index].home_orientation = old;
            false
        }
    })
}

/// The explicit Home layout of the current sign-in, with older accounts using stock defaults.
pub(crate) fn current_home_layout() -> Option<super::home_preferences::Layout> {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().and_then(|user| user.home_layout.clone())
}

/// Only the captured signed Home owner may request its optional Active Recordings shelf.
pub(crate) fn home_active_recordings(server: &str, token: &str) -> bool {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().filter(|user| user.server == server && !token.is_empty() && user.token == token)
        .and_then(|user| user.home_layout.as_ref())
        .is_some_and(|layout| layout.0.contains(&super::home_preferences::Section::ActiveRecordings))
}

/// The storage worker calls this with the account captured by the picker. Publish the layout
/// only after the account's existing private roster persistence accepts it.
pub(crate) fn set_home_section(server: &str, user_id: &str, slot: usize,
    section: super::home_preferences::Section) -> bool {
    with_roster(|roster| {
        let Some(index) = roster.active else { return false };
        let Some(user) = roster.users.get(index) else { return false };
        if user.server != server || user.user_id != user_id { return false; }
        let old = user.home_layout.clone();
        let mut layout = old.clone().unwrap_or_default();
        let Some(choice) = layout.0.get_mut(slot) else { return false; };
        if *choice == section { return true; }
        *choice = section;
        roster.users[index].home_layout = Some(layout);
        if persist(roster) { true } else {
            roster.users[index].home_layout = old;
            false
        }
    })
}

/// The Playback form reads the five independent account-local choices under one roster lock.
pub(crate) fn current_account_playback_preferences() -> super::video_preferences::AccountPlaybackDraft {
    let roster = ROSTER.lock().unwrap_or_else(|error| error.into_inner());
    roster.current().map_or_else(Default::default, |user| super::video_preferences::AccountPlaybackDraft {
        channels: user.video_audio_channels.unwrap_or_default(),
        skips: user.playback_skip_lengths.unwrap_or_default(),
        bitrates: user.video_bitrates.unwrap_or_default(),
        segments: user.segment_actions.unwrap_or_default(),
        next_overlay: user.next_video_overlay,
    })
}

pub(crate) fn set_account_playback_preferences(server: &str, user_id: &str, choices: super::video_preferences::AccountPlaybackDraft) -> bool {
    with_roster(|roster| {
        let Some(index) = roster.active else { return false; };
        let Some(user) = roster.users.get_mut(index) else { return false; };
        if user.server != server || user.user_id != user_id { return false; }
        let old = (user.video_audio_channels, user.playback_skip_lengths, user.video_bitrates, user.segment_actions, user.next_video_overlay);
        let next = (Some(choices.channels), Some(choices.skips), Some(choices.bitrates), Some(choices.segments), choices.next_overlay);
        if old == next { return true; }
        (user.video_audio_channels, user.playback_skip_lengths, user.video_bitrates, user.segment_actions, user.next_video_overlay) = next;
        if persist(roster) { true } else {
            let user = &mut roster.users[index];
            (user.video_audio_channels, user.playback_skip_lengths, user.video_bitrates, user.segment_actions, user.next_video_overlay) = old;
            false
        }
    })
}

/// Publish all local Home choices in one roster write. The old values remain authoritative if
/// persistence fails, and only the currently active signed account can be changed.
pub(crate) fn set_home_preferences(server: &str, user_id: &str,
    layout: super::home_preferences::Layout, orientation: Option<super::home_preferences::Orientation>,
    landings: Vec<(String, Option<super::home_preferences::Landing>)>,
    live_tv: Option<Option<super::home_preferences::Landing>>) -> bool {
    with_roster(|roster| {
        let Some(index) = roster.active else { return false; };
        let Some(user) = roster.users.get_mut(index) else { return false; };
        if user.server != server || user.user_id != user_id { return false; }
        let previous = (user.home_layout.clone(), user.home_orientation, user.library_landing.clone(), user.live_tv_landing);
        user.home_layout = Some(layout);
        user.home_orientation = orientation;
        for (id, choice) in landings {
            let key = super::ids::normalize(&id);
            user.library_landing.retain(|entry| super::ids::normalize(&entry.library) != key);
            if let Some(choice) = choice { user.library_landing.push(LibraryLanding { library: key, choice }); }
        }
        if let Some(choice) = live_tv { user.live_tv_landing = choice; }
        if (user.home_layout.clone(), user.home_orientation, user.library_landing.clone(), user.live_tv_landing) == previous { return true; }
        if persist(roster) { true } else {
            let user = &mut roster.users[index];
            (user.home_layout, user.home_orientation, user.library_landing, user.live_tv_landing) = previous;
            false
        }
    })
}

/// Stop keeping the user `user_id` on `server`. Memory only; [`persist`] writes the result.
pub fn forget_user(server: &str, user_id: &str) -> bool {
    with_roster(|r| r.forget(server, user_id))
}

/// Every user kept, most recently signed in first, and which one is active.
pub fn roster() -> Roster {
    with_roster(|r| r.clone())
}

/// Prefer the identity already attached to a saved Jellyfin token. A cleared or inaccessible
/// generic session cache cannot supply one, so keep a process-local fallback until sign-in stores it.
pub(crate) fn install_id(fallback: &str) -> String {
    let roster = roster();
    let saved = roster.current().filter(|user| !user.install_id.is_empty())
        .or_else(|| roster.users.iter().find(|user| !user.install_id.is_empty()));
    if let Some(user) = saved { return user.install_id.clone(); }
    if !fallback.is_empty() { return fallback.to_owned(); }
    static FALLBACK: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    FALLBACK.get_or_init(crate::catalog::session::new_client_id).clone()
}

/// The sign-in this process is running on, if it is a Jellyfin one.
pub fn current() -> Option<Stored> {
    with_roster(|r| r.current().cloned())
}

/// The name the account chip shows while a Jellyfin sign-in is live.
pub fn signed_in_name() -> Option<String> {
    current().map(|s| if s.user_name.is_empty() { s.server_name } else { s.user_name })
}

fn candidates() -> Vec<PathBuf> {
    nj_base::paths::jellyfin_candidates()
}

/// Read the kept roster — the one `session` (the record boot just loaded) carries, else the first
/// file candidate holding a usable one — and make it the live one. Answers the active user.
pub fn load(session: &Session) -> Option<Stored> {
    let mut roster = from_session(session).or_else(|| load_from(&candidates())).unwrap_or_default();
    // Legacy records contain only the per-user DeviceId suffix. Bind them once to the
    // installation identity available at boot, so subsequent cache clears cannot change it.
    if roster.users.iter().any(|user| user.install_id.is_empty()) {
        let id = roster.users.iter().find(|user| !user.install_id.is_empty())
            .map(|user| user.install_id.clone())
            .unwrap_or_else(|| if session.client_id.is_empty() {
                crate::catalog::session::new_client_id()
            } else { session.client_id.clone() });
        for user in &mut roster.users {
            if user.install_id.is_empty() { user.install_id = id.clone(); }
        }
        let updated = roster.clone();
        let _ = nj_base::storage_worker::submit_retained(move || persist(&updated));
    }
    let active = roster.current().cloned();
    with_roster(|r| *r = roster);
    nj_platform::i18n::set_date_locale(active.as_ref().map_or_else(Default::default, |user| user.date_locale));
    active
}

/// Keep `roster` in the session record, else in the first file candidate that takes it; a roster
/// with nothing to keep, not even a recent server, removes every copy ([`erase`]). `false` when neither held it: the sign-ins still hold
/// for this run, they just will not survive a restart.
pub fn persist(roster: &Roster) -> bool {
    let Some(value) = roster.to_value() else {
        erase();
        return true;
    };
    let in_record = crate::catalog::session::set_jellyfin_sign_in(Some(value.clone()));
    let ok = if in_record {
        // A file copy left behind would be one more token at rest, and stale at the next sign-in.
        forget_at(&candidates());
        true
    } else {
        nj_base::eventlog::log("jf: the session record did not take the sign-in — trying its own file");
        save_to(&candidates(), &value)
    };
    if !ok {
        nj_base::eventlog::log("jf: the sign-in could not be saved — it lasts until the app closes");
    }
    ok
}

/// Remove every stored copy.
pub fn erase() {
    let _ = crate::catalog::session::set_jellyfin_sign_in(None);
    forget_at(&candidates());
}

fn from_session(session: &Session) -> Option<Roster> {
    Roster::from_value(crate::catalog::session::jellyfin_sign_in(session)?)
}

fn load_from(paths: &[PathBuf]) -> Option<Roster> {
    paths.iter().find_map(|p| {
        let bytes = std::fs::read(p).ok()?;
        Roster::from_value(&serde_json::from_slice::<serde_json::Value>(&bytes).ok()?)
    })
}

fn save_to(paths: &[PathBuf], value: &serde_json::Value) -> bool {
    let Ok(json) = serde_json::to_vec_pretty(value) else { return false };
    for (i, p) in paths.iter().enumerate() {
        if crate::catalog::session::write_atomic(p, &json).is_ok() {
            // A copy left at a better candidate would win the next `load` over this one.
            forget_at(&paths[..i]);
            return true;
        }
    }
    false
}

fn forget_at(paths: &[PathBuf]) {
    for p in paths {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed_in() -> SignedIn {
        SignedIn {
            token: "tok".into(),
            user_id: "u1".into(),
            user_name: "Cursor".into(),
            server_id: "AB-CD".into(),
            server_name: "Home".into(),
            server_version: "12.0.0".into(),
            device_user: "cursor".into(),
            install_id: "fixture-install".into(),
            image_tag: String::new(),
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nj-store-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Issue #52: a server mounted under a path is stored with it and comes back with it, and
    /// its *Recent* row names it the same way.
    #[test]
    fn a_saved_sign_in_keeps_the_servers_mount() {
        let origin = Origin::parse_server("https://aio.example.com:443/jellyfin").unwrap();
        let s = Stored::new(&origin, &signed_in());
        assert_eq!(s.server, "https://aio.example.com:443/jellyfin");
        let back: Stored = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
        assert_eq!(back.origin(), Some(origin.clone()));
        assert_eq!(RecentServer::of(&back).origin(), Some(origin));
    }

    #[test]
    fn saved_jellyfin_identity_survives_an_empty_generic_session_cache() {
        let _g = nj_base::testlock::serial();
        forget_everything();
        let fallback = install_id("");
        assert!(!fallback.is_empty());
        assert_eq!(install_id(""), fallback);
        let origin = Origin::parse("https://fixture.example:443").unwrap();
        let user = Stored::new(&origin, &signed_in());
        remember(user.clone());
        assert_eq!(install_id(""), "fixture-install");
        assert_eq!(install_id("different-generic-id"), "fixture-install");
        let record = roster().to_value().unwrap();
        let restored = Roster::from_value(&record).unwrap();
        assert_eq!(restored.current().unwrap().install_id, user.install_id);
        forget_everything();
    }

    #[test]
    fn a_saved_sign_in_reads_back_whole_and_private() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp_dir("roundtrip");
        let origin = Origin::parse("http://10.0.0.2:8096").unwrap();
        let s = Stored::new(&origin, &signed_in());
        let paths = [d.join("jellyfin.json")];
        let mut roster = Roster::default();
        roster.remember(s.clone());
        assert!(save_to(&paths, &roster.to_value().unwrap()));
        let back = load_from(&paths).unwrap();
        assert_eq!(back, roster);
        let back = back.current().unwrap().clone();
        assert_eq!(back, s);
        assert_eq!(back.origin().unwrap().base(), "http://10.0.0.2:8096");
        assert_eq!(back.seat().server_id, "abcd");
        let mode = std::fs::metadata(&paths[0]).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "a token at rest is private");
        forget_at(&paths);
        assert!(load_from(&paths).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_save_skips_a_candidate_it_cannot_write_and_replaces_the_stale_copy() {
        let d = temp_dir("fallback");
        let origin = Origin::parse("https://jf.example:443").unwrap();
        let stale = Stored { token: "old".into(), ..Stored::new(&origin, &signed_in()) };
        let first = d.join("first.json");
        std::fs::write(&first, serde_json::to_vec(&stale).unwrap()).unwrap();
        let paths = [d.join("missing-dir").join("x.json"), first.clone(), d.join("second.json")];
        let mut fresh = Roster::default();
        fresh.remember(Stored::new(&origin, &signed_in()));
        assert!(save_to(&paths, &fresh.to_value().unwrap()));
        assert_eq!(load_from(&paths).unwrap().current().unwrap().token, "tok");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_sign_in_kept_in_the_session_record_survives_a_reload_and_goes_with_erase() {
        use crate::catalog::session;
        let _g = nj_base::testlock::serial();
        let t = session::TempSession::new("jf-store");
        let s = Stored::new(&Origin::parse("http://10.0.0.2:8096").unwrap(), &signed_in());
        assert!(session::set_jellyfin_sign_in(Some(serde_json::to_value(&s).unwrap())));
        let on_disk: serde_json::Value = serde_json::from_slice(&std::fs::read(t.path()).unwrap()).unwrap();
        assert_eq!(on_disk["client_id"], "cid-test", "the rest of the record is kept");
        assert_eq!(on_disk["jellyfin"]["token"], "tok");
        assert_eq!(from_session(&session::load()).and_then(|r| r.current().cloned()), Some(s.clone()));
        assert!(session::set_jellyfin_sign_in(Some(serde_json::to_value(&s).unwrap())),
            "the same sign-in again is already held");
        assert!(session::set_jellyfin_sign_in(None));
        assert!(from_session(&session::load()).is_none());
        let on_disk: serde_json::Value = serde_json::from_slice(&std::fs::read(t.path()).unwrap()).unwrap();
        assert!(on_disk.get("jellyfin").is_none());
    }

    #[test]
    fn a_record_with_nothing_readable_does_not_take_a_sign_in() {
        use crate::catalog::session;
        let _g = nj_base::testlock::serial();
        let _t = session::TempSession::new("jf-store-empty");
        session::save(&session::Session::default());
        let s = Stored::new(&Origin::parse("http://10.0.0.2:8096").unwrap(), &signed_in());
        assert!(!session::set_jellyfin_sign_in(Some(serde_json::to_value(&s).unwrap())),
            "without a client_id the record may be a session that failed to read");
    }

    /// A user's picture tag is kept with them and updated in place, and a user without one writes
    /// no `image_tag` at all — the record an earlier build wrote, unchanged.
    #[test]
    fn a_users_picture_tag_is_kept_and_updated_in_place() {
        // Jellyfin user ids are GUIDs; the artwork path is keyed by one.
        let (a, b) = ("aaaaaaaaaaaaa000000000000000000a", "bbbbbbbbbbbbb000000000000000000b");
        let mut r = Roster::default();
        r.remember(user(a, "ta"));
        r.remember(user(b, "tb"));
        let server = r.users[0].server.clone();
        let written = r.to_value().unwrap();
        assert!(written.get("image_tag").is_none());
        assert!(written["users"].as_array().unwrap().iter().all(|u| u.get("image_tag").is_none()));

        assert!(r.set_image_tag(&server, a, "p1"));
        assert!(!r.set_image_tag(&server, a, "p1"), "the same tag again changes nothing");
        assert!(!r.set_image_tag(&server, "nobody", "p1"), "only a kept user has a picture to record");
        assert_eq!(r.active, Some(0), "recording a picture does not switch anyone");

        let back = Roster::from_value(&r.to_value().unwrap()).unwrap();
        let kept_a = back.users.iter().find(|u| u.user_id == a).unwrap();
        assert_eq!(kept_a.image_tag, "p1");
        assert_eq!(kept_a.image(), super::super::images::user_image(a, "p1"));
        assert!(!kept_a.image().is_empty());
        assert_eq!(back.users.iter().find(|u| u.user_id == b).unwrap().image(), "", "no tag, no picture");
    }

    fn user(id: &str, token: &str) -> Stored {
        Stored {
            token: token.into(),
            user_id: id.into(),
            user_name: id.to_uppercase(),
            device_user: id.into(),
            ..Stored::new(&Origin::parse("http://10.0.0.2:8096").unwrap(), &signed_in())
        }
    }

    #[test]
    fn saved_display_choices_survive_fresh_authentication_for_the_same_account() {
        use crate::jf::preferences::{ArtworkPreferences, DisplayTheme, ScreensaverMode, ScreensaverPreferences};
        let mut roster = Roster::default();
        let mut first = user("a", "one");
        first.library_page_size = Some(37);
        first.screensaver = Some(ScreensaverPreferences { mode: ScreensaverMode::Logo,
            idle_seconds: 30, interval_seconds: 7 });
        first.artwork = Some(ArtworkPreferences { fast_fade: false, blurhash: false });
        first.theme = Some(DisplayTheme::PurpleHaze);
        let expected = display_preferences(&first);
        roster.remember(first);
        roster.remember(user("b", "two"));
        assert_eq!(display_preferences(roster.current().unwrap()), Default::default());
        roster.remember(user("a", "fresh"));
        assert_eq!(display_preferences(roster.current().unwrap()), expected);
        let restored = Roster::from_value(&roster.to_value().unwrap()).unwrap();
        assert_eq!(display_preferences(restored.current().unwrap()), expected);
    }

    #[test]
    fn stock_theme_roundtrips_and_isolated_accounts_keep_their_defaults() {
        use crate::jf::preferences::DisplayTheme;
        let mut roster = Roster::default();
        let mut a = user("a", "one");
        a.theme = Some(DisplayTheme::PurpleHaze);
        roster.remember(a);
        roster.remember(user("b", "two"));
        let decoded = Roster::from_value(&roster.to_value().unwrap()).unwrap();
        assert_eq!(display_preferences(decoded.users.iter().find(|user| user.user_id == "a").unwrap()).theme, DisplayTheme::PurpleHaze);
        assert_eq!(display_preferences(decoded.users.iter().find(|user| user.user_id == "b").unwrap()).theme, DisplayTheme::Dark);
        let mut invalid = serde_json::to_value(user("c", "three")).unwrap();
        invalid["theme"] = serde_json::json!("future_theme");
        let decoded: Stored = serde_json::from_value(invalid).unwrap();
        assert_eq!(display_preferences(&decoded).theme, DisplayTheme::Dark);
    }

    #[test]
    fn music_browsing_preferences_roundtrip_by_active_account_and_library() {
        use crate::jf::music::{AlbumInitial, AlbumSort, ArtistView, BrowsePreferences};
        let server = "http://10.0.0.2:8096";
        let other_server = "http://10.0.0.3:8096";
        let first = "a".repeat(32);
        let second = "b".repeat(32);
        let mut roster = Roster::default();
        roster.remember(user("a", "one"));
        let mut prefs = BrowsePreferences::default();
        prefs.queries[0].sort = AlbumSort::Artist;
        prefs.queries[0].favorites = true;
        prefs.queries[2].initial = Some(AlbumInitial::Letter('F'));
        prefs.artist_views[0] = ArtistView::List;
        prefs.artist_views[2] = ArtistView::PosterCard;
        prefs.songs.sort = AlbumSort::SongRuntime;
        prefs.songs.descending = true;
        assert!(roster.remember_music_preferences(server, "a", &first, prefs.clone()));
        assert!(!roster.remember_music_preferences(server, "a", &first, prefs.clone()));
        assert_eq!(roster.music_preferences(server, "a", &second), BrowsePreferences::default());
        roster.remember(user("b", "two"));
        assert!(!roster.remember_music_preferences(server, "a", &first, BrowsePreferences::default()));
        assert_eq!(roster.music_preferences(server, "b", &first), BrowsePreferences::default());
        let mut b = user("a", "other");
        b.server = other_server.into();
        b.server_id = "c".repeat(32);
        roster.remember(b);
        assert_eq!(roster.music_preferences(other_server, "a", &first), BrowsePreferences::default());
        roster.remember(user("a", "fresh"));
        let value = roster.to_value().unwrap();
        let mut restored = Roster::from_value(&value).unwrap();
        assert_eq!(restored.music_preferences(server, "a", &first), prefs);
        // A second mounted category need only write its own choices, so a stale snapshot of
        // another category cannot replace the options just stored by a different screen.
        assert!(restored.update_music_preferences(server, "a", &first, super::super::music::Category::AlbumArtists,
            super::super::music::AlbumQuery::default(), ArtistView::List));
        prefs.artist_views[1] = ArtistView::List;
        assert_eq!(restored.music_preferences(server, "a", &first), prefs);
        assert!(restored.remember_music_preferences(server, "a", &first, BrowsePreferences::default()));
        assert_eq!(restored.music_preferences(server, "a", &first), BrowsePreferences::default());
    }

    #[test]
    fn video_browse_preferences_are_per_account_library_and_tab() {
        use super::super::video_library::{BrowsePreferences, Facet, Sort, Tab, ViewMode};
        let mut roster = Roster::default();
        let mut first = user("first", "old-token");
        let library = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned();
        let mut preferences = BrowsePreferences { view: ViewMode::ThumbCard, sort: Sort::DatePlayed,
            descending: true, ..Default::default() };
        preferences.filters.facets.toggle(Facet::Genre, "Drama");
        first.video_browse = vec![VideoBrowse { library: library.clone(), tab: Tab::Items, preferences },
            VideoBrowse { library: library.clone(), tab: Tab::Episodes, preferences: BrowsePreferences { view: ViewMode::List, ..Default::default() } }];
        let saved = first.video_browse.clone();
        roster.remember(first);
        roster.remember(user("second", "second-token"));
        assert!(roster.current().unwrap().video_browse.is_empty());
        roster.remember(user("first", "new-token"));
        assert_eq!(roster.current().unwrap().video_browse, saved);
        let mut value = serde_json::to_value(roster.current().unwrap()).unwrap();
        let restored: Stored = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(restored.video_browse, saved);
        value["video_browse"].as_array_mut().unwrap().push(serde_json::json!({"library":library,"tab":"items","preferences":{}}));
        let restored: Stored = serde_json::from_value(value).unwrap();
        assert_eq!(restored.video_browse.len(), 1);
        assert_eq!(restored.video_browse[0].tab, Tab::Episodes);
    }

    #[test]
    fn episode_home_artwork_is_independent_per_account() {
        let mut roster = Roster::default();
        let mut first = user("first", "old-token");
        first.episode_home_images = Some(true);
        roster.remember(first);
        roster.remember(user("second", "second-token"));
        assert_eq!(roster.current().unwrap().episode_home_images, None);
        roster.remember(user("first", "new-token"));
        let saved = serde_json::to_value(roster.current().unwrap()).unwrap();
        assert_eq!(serde_json::from_value::<Stored>(saved).unwrap().episode_home_images, Some(true));
    }

    #[test]
    fn next_up_preferences_are_account_scoped_and_validate_stored_limits() {
        use super::super::home_preferences::NextUp;
        let mut roster = Roster::default();
        let mut first = user("first", "old-token");
        let prefs = NextUp { days: 7, rewatch: true };
        first.next_up = Some(prefs);
        roster.remember(first);
        roster.remember(user("second", "second-token"));
        assert_eq!(roster.current().unwrap().next_up.unwrap_or_default(), NextUp::default());
        roster.remember(user("first", "new-token"));
        let mut saved = serde_json::to_value(roster.current().unwrap()).unwrap();
        assert_eq!(serde_json::from_value::<Stored>(saved.clone()).unwrap().next_up, Some(prefs));
        saved["next_up"]["days"] = serde_json::json!(1001);
        assert_eq!(serde_json::from_value::<Stored>(saved).unwrap().next_up, None);
    }

    #[test]
    fn detail_backdrops_are_independent_per_account_and_soft_on_malformed_data() {
        let mut roster = Roster::default();
        let mut first = user("first", "old-token");
        first.detail_backdrops = Some(true);
        roster.remember(first);
        roster.remember(user("second", "second-token"));
        assert_eq!(roster.current().unwrap().detail_backdrops, None);
        roster.remember(user("first", "new-token"));
        let mut saved = serde_json::to_value(roster.current().unwrap()).unwrap();
        assert_eq!(serde_json::from_value::<Stored>(saved.clone()).unwrap().detail_backdrops, Some(true));
        saved["detail_backdrops"] = serde_json::json!("bad");
        assert_eq!(serde_json::from_value::<Stored>(saved).unwrap().detail_backdrops, None);
    }

    #[test]
    fn next_video_overlay_is_independent_per_account_and_malformed_legacy_data_is_soft() {
        let mut roster = Roster::default();
        let mut first = user("first", "old-token");
        first.next_video_overlay = Some(false);
        roster.remember(first);
        roster.remember(user("second", "second-token"));
        assert_eq!(roster.current().unwrap().next_video_overlay, None);
        roster.remember(user("first", "new-token"));
        assert_eq!(roster.current().unwrap().next_video_overlay, Some(false));
        let mut value = serde_json::to_value(roster.current().unwrap()).unwrap();
        assert_eq!(serde_json::from_value::<Stored>(value.clone()).unwrap().next_video_overlay, Some(false));
        value["next_video_overlay"] = serde_json::json!("bad");
        assert_eq!(serde_json::from_value::<Stored>(value).unwrap().next_video_overlay, None);
    }

    #[test]
    fn library_landing_is_per_account_and_full_library_identity() {
        use super::super::home_preferences::Landing;
        let mut roster = Roster::default();
        let mut first = user("first", "old-token");
        first.library_landing = vec![
            LibraryLanding { library: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(), choice: Landing::Genres },
            LibraryLanding { library: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(), choice: Landing::Songs },
        ];
        let saved = first.library_landing.clone();
        roster.remember(first);
        roster.remember(user("second", "second-token"));
        assert!(roster.current().unwrap().library_landing.is_empty());
        roster.remember(user("first", "new-token"));
        assert_eq!(roster.current().unwrap().library_landing, saved);
        let value = serde_json::to_value(roster.current().unwrap()).unwrap();
        let restored: Stored = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(restored.library_landing, saved);
        let mut malformed = value;
        malformed["library_landing"] = serde_json::json!([{"library":"abc","choice":"Unknown"}]);
        assert!(serde_json::from_value::<Stored>(malformed).unwrap().library_landing.is_empty());
    }

    #[test]
    fn home_orientation_is_private_to_the_account_and_survives_reauthentication() {
        use super::super::home_preferences::Orientation;
        let mut roster = Roster::default();
        let mut first = user("first", "old-token");
        first.home_orientation = Some(Orientation::Vertical);
        roster.remember(first);
        roster.remember(user("second", "second-token"));
        assert_eq!(roster.current().unwrap().home_orientation, None);
        roster.remember(user("first", "new-token"));
        assert_eq!(roster.current().unwrap().home_orientation, Some(Orientation::Vertical));
        let value = serde_json::to_value(roster.current().unwrap()).unwrap();
        let restored: Stored = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(restored.home_orientation, Some(Orientation::Vertical));
        let mut malformed = value;
        malformed["home_orientation"] = serde_json::json!("Unknown");
        assert_eq!(serde_json::from_value::<Stored>(malformed).unwrap().home_orientation, None);
    }

    #[test]
    fn date_locale_is_private_to_the_account_and_survives_reauthentication() {
        use nj_platform::i18n::DateLocale;
        let mut roster = Roster::default();
        let mut first = user("first", "old-token");
        first.date_locale = DateLocale::from_tag("de");
        roster.remember(first);
        roster.remember(user("second", "second-token"));
        assert!(roster.current().unwrap().date_locale.is_auto());
        roster.remember(user("first", "new-token"));
        assert_eq!(roster.current().unwrap().date_locale.tag(), "de");
        let value = serde_json::to_value(roster.current().unwrap()).unwrap();
        assert_eq!(serde_json::from_value::<Stored>(value.clone()).unwrap().date_locale.tag(), "de");
        let mut malformed = value;
        malformed["date_locale"] = serde_json::json!({"bad":"value"});
        assert!(serde_json::from_value::<Stored>(malformed).unwrap().date_locale.is_auto());
    }

    #[test]
    fn home_layout_is_private_to_the_account_and_survives_reauthentication() {
        use super::super::home_preferences::{Layout, Section};
        let mut roster = Roster::default();
        let mut first = user("first", "old-token");
        let mut layout = Layout::default();
        layout.0[0] = Section::RecentlyAdded;
        first.home_layout = Some(layout.clone());
        roster.remember(first);
        roster.remember(user("second", "second-token"));
        assert_eq!(roster.current().unwrap().home_layout, None);
        roster.remember(user("first", "new-token"));
        assert_eq!(roster.current().unwrap().home_layout, Some(layout.clone()));
        let value = serde_json::to_value(roster.current().unwrap()).unwrap();
        let restored: Stored = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(restored.home_layout, Some(layout));
        let mut malformed = value;
        malformed["home_layout"] = serde_json::json!(["invalid"]);
        assert_eq!(serde_json::from_value::<Stored>(malformed).unwrap().home_layout, None);
    }

    #[test]
    fn invalid_optional_music_preferences_do_not_discard_the_account() {
        let mut value = serde_json::to_value(user("a", "one")).unwrap();
        value["music_browse"] = serde_json::json!([
            {"library":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","preferences":{"artist_views":["Poster", "Poster", "Future"]}},
            {"library":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","preferences":{"artist_views":["Poster", "List", "PosterCard"]}}
        ]);
        let restored: Stored = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(restored.token, "one");
        assert_eq!(restored.music_browse.len(), 1);
        value["music_browse"] = serde_json::json!("bad optional field");
        let restored: Stored = serde_json::from_value(value).unwrap();
        assert!(restored.music_browse.is_empty());
        assert_eq!(restored.user_id, "a");
    }

    #[test]
    fn deck_removals_are_per_user_capped_and_survive_a_fresh_sign_in() {
        let server = "http://10.0.0.2:8096";
        let mut r = Roster::default();
        r.remember(user("a", "t1"));
        r.remember(user("b", "t2"));
        let hide = |k: &str| DeckHide { key: k.into(), seen: "2026-11-24T00:00:00Z".into() };
        assert!(r.hide_on_deck(server, "a", hide("s1")));
        assert!(r.hide_on_deck(server, "a", hide("s1")), "the same key again replaces it");
        assert!(!r.hide_on_deck(server, "nobody", hide("s1")));
        assert_eq!(r.user_mut(server, "a").unwrap().deck_hidden.len(), 1);
        assert!(r.user_mut(server, "b").unwrap().deck_hidden.is_empty(), "another user's deck is untouched");
        for i in 0..40 {
            r.hide_on_deck(server, "a", hide(&format!("k{i}")));
        }
        let kept = &r.user_mut(server, "a").unwrap().deck_hidden;
        assert_eq!(kept.len(), MAX_DECK_HIDDEN);
        assert_eq!(kept.last().unwrap().key, "k39", "the oldest go first");
        r.remember(user("a", "fresh-token"));
        assert_eq!(r.user_mut(server, "a").unwrap().deck_hidden.len(), MAX_DECK_HIDDEN, "a new token keeps the removals");
        assert!(r.unhide_on_deck(server, "a", "k39"));
        assert!(!r.unhide_on_deck(server, "a", "k39"));
        let v = serde_json::to_value(user("c", "t")).unwrap();
        assert!(v.get("deck_hidden").is_none(), "an empty list is not written, so older builds read the same record");
    }

    /// A record an earlier build wrote — one sign-in, no `users` — is a roster of one, active.
    #[test]
    fn a_version_one_record_is_a_roster_of_one() {
        let v1 = serde_json::json!({"version":1,"server":"http://10.0.0.2:8096","token":"tok","user_id":"u1",
            "user_name":"Cursor","server_id":"AB-CD","server_name":"Home","server_version":"12.0.0","device_user":"cursor"});
        let r = Roster::from_value(&v1).unwrap();
        assert_eq!(r.users.len(), 1);
        assert_eq!(r.current().unwrap().token, "tok");
    }

    /// The record keeps the ACTIVE user's sign-in where a version-1 reader looks, so going back to
    /// an older build keeps that user signed in instead of signing everyone out.
    #[test]
    fn an_older_build_reading_the_record_finds_the_active_user() {
        let mut r = Roster::default();
        r.remember(user("alex", "t-alex"));
        r.remember(user("sam", "t-sam"));
        assert!(r.activate("http://10.0.0.2:8096", "alex"));
        let value = r.to_value().unwrap();
        let as_v1: Stored = serde_json::from_value(value.clone()).unwrap();
        assert_eq!((as_v1.user_id.as_str(), as_v1.token.as_str()), ("alex", "t-alex"));
        assert!(as_v1.usable());
        assert_eq!(Roster::from_value(&value).unwrap(), r, "and this build reads the whole roster back");
    }

    /// Signing a user in again refreshes their token in place and brings them to the front; a
    /// different user joins the list; past the limit the oldest one goes.
    #[test]
    fn remembering_replaces_the_same_user_and_keeps_the_others() {
        let mut r = Roster::default();
        r.remember(user("alex", "t1"));
        r.remember(user("sam", "t2"));
        r.remember(user("alex", "t3"));
        let order: Vec<(&str, &str)> = r.users.iter().map(|u| (u.user_id.as_str(), u.token.as_str())).collect();
        assert_eq!(order, [("alex", "t3"), ("sam", "t2")]);
        assert_eq!(r.current().unwrap().user_id, "alex");
        for i in 0..MAX_USERS + 3 {
            r.remember(user(&format!("u{i}"), "t"));
        }
        assert_eq!(r.users.len(), MAX_USERS);
        assert!(r.users.iter().all(|u| u.user_id != "sam"), "the user signed in longest ago went");
    }

    #[test]
    fn background_theme_media_is_private_and_survives_reauthentication() {
        use super::super::preferences::ThemeMediaPreferences;
        let mut roster = Roster::default();
        let mut alex = user("alex", "first");
        assert_eq!(display_preferences(&alex).theme_media, ThemeMediaPreferences::default());
        let enabled = ThemeMediaPreferences { songs: true, videos: false };
        alex.theme_media = Some(enabled);
        roster.remember(alex);
        roster.remember(user("sam", "second"));
        assert_eq!(display_preferences(roster.current().unwrap()).theme_media, ThemeMediaPreferences::default());
        roster.remember(user("alex", "fresh"));
        let restored = Roster::from_value(&roster.to_value().unwrap()).unwrap();
        assert_eq!(display_preferences(restored.current().unwrap()).theme_media, enabled);
    }

    /// Switching makes another kept user active; forgetting the active one leaves nobody active
    /// and the rest kept; an unknown user changes nothing.
    #[test]
    fn activating_and_forgetting_move_the_active_user() {
        let mut r = Roster::default();
        r.remember(user("alex", "ta"));
        r.remember(user("sam", "ts"));
        assert!(r.activate("http://10.0.0.2:8096", "alex"));
        assert_eq!(r.current().unwrap().user_id, "alex");
        assert!(!r.activate("http://10.0.0.2:8096", "nobody"));
        assert!(!r.activate("http://10.9.9.9:8096", "sam"), "another server's user is not this one");
        assert!(r.forget("http://10.0.0.2:8096", "alex"));
        assert!(r.current().is_none());
        assert_eq!(r.users.len(), 1);
        assert!(r.activate("http://10.0.0.2:8096", "sam"));
        assert!(r.forget("http://10.0.0.2:8096", "sam"));
        let value = r.to_value().unwrap();
        assert!(value.get("users").is_none() && value.get("token").is_none(), "no user is kept: {value}");
        assert_eq!(value["recent_server"]["server"], "http://10.0.0.2:8096", "only the server is");
        assert!(Roster::default().to_value().is_none(), "an empty roster keeps nothing");
    }

    /// A kept user with no token is not anyone, in either version of the record.
    #[test]
    fn a_roster_drops_users_without_a_token() {
        let value = serde_json::json!({"version":2,"server":"http://10.0.0.2:8096","token":"ta","user_id":"alex",
            "users":[{"server":"http://10.0.0.2:8096","token":"ta","user_id":"alex"},
                     {"server":"http://10.0.0.2:8096","token":"","user_id":"sam"}]});
        let r = Roster::from_value(&value).unwrap();
        assert_eq!(r.users.len(), 1);
        assert_eq!(r.current().unwrap().user_id, "alex");
    }

    /// The live roster: a sign-in is kept beside the others, `set_live(None)` (today's sign-out)
    /// still forgets every user — but not the server, which only `forget_everything` drops.
    #[test]
    fn the_live_roster_keeps_every_sign_in_until_a_sign_out() {
        let _g = nj_base::testlock::serial();
        forget_everything();
        assert!(recent_server().is_none());
        set_live(Some(user("alex", "ta")));
        remember(user("sam", "ts"));
        assert_eq!(current().unwrap().user_id, "sam");
        assert_eq!(roster().users.len(), 2);
        assert!(activate("http://10.0.0.2:8096", "alex"));
        assert_eq!(current().unwrap().user_id, "alex");
        assert!(forget_user("http://10.0.0.2:8096", "sam"));
        assert_eq!(roster().users.len(), 1);
        set_live(None);
        assert!(current().is_none() && roster().users.is_empty());
        assert_eq!(recent_server().unwrap().server, "http://10.0.0.2:8096");
        forget_everything();
        assert!(recent_server().is_none());
    }

    /// After everyone signs out the record keeps the server and nothing that signs anyone in: no
    /// token, no user, and no top-level field an older build would read as a sign-in.
    #[test]
    fn signing_everyone_out_keeps_only_the_server() {
        let mut r = Roster::default();
        r.remember(user("alex", "ta"));
        r.remember(user("sam", "ts"));
        r.sign_out_all();
        let value = r.to_value().unwrap();
        let text = value.to_string();
        assert!(!text.contains("\"ta\"") && !text.contains("\"ts\"") && !text.contains("alex"), "{text}");
        assert!(serde_json::from_value::<Stored>(value.clone()).is_err(), "an older build sees no sign-in");
        let back = Roster::from_value(&value).unwrap();
        assert!(back.users.is_empty() && back.current().is_none());
        assert_eq!(back.recent, Some(RecentServer {
            server: "http://10.0.0.2:8096".into(), server_id: "AB-CD".into(), server_name: "Home".into() }));
    }

    /// The answers about unencrypted connections are kept per (server, address), outlive every
    /// sign-out in a record with no user and no token, and go with Delete all local data.
    #[test]
    fn plaintext_answers_outlive_a_sign_out_and_go_with_everything() {
        let mut r = Roster::default();
        r.remember(user("alex", "ta"));
        r.plaintext.push(PlaintextAllow { server_id: "abcd".into(), server: "http://10.0.0.2:8096".into(),
            server_name: "Home".into(), allowed: true });
        r.sign_out_all();
        let value = r.to_value().unwrap();
        assert!(value.get("token").is_none() && value.get("users").is_none(), "{value}");
        let back = Roster::from_value(&value).unwrap();
        assert_eq!(back.plaintext, r.plaintext);
        let mut only = Roster::default();
        only.plaintext = r.plaintext.clone();
        assert!(Roster::from_value(&only.to_value().unwrap()).is_some(), "an answer alone is kept");

        let _g = nj_base::testlock::serial();
        forget_everything();
        let origin = Origin::parse("http://10.0.0.2:8096").unwrap();
        assert_eq!(plaintext_choice("abcd", &origin), None);
        set_plaintext("abcd", "Home", &origin, true);
        set_plaintext("abcd", "Home", &origin, false);
        assert_eq!(plaintext_choice("abcd", &origin), Some(false), "one answer per server and address");
        assert_eq!(plaintext_choice("abcd", &Origin::parse("http://10.0.0.3:8096").unwrap()), None, "another address is asked again");
        assert_eq!(plaintext_answers().len(), 1);
        forget_everything();
        assert!(plaintext_answers().is_empty());
    }

    /// A record written before `recent_server` existed still offers its server as *Recent*.
    #[test]
    fn an_earlier_record_offers_its_server_as_recent() {
        let v1 = serde_json::json!({"version":1,"server":"http://10.0.0.2:8096","token":"tok","user_id":"u1",
            "server_name":"Home"});
        let r = Roster::from_value(&v1).unwrap();
        assert_eq!(r.recent.unwrap().server_name, "Home");
    }

    /// The active Jellyfin user is the profile every per-user list is filed under: switching
    /// moves the key, signing everyone out clears it.
    #[test]
    fn each_jellyfin_user_files_history_under_their_own_key() {
        use crate::catalog::session::current_profile_key;
        let _g = nj_base::testlock::serial();
        let (alex, sam) = (user("alex", "ta"), user("sam", "ts"));
        assert_ne!(alex.profile_key(), sam.profile_key());
        set_live(Some(alex.clone()));
        assert_eq!(current_profile_key(), alex.profile_key());
        remember(sam.clone());
        assert_eq!(current_profile_key(), sam.profile_key());
        assert!(activate("http://10.0.0.2:8096", "alex"));
        assert_eq!(current_profile_key(), alex.profile_key());
        set_live(None);
        let after = current_profile_key();
        assert!(after != alex.profile_key() && after != sam.profile_key(), "nobody is active: {after}");
        forget_everything();
    }

    /// An install upgraded from one Jellyfin user kept that user's history under the empty key; it
    /// becomes the active user's, list by list, and never over a list that user already has.
    #[test]
    fn earlier_history_becomes_the_active_users_and_never_overwrites_theirs() {
        use crate::catalog::session::{adopt_unscoped_profile, HomePins, LastLibrary, RecentSearches, Session};
        let key = user("alex", "ta").profile_key();
        let s = Session {
            home_pins: vec![HomePins { user: String::new(), asked: true, ..Default::default() }],
            recent_searches: vec![
                RecentSearches { user: String::new(), terms: vec!["old".into()], ..Default::default() },
                RecentSearches { user: key.clone(), terms: vec!["mine".into()], ..Default::default() },
            ],
            last_library: vec![LastLibrary { user: "jf-someone-else".into(), ..Default::default() }],
            ..Default::default()
        };
        let next = adopt_unscoped_profile(&s, &key).expect("the pins move");
        assert_eq!(next.home_pins[0].user, key);
        assert!(next.pins_for(&key).is_some_and(|p| p.asked), "the answer moved with the pins");
        let mine: Vec<_> = next.recent_searches.iter().filter(|r| r.user == key).collect();
        assert_eq!(mine.len(), 1, "their own searches stay theirs alone");
        assert_eq!(mine[0].terms, ["mine"]);
        assert_eq!(next.last_library[0].user, "jf-someone-else");
        assert!(adopt_unscoped_profile(&next, &key).is_none(), "nothing left to move");
        assert!(adopt_unscoped_profile(&s, "").is_none());
    }

    #[test]
    fn a_file_without_a_token_or_server_is_nobody() {
        let d = temp_dir("unusable");
        let p = d.join("jellyfin.json");
        std::fs::write(&p, br#"{"server":"http://10.0.0.2:8096","token":"","user_id":"u"}"#).unwrap();
        assert!(load_from(std::slice::from_ref(&p)).is_none());
        std::fs::write(&p, br#"{"server":"","token":"t","user_id":"u"}"#).unwrap();
        assert!(load_from(std::slice::from_ref(&p)).is_none());
        std::fs::write(&p, b"not json").unwrap();
        assert!(load_from(std::slice::from_ref(&p)).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
