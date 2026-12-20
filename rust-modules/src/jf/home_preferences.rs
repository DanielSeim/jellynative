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
}

impl Section {
    pub(crate) const OPTIONS: [Self; 8] = [
        Self::Library,
        Self::LibrarySmall,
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
        if matches!(hub, "home.mymedia" | "home.mymedia.small") {
            return self
                .0
                .iter()
                .position(|choice| matches!(choice, Section::Library | Section::LibrarySmall));
        }
        let section = match hub {
            "home.continue" => Section::ContinueWatching,
            "home.audio.resume" => Section::ContinueListening,
            "home.nextup" => Section::NextUp,
            "home.livetv.onnow" => Section::LiveTv,
            id if id.contains(".recent") => Section::RecentlyAdded,
            _ => return Some(self.0.len()),
        };
        self.0.iter().position(|choice| *choice == section)
    }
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
        assert_eq!(layout.rank("home.music.recent"), Some(0));
        assert_eq!(layout.rank("home.mymedia"), None);
        assert_eq!(layout.rank("home.continue"), Some(1));
    }
}
