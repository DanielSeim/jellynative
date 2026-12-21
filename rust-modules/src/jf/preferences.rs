//! **The signed-in Jellyfin user's audio and subtitle preferences**, as Settings → Audio &
//! Subtitles reads and edits them (issue #41).
//!
//! They are account playback and Home fields of the server's `UserConfiguration`: `AudioLanguagePreference`,
//! `PlayDefaultAudioTrack`, `SubtitleLanguagePreference` and `SubtitleMode`. Playback already ranks
//! tracks against the same fields (`Jf::language_prefs`, read per play), so a save takes effect from
//! the next playback without anything cached here. They live on the server, per user, so every
//! Jellyfin client of that user shares them.
//!
//! Languages are the server's own list (`GET /Localization/Cultures`), keyed by
//! `ThreeLetterISOLanguageName` (`eng`, `fre`), which is what the server stores and what it reports
//! on a stream; this is the list and the key jellyfin-web's settings page uses.
//!
//! **A save is read-modify-write.** `POST /Users/Configuration` REPLACES the whole configuration,
//! so a save reads the current one, changes only the field asked for and sends the rest back as the
//! server gave it. If the four fields no longer match what the page showed (another client changed
//! them), the save is refused as [`PreferenceError::Stale`] and the page reloads, rather than
//! overwriting a change the person never saw.
//!
//! Blocking; runs on a worker (`app::preferences`). Every request is bound to the sign-in that was
//! active when it was captured, and the server's `/Users/Me` must name that same user before
//! anything is read or written.
use crate::http::Method;
use serde::Deserialize;
use serde_json::Value;
use std::sync::{Arc, Mutex};

/// One settings read or write at a time, so a save never interleaves with a reload.
static PREFERENCE_IO: Mutex<()> = Mutex::new(());

/// `UserConfiguration.SubtitleMode` (`SubtitlePlaybackMode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SubtitleMode {
    /// Follow the file's default and forced flags.
    #[default]
    Default,
    /// Subtitles in the preferred language when the audio is in another language.
    Smart,
    /// Subtitles in the preferred language whatever the audio.
    Always,
    /// Only tracks flagged forced.
    OnlyForced,
    /// No subtitles unless chosen during playback.
    None,
}

impl SubtitleMode {
    /// Picker order.
    pub(crate) const ALL: [Self; 5] = [Self::Default, Self::Smart, Self::Always, Self::OnlyForced, Self::None];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Smart => "Smart",
            Self::Always => "Always",
            Self::OnlyForced => "OnlyForced",
            Self::None => "None",
        }
    }

    /// The server's value; anything unknown reads as the server's own default.
    pub(crate) fn parse(s: &str) -> Self {
        Self::ALL.into_iter().find(|m| m.as_str().eq_ignore_ascii_case(s)).unwrap_or_default()
    }
}

/// A language the server offers: its stored code and the name it gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Culture {
    pub code: String,
    pub name: String,
}

/// The four fields this page edits. A language is `None` when unset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AudioPreferences {
    pub audio_language: Option<String>,
    pub play_default_audio_track: bool,
    pub remember_audio: bool,
    pub remember_subtitle: bool,
    pub auto_next_episode: bool,
    pub subtitle_language: Option<String>,
    pub subtitle_mode: SubtitleMode,
    pub hide_played_in_latest: bool,
    pub latest_items_excludes: Vec<String>,
    pub my_media_excludes: Vec<String>,
    pub ordered_views: Vec<String>,
    pub grouped_folders: Vec<String>,
    /// The server's languages, in its order. Shared by every snapshot of one load.
    pub cultures: Arc<Vec<Culture>>,
}

impl Default for AudioPreferences {
    fn default() -> Self {
        Self { audio_language: None, play_default_audio_track: false, remember_audio: false, remember_subtitle: false, auto_next_episode: false, subtitle_language: None,
            subtitle_mode: SubtitleMode::Default, hide_played_in_latest: true, latest_items_excludes: Vec::new(), my_media_excludes: Vec::new(), ordered_views: Vec::new(), grouped_folders: Vec::new(), cultures: Arc::default() }
    }
}

impl AudioPreferences {
    /// The edited fields of `config` (a `UserConfiguration` object); `cultures` is carried.
    fn read(config: &Value, cultures: Arc<Vec<Culture>>) -> Self {
        let lang = |key: &str| config.get(key).and_then(Value::as_str).map(str::trim)
            .filter(|s| !s.is_empty()).map(str::to_string);
        Self {
            audio_language: lang("AudioLanguagePreference"),
            play_default_audio_track: config.get("PlayDefaultAudioTrack").and_then(Value::as_bool).unwrap_or(true),
            remember_audio: config.get("RememberAudioSelections").and_then(Value::as_bool).unwrap_or(false),
            remember_subtitle: config.get("RememberSubtitleSelections").and_then(Value::as_bool).unwrap_or(false),
            auto_next_episode: config.get("EnableNextEpisodeAutoPlay").and_then(Value::as_bool).unwrap_or(false),
            subtitle_language: lang("SubtitleLanguagePreference"),
            subtitle_mode: SubtitleMode::parse(config.get("SubtitleMode").and_then(Value::as_str).unwrap_or("")),
            hide_played_in_latest: config.get("HidePlayedInLatest").and_then(Value::as_bool).unwrap_or(true),
            latest_items_excludes: config.get("LatestItemsExcludes").and_then(Value::as_array)
                .into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect(),
            my_media_excludes: config.get("MyMediaExcludes").and_then(Value::as_array)
                .into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect(),
            ordered_views: config.get("OrderedViews").and_then(Value::as_array)
                .into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect(),
            grouped_folders: config.get("GroupedFolders").and_then(Value::as_array)
                .into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect(),
            cultures,
        }
    }

    /// Whether the edited fields equal `other`'s (the language list is not a preference).
    fn same_fields(&self, other: &Self) -> bool {
        self.audio_language == other.audio_language
            && self.play_default_audio_track == other.play_default_audio_track
            && self.remember_audio == other.remember_audio
            && self.remember_subtitle == other.remember_subtitle
            && self.auto_next_episode == other.auto_next_episode
            && self.subtitle_language == other.subtitle_language
            && self.subtitle_mode == other.subtitle_mode
            && self.hide_played_in_latest == other.hide_played_in_latest
            && self.latest_items_excludes == other.latest_items_excludes
            && self.my_media_excludes == other.my_media_excludes
            && self.ordered_views == other.ordered_views
            && self.grouped_folders == other.grouped_folders
    }

    /// Write the edited fields into `config`, leaving every other field as it is.
    fn write(&self, config: &mut serde_json::Map<String, Value>) {
        let lang = |v: &Option<String>| v.clone().map_or(Value::Null, Value::String);
        config.insert("AudioLanguagePreference".into(), lang(&self.audio_language));
        config.insert("PlayDefaultAudioTrack".into(), Value::Bool(self.play_default_audio_track));
        config.insert("SubtitleLanguagePreference".into(), lang(&self.subtitle_language));
        config.insert("SubtitleMode".into(), Value::String(self.subtitle_mode.as_str().into()));
        for (key, value) in [("RememberAudioSelections", self.remember_audio), ("RememberSubtitleSelections", self.remember_subtitle), ("EnableNextEpisodeAutoPlay", self.auto_next_episode)] {
            if config.contains_key(key) || value {
                config.insert(key.into(), Value::Bool(value));
            }
        }
        if config.contains_key("HidePlayedInLatest") || !self.hide_played_in_latest {
            config.insert("HidePlayedInLatest".into(), Value::Bool(self.hide_played_in_latest));
        }
    }
}

/// The sign-in a load or save belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PreferenceRequest {
    server: String,
    user_id: String,
}

/// A visible or hidden library granted to the signed-in viewer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HomeLibrary {
    pub id: String,
    pub key: i64,
    pub name: String,
    pub landing_kind: Option<super::home_preferences::LandingKind>,
    pub supports_latest: bool,
    pub supports_media: bool,
}

impl AudioPreferences {
    pub(crate) fn library_in_home(&self, id: &str) -> bool {
        !self.latest_items_excludes.iter().any(|key| super::ids::normalize(key) == super::ids::normalize(id))
    }
    pub(crate) fn library_in_my_media(&self, id: &str) -> bool {
        !self.my_media_excludes.iter().any(|key| super::ids::normalize(key) == super::ids::normalize(id))
    }
    pub(crate) fn folder_grouped(&self, id: &str) -> bool {
        self.grouped_folders.iter().any(|key| super::ids::normalize(key) == super::ids::normalize(id))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub(crate) struct GroupingOption {
    pub id: String,
    pub name: String,
}

/// What a load or save confirmed, for the sign-in it was made under.
#[derive(Clone, Debug)]
pub(crate) struct PreferenceSnapshot {
    pub preferences: AudioPreferences,
    pub home_libraries: Arc<Vec<HomeLibrary>>,
    pub grouping_options: Arc<Vec<GroupingOption>>,
    pub can_transcode_video: bool,
    owner: PreferenceRequest,
}

/// One field to change; `None` leaves it. `Some("")` clears a language.
#[derive(Clone, Debug, Default)]
pub(crate) struct PreferenceUpdate {
    pub audio_language: Option<String>,
    pub play_default_audio_track: Option<bool>,
    pub remember_audio: Option<bool>,
    pub remember_subtitle: Option<bool>,
    pub auto_next_episode: Option<bool>,
    pub subtitle_language: Option<String>,
    pub subtitle_mode: Option<SubtitleMode>,
    pub hide_played_in_latest: Option<bool>,
    pub latest_library: Option<(String, bool)>,
    pub media_library: Option<(String, bool)>,
    pub move_library: Option<(String, bool)>,
    pub group_folder: Option<(String, bool)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PreferenceError {
    /// The sign-in changed, or the server's values changed since the page read them.
    Stale,
    Refused,
    TimedOut,
    Unavailable,
    InvalidResponse,
    InvalidPreference,
}

impl PreferenceError {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Stale => nj_platform::i18n::msg::browse_preferences_stale(),
            Self::Refused => nj_platform::i18n::msg::browse_preferences_refused(),
            Self::TimedOut => nj_platform::i18n::msg::browse_preferences_timed_out(),
            Self::Unavailable => nj_platform::i18n::msg::browse_preferences_unavailable(),
            Self::InvalidResponse => nj_platform::i18n::msg::browse_preferences_invalid_response(),
            Self::InvalidPreference => nj_platform::i18n::msg::browse_preferences_invalid_preference(),
        }
    }
}

/// A status and body from the server, or `None` when nothing answered.
type Answer = Option<(i32, Vec<u8>)>;

impl PreferenceRequest {
    /// The active Jellyfin sign-in, or `None` when nobody is signed in.
    pub(crate) fn capture() -> Option<Self> {
        let live = super::store::current()?;
        if live.user_id.is_empty() || live.server.is_empty() { return None; }
        Some(Self { server: live.server, user_id: super::ids::normalize(&live.user_id) })
    }

    /// Still the active sign-in.
    pub(crate) fn is_current(&self) -> bool {
        Self::capture().as_ref() == Some(self)
    }

    /// A synthetic receipt for composed UI tests; nothing is read or fetched.
    #[cfg(test)]
    pub(crate) fn fixture_for_test(server: &str, user_id: &str, preferences: AudioPreferences)
        -> (Self, PreferenceSnapshot)
    {
        let request = Self { server: server.into(), user_id: super::ids::normalize(user_id) };
        (request.clone(), PreferenceSnapshot { preferences, home_libraries: Arc::default(), grouping_options: Arc::default(), can_transcode_video: true, owner: request })
    }

    pub(crate) fn load(&self) -> Result<PreferenceSnapshot, PreferenceError> {
        let _io = PREFERENCE_IO.lock().unwrap_or_else(|e| e.into_inner());
        self.with_server(|send| self.load_with(send))
    }

    pub(crate) fn load_home(&self) -> Result<PreferenceSnapshot, PreferenceError> {
        let _io = PREFERENCE_IO.lock().unwrap_or_else(|e| e.into_inner());
        self.with_server(|send| self.load_home_with(send))
    }

    fn load_home_with(&self, send: &mut dyn FnMut(Method, &str, Option<&[u8]>) -> Answer)
        -> Result<PreferenceSnapshot, PreferenceError>
    {
        let mut snapshot = self.load_with(send)?;
        let path = super::api::Q::new("/UserViews").s("userId", &self.user_id).b("IncludeHidden", true).build();
        let bytes = accepted(send(Method::Get, &path, None))?;
        let result: super::models::QueryResult<super::models::BaseItemDto> =
            serde_json::from_slice(&bytes).map_err(|_| PreferenceError::InvalidResponse)?;
        snapshot.home_libraries = Arc::new(result.items.into_iter()
            .filter(|item| !item.id.is_empty() && !item.name.is_empty())
            .map(|item| {
                let collection = item.collection_type.as_deref().unwrap_or_default();
                HomeLibrary { key: super::ids::intern(&item.id), id: item.id, name: item.name,
                    landing_kind: super::home_preferences::LandingKind::from_collection(collection),
                    supports_latest: !matches!(collection, "playlists" | "livetv" | "boxsets" | "channels"),
                    supports_media: item.kind == "Channel" || matches!(collection, "boxsets" | "playlists"),
                }
            }).filter(|library| library.key != 0).collect());
        let path = format!("/Users/{}/GroupingOptions", self.user_id);
        snapshot.grouping_options = Arc::new(accepted(send(Method::Get, &path, None)).ok()
            .and_then(|bytes| serde_json::from_slice::<Vec<GroupingOption>>(&bytes).ok()).unwrap_or_default()
            .into_iter().filter(|option| !option.id.is_empty() && !option.name.is_empty()).collect());
        Ok(snapshot)
    }

    pub(crate) fn save(&self, base: &PreferenceSnapshot, update: PreferenceUpdate)
        -> Result<PreferenceSnapshot, PreferenceError>
    {
        let _io = PREFERENCE_IO.lock().unwrap_or_else(|e| e.into_inner());
        self.with_server(|send| {
            let refresh = update.group_folder.is_some();
            let saved = self.save_with(base, update, send)?;
            if refresh { Ok(self.load_home_with(send).unwrap_or(saved)) } else { Ok(saved) }
        })
    }

    /// Run `f` against the live server client, if it is still this request's sign-in.
    fn with_server<T>(&self, f: impl FnOnce(&mut dyn FnMut(Method, &str, Option<&[u8]>) -> Answer)
        -> Result<T, PreferenceError>) -> Result<T, PreferenceError>
    {
        if !self.is_current() { return Err(PreferenceError::Stale); }
        let client = crate::catalog::client_opt().ok_or(PreferenceError::Unavailable)?;
        if client.origin().server_url() != self.server { return Err(PreferenceError::Stale); }
        let seat = super::signed_in::SignedIn::capture(client.id()).map_err(|_| PreferenceError::Stale)?;
        if super::ids::normalize(&seat.user) != self.user_id { return Err(PreferenceError::Stale); }
        let mut send = |method: Method, path: &str, body: Option<&[u8]>| {
            match seat.send(method, path, body) {
                Ok(body) => Some((200, body)),
                Err(super::signed_in::RequestError::Refused) => Some((403, Vec::new())),
                Err(_) => None,
            }
        };
        let result = f(&mut send);
        if !seat.is_current() || !self.is_current() { return Err(PreferenceError::Stale); }
        result
    }

    fn load_with(&self, send: &mut dyn FnMut(Method, &str, Option<&[u8]>) -> Answer)
        -> Result<PreferenceSnapshot, PreferenceError>
    {
        let (config, can_transcode_video) = self.configuration(send)?;
        let cultures = Arc::new(cultures(send)?);
        Ok(self.snapshot(AudioPreferences::read(&Value::Object(config), cultures), can_transcode_video))
    }

    pub(crate) fn preview_update(&self, base: &PreferenceSnapshot, update: PreferenceUpdate)
        -> Result<PreferenceSnapshot, PreferenceError>
    {
        if base.owner != *self { return Err(PreferenceError::Stale); }
        for (request, latest) in [(&update.latest_library, true), (&update.media_library, false)] {
            if let Some((id, _)) = request {
                if !base.home_libraries.iter().any(|library|
                    super::ids::normalize(&library.id) == super::ids::normalize(id)
                    && if latest { library.supports_latest } else { library.supports_media }) {
                    return Err(PreferenceError::InvalidPreference);
                }
            }
        }
        if let Some((id, _)) = &update.group_folder {
            if !base.grouping_options.iter().any(|option| super::ids::normalize(&option.id) == super::ids::normalize(id)) {
                return Err(PreferenceError::InvalidPreference);
            }
        }
        let movement = update.move_library.clone();
        let mut next = update.apply(&base.preferences)?;
        let mut libraries = (*base.home_libraries).clone();
        if let Some((id, down)) = movement {
            let Some(index) = libraries.iter().position(|library| super::ids::normalize(&library.id) == super::ids::normalize(&id))
                else { return Err(PreferenceError::InvalidPreference); };
            let neighbor = if down { index.checked_add(1).filter(|index| *index < libraries.len()) } else { index.checked_sub(1) };
            if let Some(neighbor) = neighbor {
                libraries.swap(index, neighbor);
                next.ordered_views = libraries.iter().map(|library| library.id.clone()).collect();
                for previous in &base.preferences.ordered_views {
                    if !next.ordered_views.iter().any(|id| super::ids::normalize(id) == super::ids::normalize(previous)) {
                        next.ordered_views.push(previous.clone());
                    }
                }
            }
        }
        Ok(PreferenceSnapshot { preferences: next, home_libraries: Arc::new(libraries),
            grouping_options: base.grouping_options.clone(), can_transcode_video: base.can_transcode_video, owner: self.clone() })
    }

    fn save_with(&self, base: &PreferenceSnapshot, update: PreferenceUpdate,
        send: &mut dyn FnMut(Method, &str, Option<&[u8]>) -> Answer)
        -> Result<PreferenceSnapshot, PreferenceError>
    {
        let desired = self.preview_update(base, update)?;
        self.save_prepared(base, desired, false, send)
    }

    /// Commit a previously validated Home draft in one account configuration update. Re-reading
    /// a desired state also makes retries safe after the remote receipt or local write was lost.
    pub(crate) fn save_home(&self, base: &PreferenceSnapshot, desired: PreferenceSnapshot)
        -> Result<PreferenceSnapshot, PreferenceError>
    {
        let _io = PREFERENCE_IO.lock().unwrap_or_else(|e| e.into_inner());
        self.with_server(|send| {
            let saved = self.save_prepared(base, desired, true, send)?;
            let observed = self.load_home_with(send)?;
            if !observed.preferences.same_fields(&saved.preferences) { return Err(PreferenceError::Stale); }
            Ok(observed)
        })
    }

    pub(crate) fn save_playback(&self, base: &PreferenceSnapshot, desired: PreferenceSnapshot)
        -> Result<PreferenceSnapshot, PreferenceError>
    {
        let _io = PREFERENCE_IO.lock().unwrap_or_else(|e| e.into_inner());
        self.with_server(|send| {
            let saved = self.save_prepared(base, desired, true, send)?;
            let observed = self.load_with(send)?;
            if !observed.preferences.same_fields(&saved.preferences) { return Err(PreferenceError::Stale); }
            Ok(observed)
        })
    }

    fn save_prepared(&self, base: &PreferenceSnapshot, mut desired: PreferenceSnapshot, idempotent: bool,
        send: &mut dyn FnMut(Method, &str, Option<&[u8]>) -> Answer)
        -> Result<PreferenceSnapshot, PreferenceError>
    {
        if base.owner != *self || desired.owner != *self { return Err(PreferenceError::Stale); }
        let next = &desired.preferences;
        let (mut config, can_transcode_video) = self.configuration(send)?;
        let now = AudioPreferences::read(&Value::Object(config.clone()), base.preferences.cultures.clone());
        if !now.same_fields(&base.preferences) && !(idempotent && now.same_fields(next)) { return Err(PreferenceError::Stale); }
        desired.can_transcode_video = can_transcode_video;
        if next.same_fields(&now) { return Ok(desired); }
        next.write(&mut config);
        if next.latest_items_excludes != now.latest_items_excludes {
            config.insert("LatestItemsExcludes".into(), serde_json::json!(next.latest_items_excludes));
        }
        if next.my_media_excludes != now.my_media_excludes {
            config.insert("MyMediaExcludes".into(), serde_json::json!(next.my_media_excludes));
        }
        if next.ordered_views != now.ordered_views {
            config.insert("OrderedViews".into(), serde_json::json!(next.ordered_views));
        }
        if next.grouped_folders != now.grouped_folders {
            config.insert("GroupedFolders".into(), serde_json::json!(next.grouped_folders));
        }
        let body = serde_json::to_vec(&Value::Object(config)).map_err(|_| PreferenceError::InvalidPreference)?;
        let path = format!("/Users/Configuration?userId={}", self.user_id);
        accepted(send(Method::Post, &path, Some(&body)))?;
        Ok(desired)
    }

    /// `/Users/Me`'s `Configuration`, after proving the server's answer is this request's user.
    fn configuration(&self, send: &mut dyn FnMut(Method, &str, Option<&[u8]>) -> Answer)
        -> Result<(serde_json::Map<String, Value>, bool), PreferenceError>
    {
        let body = accepted(send(Method::Get, "/Users/Me", None))?;
        let me: Value = serde_json::from_slice(&body).map_err(|_| PreferenceError::InvalidResponse)?;
        let id = me.get("Id").and_then(Value::as_str).map(super::ids::normalize);
        if id.as_deref() != Some(self.user_id.as_str()) { return Err(PreferenceError::Stale); }
        match me.get("Configuration") {
            Some(Value::Object(config)) => Ok((config.clone(), me.pointer("/Policy/EnableVideoPlaybackTranscoding").and_then(Value::as_bool).unwrap_or(false))),
            _ => Err(PreferenceError::InvalidResponse),
        }
    }

    fn snapshot(&self, preferences: AudioPreferences, can_transcode_video: bool) -> PreferenceSnapshot {
        PreferenceSnapshot { preferences, home_libraries: Arc::default(), grouping_options: Arc::default(), can_transcode_video, owner: self.clone() }
    }
}

/// The server's languages, named and de-duplicated by code, in the server's order.
fn cultures(send: &mut dyn FnMut(Method, &str, Option<&[u8]>) -> Answer)
    -> Result<Vec<Culture>, PreferenceError>
{
    let body = accepted(send(Method::Get, "/Localization/Cultures", None))?;
    parse_cultures(&body)
}

pub(super) fn parse_cultures(body: &[u8]) -> Result<Vec<Culture>, PreferenceError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct CultureDto {
        #[serde(default)]
        display_name: String,
        #[serde(default, rename = "ThreeLetterISOLanguageName")]
        three_letter: Option<String>,
    }
    let list: Vec<CultureDto> = serde_json::from_slice(body).map_err(|_| PreferenceError::InvalidResponse)?;
    let mut out: Vec<Culture> = Vec::with_capacity(list.len());
    for c in list {
        let Some(code) = c.three_letter.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else { continue };
        let name = c.display_name.trim();
        if name.is_empty() || out.iter().any(|o| o.code == code) { continue; }
        out.push(Culture { code, name: name.to_string() });
    }
    Ok(out)
}

fn accepted(answer: Answer) -> Result<Vec<u8>, PreferenceError> {
    match answer {
        None => Err(PreferenceError::Unavailable),
        Some((200..=299, body)) => Ok(body),
        Some((401 | 403, _)) => Err(PreferenceError::Refused),
        Some(_) => Err(PreferenceError::Unavailable),
    }
}

impl PreferenceUpdate {
    fn apply(self, previous: &AudioPreferences) -> Result<AudioPreferences, PreferenceError> {
        let mut next = previous.clone();
        let lang = |v: String| -> Result<Option<String>, PreferenceError> {
            let v = v.trim().to_string();
            if v.is_empty() { return Ok(None); }
            // The server's codes are short ASCII letters; anything else is not one it offered.
            if v.len() > 8 || !v.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-') {
                return Err(PreferenceError::InvalidPreference);
            }
            Ok(Some(v))
        };
        if let Some(v) = self.audio_language { next.audio_language = lang(v)?; }
        if let Some(v) = self.subtitle_language { next.subtitle_language = lang(v)?; }
        if let Some(v) = self.play_default_audio_track { next.play_default_audio_track = v; }
        if let Some(v) = self.remember_audio { next.remember_audio = v; }
        if let Some(v) = self.remember_subtitle { next.remember_subtitle = v; }
        if let Some(v) = self.auto_next_episode { next.auto_next_episode = v; }
        if let Some(v) = self.subtitle_mode { next.subtitle_mode = v; }
        if let Some(v) = self.hide_played_in_latest { next.hide_played_in_latest = v; }
        if let Some((id, grouped)) = self.group_folder {
            let key = super::ids::normalize(&id);
            if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(PreferenceError::InvalidPreference);
            }
            next.grouped_folders.retain(|entry| super::ids::normalize(entry) != key);
            if grouped { next.grouped_folders.push(id); }
        }
        for (request, exclusions) in [(self.latest_library, &mut next.latest_items_excludes),
            (self.media_library, &mut next.my_media_excludes)] {
            if let Some((id, visible)) = request {
                let key = super::ids::normalize(&id);
                if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(PreferenceError::InvalidPreference);
                }
                exclusions.retain(|entry| super::ids::normalize(entry) != key);
                if !visible { exclusions.push(id); }
            }
        }
        Ok(next)
    }
}

/// A live Jellyfin sign-in for a test, restoring the previous one on drop. The caller holds
/// `testlock::serial()`.
#[cfg(test)]
pub(crate) struct LiveSignInForTest(Option<super::store::Stored>);

#[cfg(test)]
impl LiveSignInForTest {
    pub(crate) fn new(server: &str, user_id: &str) -> Self {
        let previous = super::store::current();
        let origin = crate::catalog::Origin::parse(server).expect("a test server URL");
        let mut stored = super::store::Stored::new(&origin, &Default::default());
        stored.token = "synthetic-token".into();
        stored.user_id = user_id.into();
        super::store::set_live(Some(stored));
        Self(previous)
    }
}

#[cfg(test)]
impl Drop for LiveSignInForTest {
    fn drop(&mut self) {
        super::store::set_live(self.0.take());
    }
}

#[cfg(test)]
#[path = "preferences_tests.rs"]
mod tests;

/// Captured viewer of the native separate date and time locale selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DateLocaleTarget {
    pub(crate) sid: crate::catalog::ServerId,
    pub(crate) binding: super::music::Binding,
}

/// Account-local display choices written together by the native Display form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub(crate) enum ScreensaverMode {
    #[default]
    None,
    Backdrop,
    Logo,
}

impl ScreensaverMode {
    pub(crate) const ALL: [Self; 3] = [Self::None, Self::Backdrop, Self::Logo];

    pub(crate) fn label(self) -> &'static str {
        use nj_platform::i18n::msg;
        match self {
            Self::None => msg::jellyfin_user_screensaver_none(),
            Self::Backdrop => msg::jellyfin_user_screensaver_backdrop(),
            Self::Logo => msg::jellyfin_user_screensaver_logo(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ScreensaverPreferences {
    pub(crate) mode: ScreensaverMode,
    pub(crate) idle_seconds: u32,
    pub(crate) interval_seconds: u32,
}

impl ScreensaverPreferences {
    pub(crate) const IDLE_RANGE: std::ops::RangeInclusive<u32> = 5..=86_400;
    pub(crate) const INTERVAL_RANGE: std::ops::RangeInclusive<u32> = 1..=3_600;

    pub(crate) fn valid(self) -> bool {
        Self::IDLE_RANGE.contains(&self.idle_seconds) && Self::INTERVAL_RANGE.contains(&self.interval_seconds)
    }
}

impl Default for ScreensaverPreferences {
    fn default() -> Self {
        Self { mode: ScreensaverMode::None, idle_seconds: 180, interval_seconds: 5 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ArtworkPreferences {
    pub(crate) fast_fade: bool,
    pub(crate) blurhash: bool,
}

impl Default for ArtworkPreferences {
    fn default() -> Self { Self { fast_fade: true, blurhash: true } }
}

/// Stock Jellyfin television palettes, persisted independently for each signed account.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub(crate) enum DisplayTheme {
    AppleTv,
    BlueRadiance,
    #[default]
    Dark,
    Light,
    PurpleHaze,
    Wmc,
}

impl DisplayTheme {
    pub(crate) const ALL: [Self; 6] = [Self::AppleTv, Self::BlueRadiance, Self::Dark, Self::Light, Self::PurpleHaze, Self::Wmc];

    pub(crate) fn label(self) -> &'static str {
        use nj_platform::i18n::msg;
        match self {
            Self::AppleTv => "Apple TV",
            Self::BlueRadiance => "Blue Radiance",
            Self::Dark => msg::jellyfin_user_theme_dark(),
            Self::Light => msg::jellyfin_user_theme_light(),
            Self::PurpleHaze => "Purple Haze",
            Self::Wmc => "WMC",
        }
    }
}

/// Stock background media toggles are private to the signed account and off by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ThemeMediaPreferences {
    pub songs: bool,
    pub videos: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DisplayPreferences {
    pub date_locale: nj_platform::i18n::DateLocale,
    pub detail_backdrops: bool,
    pub next_up: super::home_preferences::NextUp,
    pub episode_home_images: bool,
    pub library_page_size: u16,
    pub screensaver: ScreensaverPreferences,
    pub artwork: ArtworkPreferences,
    pub theme: DisplayTheme,
    pub theme_media: ThemeMediaPreferences,
}

impl DisplayPreferences {
    pub(crate) const DEFAULT_PAGE_SIZE: u16 = 100;
    pub(crate) const MAX_PAGE_SIZE: u16 = 1000;
}

impl Default for DisplayPreferences {
    fn default() -> Self {
        Self { date_locale: Default::default(), detail_backdrops: false, next_up: Default::default(),
            episode_home_images: false, library_page_size: Self::DEFAULT_PAGE_SIZE, screensaver: Default::default(), artwork: Default::default(), theme: Default::default(), theme_media: Default::default() }
    }
}

pub(crate) fn change_display(sid: crate::catalog::ServerId, binding: super::music::Binding, choices: DisplayPreferences) -> bool {
    let Ok(session) = super::signed_in::SignedIn::capture(sid) else { return false; };
    if session.binding() != binding || !session.is_current() { return false; }
    let Some(client) = crate::catalog::client_for(sid) else { return false; };
    super::store::set_display_preferences(&client.origin().server_url(), &session.user, choices)
}

impl DateLocaleTarget {
    pub(crate) fn current(self) -> nj_platform::i18n::DateLocale {
        if super::music::binding(self.sid) != Some(self.binding) { return Default::default(); }
        super::store::current_date_locale()
    }

    pub(crate) fn change(self, choice: nj_platform::i18n::DateLocale) -> bool {
        let Ok(session) = super::signed_in::SignedIn::capture(self.sid) else { return false; };
        if session.binding() != self.binding || !session.is_current()
            || !nj_platform::i18n::date_locale_supported(choice) { return false; }
        let Some(client) = crate::catalog::client_for(self.sid) else { return false; };
        super::store::set_date_locale(&client.origin().server_url(), &session.user, choice)
    }

    pub(crate) fn write(self, c: &mut nj_machine::machine::Canon) {
        c.u32(self.sid.raw().into()).u32(self.binding.0).u32(self.binding.1);
    }
}
