//! Account-scoped preferences for the video route. Original music PCM remains independent.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AudioChannels {
    #[default]
    Auto,
    Mono,
    Stereo,
    Surround51,
    Surround71,
}

impl AudioChannels {
    pub(crate) const OPTIONS: [Self; 5] = [
        Self::Auto,
        Self::Mono,
        Self::Stereo,
        Self::Surround51,
        Self::Surround71,
    ];

    pub(crate) fn limit(self) -> Option<u32> {
        match self {
            Self::Auto => None,
            Self::Mono => Some(1),
            Self::Stereo => Some(2),
            Self::Surround51 => Some(6),
            Self::Surround71 => Some(8),
        }
    }

    pub(crate) fn label(self) -> &'static str {
        use nj_platform::i18n::msg;
        match self {
            Self::Auto => msg::jellyfin_user_channels_auto(),
            Self::Mono => msg::jellyfin_user_channels_mono(),
            Self::Stereo => msg::jellyfin_user_channels_stereo(),
            Self::Surround51 => msg::jellyfin_user_channels_51(),
            Self::Surround71 => msg::jellyfin_user_channels_71(),
        }
    }
}

pub(crate) fn change(
    sid: crate::catalog::ServerId,
    binding: super::music::Binding,
    channels: AudioChannels,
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
    super::store::set_video_audio_channels(&client.origin().server_url(), &seat.user, channels)
}
