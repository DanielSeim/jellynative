//! Account-scoped playback preferences for Jellyfin. Original music PCM remains independent of video encoding.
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

/// The exact six jump lengths offered by the Jellyfin television playback form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SkipLength { Seconds5, Seconds10, Seconds15, Seconds20, Seconds25, Seconds30 }

impl SkipLength {
    pub(crate) const OPTIONS: [Self; 6] = [Self::Seconds5, Self::Seconds10, Self::Seconds15, Self::Seconds20, Self::Seconds25, Self::Seconds30];

    pub(crate) fn seconds(self) -> i64 {
        match self { Self::Seconds5 => 5, Self::Seconds10 => 10, Self::Seconds15 => 15,
            Self::Seconds20 => 20, Self::Seconds25 => 25, Self::Seconds30 => 30 }
    }

    pub(crate) fn label(self) -> String {
        nj_platform::i18n::msg::settings_playback_skip_interval_seconds(self.seconds())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SkipDirection { Forward, Back }

impl SkipDirection {
    pub(crate) fn label(self) -> &'static str {
        use nj_platform::i18n::msg;
        match self { Self::Forward => msg::jellyfin_user_skip_forward(), Self::Back => msg::jellyfin_user_skip_back() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SkipLengths { pub(crate) forward: SkipLength, pub(crate) back: SkipLength }

impl Default for SkipLengths {
    fn default() -> Self { Self { forward: SkipLength::Seconds30, back: SkipLength::Seconds10 } }
}

impl SkipLengths {
    pub(crate) fn get(self, direction: SkipDirection) -> SkipLength {
        match direction { SkipDirection::Forward => self.forward, SkipDirection::Back => self.back }
    }

    pub(crate) fn with(self, direction: SkipDirection, length: SkipLength) -> Self {
        match direction { SkipDirection::Forward => Self { forward: length, ..self }, SkipDirection::Back => Self { back: length, ..self } }
    }

    pub(crate) fn delta_ms(self, forward: bool) -> i64 {
        if forward { self.forward.seconds() * 1000 } else { -self.back.seconds() * 1000 }
    }
}

/// The account and direction which own an open native skip-length picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SkipTarget {
    pub(crate) sid: crate::catalog::ServerId,
    pub(crate) binding: super::music::Binding,
    pub(crate) direction: SkipDirection,
}

impl SkipTarget {
    pub(crate) fn current(self) -> SkipLength {
        if super::music::binding(self.sid) != Some(self.binding) { return SkipLengths::default().get(self.direction); }
        super::store::current_skip_lengths().get(self.direction)
    }

    pub(crate) fn write(self, c: &mut nj_machine::machine::Canon) {
        c.u32(self.sid.raw().into()).u32(self.binding.0).u32(self.binding.1).u8(self.direction as u8);
    }

    pub(crate) fn change(self, value: SkipLength) -> bool {
        let Ok(seat) = super::signed_in::SignedIn::capture(self.sid) else { return false; };
        if seat.binding() != self.binding || !seat.is_current() { return false; }
        let Some(client) = crate::catalog::client_for(self.sid) else { return false; };
        super::store::set_skip_length(&client.origin().server_url(), &seat.user, self.direction, value)
    }
}

#[cfg(test)]
mod skip_tests {
    use super::*;

    #[test]
    fn stock_skip_directions_default_independently_and_round_trip() {
        let initial = SkipLengths::default();
        assert_eq!((initial.delta_ms(false), initial.delta_ms(true)), (-10_000, 30_000));
        assert_eq!(serde_json::from_str::<SkipLengths>("{}").unwrap(), initial);
        let changed = initial.with(SkipDirection::Back, SkipLength::Seconds25).with(SkipDirection::Forward, SkipLength::Seconds5);
        assert_eq!((changed.delta_ms(false), changed.delta_ms(true)), (-25_000, 5_000));
        assert_eq!(serde_json::from_str::<SkipLengths>(&serde_json::to_string(&changed).unwrap()).unwrap(), changed);
        assert_eq!(SkipLength::OPTIONS.map(SkipLength::seconds), [5, 10, 15, 20, 25, 30]);
    }
}
