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
}

impl Section {
    pub(crate) const OPTIONS: [Self; 7] = [
        Self::Library,
        Self::ContinueWatching,
        Self::ContinueListening,
        Self::RecentlyAdded,
        Self::NextUp,
        Self::LiveTv,
        Self::None,
    ];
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
    pub(crate) fn rank(&self, hub: &str) -> Option<usize> {
        let section = match hub {
            "home.mymedia" => Section::Library,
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
