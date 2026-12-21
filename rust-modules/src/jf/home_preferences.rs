//! JellyNative-specific, account-scoped television Home settings.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub(crate) enum Section {
    Library,
    ContinueWatching,
    ContinueListening,
    RecentlyAdded,
    NextUp,
    LiveTv,
    #[default]
    None,
    LibrarySmall,
    ActiveRecordings,
}

impl Section {
    pub(crate) const OPTIONS: [Self; 9] = [
        Self::Library,
        Self::LibrarySmall,
        Self::ActiveRecordings,
        Self::ContinueWatching,
        Self::ContinueListening,
        Self::RecentlyAdded,
        Self::NextUp,
        Self::LiveTv,
        Self::None,
    ];

    pub(crate) fn label(self) -> &'static str {
        use nj_platform::i18n::msg;
        match self {
            Self::Library => msg::browse_home_hub_my_media(),
            Self::LibrarySmall => msg::jellyfin_user_home_small_library(),
            Self::ActiveRecordings => msg::jellyfin_livetv_active_recordings(),
            Self::ContinueWatching => msg::browse_home_continue_watching(),
            Self::ContinueListening => msg::jellyfin_user_home_listening(),
            Self::RecentlyAdded => msg::jellyfin_user_home_recent(),
            Self::NextUp => msg::browse_home_hub_next_up(),
            Self::LiveTv => msg::widgets_player_live_tv(),
            Self::None => msg::jellyfin_user_home_none(),
        }
    }
}

/// The stock TV settings expose this persisted choice. Both values use the same vertical
/// shelf document in the measured Jellyfin 10.11.11 LG NativeShell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Orientation {
    Horizontal,
    Vertical,
}
impl Orientation {
    pub(crate) const OPTIONS: [Self; 2] = [Self::Horizontal, Self::Vertical];
    pub(crate) fn label(self) -> &'static str {
        use nj_platform::i18n::msg;
        match self {
            Self::Horizontal => msg::jellyfin_user_home_horizontal(),
            Self::Vertical => msg::jellyfin_user_home_vertical(),
        }
    }
}

pub(crate) fn change_orientation(
    sid: crate::catalog::ServerId,
    binding: super::music::Binding,
    orientation: Orientation,
) -> bool {
    let Ok(seat) = super::signed_in::SignedIn::capture(sid) else { return false; };
    if seat.binding() != binding || !seat.is_current() { return false; }
    let Some(client) = crate::catalog::client_for(sid) else { return false; };
    super::store::set_home_orientation(&client.origin().server_url(), &seat.user, orientation)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Layout(pub(crate) [Section; 10]);

impl Default for Layout {
    fn default() -> Self {
        use Section::*;
        Self([
            Library,
            ContinueWatching,
            ContinueListening,
            None,
            LiveTv,
            NextUp,
            RecentlyAdded,
            None,
            None,
            None,
        ])
    }
}

impl Layout {
    /// A shelf family can occur once. Keep the first selected slot, as each family
    /// owns its own stable row identities and source query. Unknown extension hubs stay available.
    pub(crate) fn library_small(&self) -> bool {
        self.0
            .iter()
            .find(|choice| matches!(choice, Section::Library | Section::LibrarySmall))
            == Some(&Section::LibrarySmall)
    }

    pub(crate) fn rank(&self, hub: &str) -> Option<usize> {
        let libraries = self.0.iter().position(|choice| matches!(choice, Section::Library | Section::LibrarySmall));
        // Stock television Home always prepends its ordinary My Media shortcuts when neither
        // library layout was chosen in the ten persisted section slots.
        if matches!(hub, "home.mymedia" | "home.mymedia.small") {
            return Some(libraries.unwrap_or(0));
        }
        let shift = usize::from(libraries.is_none());
        let section = match hub {
            "home.livetv.active" => Section::ActiveRecordings,
            "home.continue" => Section::ContinueWatching,
            "home.audio.resume" => Section::ContinueListening,
            "home.nextup" => Section::NextUp,
            "home.livetv.onnow" => Section::LiveTv,
            id if id.contains(".recent") => Section::RecentlyAdded,
            _ => return Some(self.0.len() + shift),
        };
        self.0.iter().position(|choice| *choice == section).map(|rank| rank + shift)
    }
}

/// Stock Home Next Up choices. The cutoff is a count of preceding days, with zero
/// retaining the reference client's immediate-cutoff semantics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct NextUp {
    pub(crate) days: u16,
    pub(crate) rewatch: bool,
}

impl Default for NextUp {
    fn default() -> Self { Self { days: 365, rewatch: false } }
}

impl NextUp {
    pub(crate) const MAX_DAYS: u16 = 1000;
}

pub(crate) fn change(
    sid: crate::catalog::ServerId,
    binding: super::music::Binding,
    slot: u8,
    section: Section,
) -> bool {
    let Ok(seat) = super::signed_in::SignedIn::capture(sid) else {
        return false;
    };
    if seat.binding() != binding || !seat.is_current() {
        return false;
    }
    let Some(client) = crate::catalog::client_for(sid) else {
        return false;
    };
    super::store::set_home_section(
        &client.origin().server_url(),
        &seat.user,
        slot as usize,
        section,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_selected_family_has_a_stable_position_and_none_hides_it() {
        let mut layout = Layout::default();
        assert_eq!(layout.rank("home.mymedia"), Some(0));
        assert_eq!(layout.rank("home.music.recent"), Some(6));
        layout.0[0] = Section::RecentlyAdded;
        layout.0[6] = Section::None;
        assert_eq!(layout.rank("home.music.recent"), Some(1));
        assert_eq!(layout.rank("home.mymedia"), Some(0));
        assert_eq!(layout.rank("home.continue"), Some(2));
        assert!(!layout.library_small());
        assert_eq!(layout.rank("home.livetv.active"), None);
        layout.0[1] = Section::ActiveRecordings;
        assert_eq!(layout.rank("home.livetv.active"), Some(2));
    }
}

/// Default screen choices offered by the stock movie, series and music library settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Landing {
    Movies,
    Shows,
    Albums,
    Suggestions,
    Favorites,
    Collections,
    Genres,
    Upcoming,
    Networks,
    Episodes,
    AlbumArtists,
    Artists,
    Playlists,
    Songs,
    LivePrograms,
    LiveGuide,
    LiveChannels,
    LiveRecordings,
    LiveSchedule,
    LiveSeries,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LandingKind {
    Movies,
    Series,
    Music,
    LiveTv,
}

impl LandingKind {
    pub(crate) fn from_collection(collection: &str) -> Option<Self> {
        match collection {
            "movies" => Some(Self::Movies),
            "tvshows" => Some(Self::Series),
            "music" => Some(Self::Music),
            "livetv" => Some(Self::LiveTv),
            _ => None,
        }
    }

    pub(crate) fn options(self) -> &'static [Landing] {
        use Landing::*;
        match self {
            Self::Movies => &[Movies, Suggestions, Favorites, Collections, Genres],
            Self::Series => &[Shows, Suggestions, Upcoming, Genres, Networks, Episodes],
            Self::Music => &[Albums, Suggestions, AlbumArtists, Artists, Playlists, Songs, Genres],
            Self::LiveTv => &[LivePrograms, LiveGuide, LiveChannels, LiveRecordings, LiveSchedule, LiveSeries],
        }
    }
}

impl Landing {
    pub(crate) fn label(self) -> &'static str {
        use nj_platform::i18n::msg;
        match self {
            Self::Movies => msg::browse_kind_movies(),
            Self::Shows => msg::browse_kind_shows(),
            Self::Albums => msg::music_albums(),
            Self::Suggestions => msg::music_suggestions(),
            Self::Favorites => msg::jellyfin_library_favorites(),
            Self::Collections => msg::browse_kind_collections(),
            Self::Genres => msg::music_genres(),
            Self::Upcoming => msg::jellyfin_library_upcoming(),
            Self::Networks => msg::jellyfin_library_networks(),
            Self::Episodes => msg::browse_kind_episodes(),
            Self::AlbumArtists => msg::music_album_artists(),
            Self::Artists => msg::music_artists(),
            Self::Playlists => msg::music_playlists(),
            Self::Songs => msg::music_tracks(),
            Self::LivePrograms => msg::jellyfin_livetv_programs(),
            Self::LiveGuide => msg::jellyfin_livetv_guide(),
            Self::LiveChannels => msg::jellyfin_livetv_channels(),
            Self::LiveRecordings => msg::jellyfin_livetv_recordings(),
            Self::LiveSchedule => msg::jellyfin_livetv_schedule(),
            Self::LiveSeries => msg::jellyfin_livetv_series(),
        }
    }

    pub(crate) fn video_tab(self) -> Option<super::video_library::Tab> {
        use super::video_library::Tab;
        Some(match self {
            Self::Movies | Self::Shows => Tab::Items,
            Self::Suggestions => Tab::Suggestions,
            Self::Favorites => Tab::Favorites,
            Self::Collections => Tab::Collections,
            Self::Genres => Tab::Genres,
            Self::Upcoming => Tab::Upcoming,
            Self::Networks => Tab::Networks,
            Self::Episodes => Tab::Episodes,
            _ => return None,
        })
    }

    pub(crate) fn music_category(self) -> Option<super::music::Category> {
        use super::music::Category;
        Some(match self {
            Self::Albums => Category::Albums,
            Self::Suggestions => Category::Suggestions,
            Self::AlbumArtists => Category::AlbumArtists,
            Self::Artists => Category::Artists,
            Self::Playlists => Category::Playlists,
            Self::Songs => Category::Tracks,
            Self::Genres => Category::Genres,
            _ => return None,
        })
    }
}

/// A captured library and signed-in owner. The persisted key remains the original full GUID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LandingTarget {
    pub sid: crate::catalog::ServerId,
    pub binding: super::music::Binding,
    pub library: i64,
    pub kind: LandingKind,
}

impl LandingTarget {
    pub(crate) fn write(self, c: &mut nj_machine::machine::Canon) {
        c.u32(self.sid.raw().into()).u32(self.binding.0).u32(self.binding.1)
            .u64(self.library as u64).u8(self.kind as u8);
    }

    pub(crate) fn current(self) -> Landing {
        let options = self.kind.options();
        if super::music::binding(self.sid) != Some(self.binding) {
            return options[0];
        }
        if self.kind==LandingKind::LiveTv { return super::store::current_live_tv_landing().unwrap_or(options[0]); }
        super::ids::guid_of(self.library)
            .and_then(|id| super::store::current_library_landing(&id))
            .filter(|choice| options.contains(choice))
            .unwrap_or(options[0])
    }
}

/// The local side of a Home form. Server-owned settings use `PreferenceSnapshot`; this draft
/// contains a complete section layout and only the pending per-library landing changes.
#[derive(Clone, Debug, Default)]
pub(crate) struct HomeLocalDraft {
    pub(crate) layout: Layout,
    pub(crate) orientation: Option<Orientation>,
    pub(crate) landings: Vec<(LandingTarget, Landing)>,
}

impl HomeLocalDraft {
    pub(crate) fn current() -> Self {
        Self { layout: super::store::current_home_layout().unwrap_or_default(),
            orientation: super::store::current_home_orientation(), landings: Vec::new() }
    }

    pub(crate) fn landing(&self, target: LandingTarget) -> Landing {
        self.landings.iter().find(|(candidate, _)| *candidate == target)
            .map_or_else(|| target.current(), |(_, choice)| *choice)
    }

    pub(crate) fn select_landing(&mut self, target: LandingTarget, choice: Landing) {
        if !target.kind.options().contains(&choice) { return; }
        if let Some((_, previous)) = self.landings.iter_mut().find(|(candidate, _)| *candidate == target) {
            *previous = choice;
        } else { self.landings.push((target, choice)); }
    }

    pub(crate) fn save(self, sid: crate::catalog::ServerId, binding: super::music::Binding) -> bool {
        let Ok(seat) = super::signed_in::SignedIn::capture(sid) else { return false; };
        if seat.binding() != binding || !seat.is_current() { return false; }
        let Some(client) = crate::catalog::client_for(sid) else { return false; };
        let mut library = Vec::new();
        let mut live_tv = None;
        for (target, choice) in self.landings {
            if target.sid != sid || target.binding != binding || !target.kind.options().contains(&choice) { return false; }
            let value = (choice != target.kind.options()[0]).then_some(choice);
            if target.kind == LandingKind::LiveTv { live_tv = Some(value); }
            else {
                let Some(id) = super::ids::guid_of(target.library) else { return false; };
                library.push((id, value));
            }
        }
        super::store::set_home_preferences(&client.origin().server_url(), &seat.user, self.layout, self.orientation, library, live_tv)
    }
}

pub(crate) fn change_landing(target: LandingTarget, landing: Landing) -> bool {
    if !target.kind.options().contains(&landing) { return false; }
    let Ok(seat) = super::signed_in::SignedIn::capture(target.sid) else { return false; };
    if seat.binding() != target.binding || !seat.is_current() { return false; }
    let Some(client) = crate::catalog::client_for(target.sid) else { return false; };
    let choice = (landing != target.kind.options()[0]).then_some(landing);
    if target.kind==LandingKind::LiveTv { return super::store::set_live_tv_landing(&client.origin().server_url(), &seat.user, choice); }
    let Some(guid) = super::ids::guid_of(target.library) else { return false; };
    super::store::set_library_landing(&client.origin().server_url(), &seat.user, &guid, choice)
}

#[cfg(test)]
mod landing_tests {
    use super::*;
    use super::super::{music::Category, video_library::Tab};

    #[test]
    fn stock_landing_options_have_a_matching_native_tab() {
        assert_eq!(LandingKind::Movies.options().iter().filter_map(|choice| choice.video_tab()).collect::<Vec<_>>(),
            Tab::for_library(false));
        assert_eq!(LandingKind::Series.options().iter().filter_map(|choice| choice.video_tab()).collect::<Vec<_>>(),
            Tab::for_library(true));
        assert_eq!(LandingKind::Music.options().iter().filter_map(|choice| choice.music_category()).collect::<Vec<_>>(),
            vec![Category::Albums, Category::Suggestions, Category::AlbumArtists, Category::Artists,
                Category::Playlists, Category::Tracks, Category::Genres]);
        assert!(Landing::Songs.video_tab().is_none());
        assert!(Landing::Movies.music_category().is_none());
    }
}
