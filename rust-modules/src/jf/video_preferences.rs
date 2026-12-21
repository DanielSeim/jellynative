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

/// Stock video streaming-quality choices, in kbps. Zero means no additional fixed cap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(crate) struct VideoBitrate(u32);

impl<'de> Deserialize<'de> for VideoBitrate {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(value.as_u64().and_then(|value| u32::try_from(value).ok())
            .map(Self).filter(|choice| Self::OPTIONS.contains(choice)).unwrap_or_default())
    }
}

impl VideoBitrate {
    pub(crate) const OPTIONS: [Self; 15] = [
        Self(0), Self(120000), Self(80000), Self(60000), Self(40000), Self(20000), Self(15000),
        Self(10000), Self(8000), Self(6000), Self(4000), Self(3000), Self(1500), Self(720), Self(420),
    ];

    pub(crate) fn max_kbps(self) -> Option<i64> {
        (self.0 > 0).then_some(i64::from(self.0))
    }

    pub(crate) fn from_kbps(kbps: u32) -> Option<Self> {
        let value = Self(kbps);
        Self::OPTIONS.contains(&value).then_some(value)
    }

    /// The stock source-relative playback menu retains Auto, the lowest cap above the source
    /// and every lower cap. HEVC, AV1 and VP9 receive the stock 1.5x conversion allowance.
    pub(crate) fn playback_options(video_kbps: i64, codec: &str) -> Vec<Self> {
        let mut options = vec![Self::default()];
        let reference = if video_kbps > 0 && video_kbps <= 20_000
            && matches!(codec, "hevc" | "av1" | "vp9") {
            video_kbps * 3 / 2
        } else { video_kbps };
        let fixed = &Self::OPTIONS[1..];
        if reference > 0 {
            if let Some(above) = fixed.iter().rev().find(|rate| i64::from(rate.0) > reference) {
                options.push(*above);
            }
        }
        options.extend(fixed.iter().copied().filter(|rate| reference <= 0 || i64::from(rate.0) <= reference));
        options
    }

    pub(crate) fn slot(self) -> u8 {
        Self::OPTIONS.iter().position(|choice| *choice == self).unwrap_or(0) as u8
    }

    pub(crate) fn from_slot(slot: u8) -> Option<Self> { Self::OPTIONS.get(usize::from(slot)).copied() }

    pub(crate) fn label(self) -> String {
        use nj_platform::i18n::{current, msg};
        match self.0 {
            0 => msg::settings_playback_auto().into(),
            kbps if kbps < 1000 => format!("{} kbps", current().number(i64::from(kbps))),
            kbps if kbps % 1000 == 0 => format!("{} Mbps", current().number(i64::from(kbps / 1000))),
            kbps => format!("{} Mbps", current().decimal(i64::from(kbps / 100), 1)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VideoNetwork { Home, Internet }

impl VideoNetwork {
    pub(crate) fn label(self) -> &'static str {
        use nj_platform::i18n::msg;
        match self {
            Self::Home => msg::jellyfin_settings_home_quality(),
            Self::Internet => msg::jellyfin_settings_internet_quality(),
        }
    }

    pub(crate) fn for_location(location: Option<crate::catalog::probe::Location>) -> Self {
        if location == Some(crate::catalog::probe::Location::Local) { Self::Home } else { Self::Internet }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct VideoBitrates {
    #[serde(skip_serializing_if="Option::is_none")]
    home: Option<VideoBitrate>,
    #[serde(skip_serializing_if="Option::is_none")]
    internet: Option<VideoBitrate>,
}

impl VideoBitrates {
    pub(crate) fn get(self, network: VideoNetwork) -> Option<VideoBitrate> {
        match network { VideoNetwork::Home => self.home, VideoNetwork::Internet => self.internet }
    }

    pub(crate) fn with(self, network: VideoNetwork, choice: VideoBitrate) -> Self {
        match network {
            VideoNetwork::Home => Self { home: Some(choice), ..self },
            VideoNetwork::Internet => Self { internet: Some(choice), ..self },
        }
    }
}

/// Captured account and measured path scope, never looked up from a different active viewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BitrateTarget {
    pub(crate) sid: crate::catalog::ServerId,
    pub(crate) binding: super::music::Binding,
    pub(crate) network: VideoNetwork,
}

impl BitrateTarget {
    pub(crate) fn configured(self) -> Option<VideoBitrate> {
        (super::music::binding(self.sid) == Some(self.binding)).then(super::store::current_video_bitrates)
            .and_then(|choices| choices.get(self.network))
    }

    pub(crate) fn current(self) -> VideoBitrate { self.configured().unwrap_or_default() }

    pub(crate) fn change(self, choice: VideoBitrate) -> bool {
        let Ok(session) = super::signed_in::SignedIn::capture(self.sid) else { return false; };
        if session.binding() != self.binding || !session.is_current() { return false; }
        let Some(client) = crate::catalog::client_for(self.sid) else { return false; };
        super::store::set_video_bitrate(&client.origin().server_url(), &session.user, self.network, choice)
    }

    pub(crate) fn write(self, c: &mut nj_machine::machine::Canon) {
        c.u32(self.sid.raw().into()).u32(self.binding.0).u32(self.binding.1).u8(self.network as u8);
    }
}

pub(crate) fn capture_video_bitrates(sid: crate::catalog::ServerId) -> VideoBitrates {
    if crate::catalog::current_server() != sid { return VideoBitrates::default(); }
    let Some(client) = crate::catalog::client_for(sid).filter(|client| client.jf().is_some()) else {
        return VideoBitrates::default();
    };
    super::store::video_bitrates(&client.origin().server_url(), &client.current_token())
}

/// The five server-detected segment types exposed by the stock playback form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SegmentKind {
    Intro,
    Preview,
    Recap,
    Commercial,
    Outro,
}

impl SegmentKind {
    pub(crate) const ALL: [Self; 5] = [Self::Intro, Self::Preview, Self::Recap, Self::Commercial, Self::Outro];

    pub(crate) fn label(self) -> &'static str {
        use nj_platform::i18n::msg;
        match self {
            Self::Intro => msg::jellyfin_user_segment_intro(),
            Self::Preview => msg::jellyfin_user_segment_preview(),
            Self::Recap => msg::jellyfin_user_segment_recap(),
            Self::Commercial => msg::jellyfin_user_segment_commercial(),
            Self::Outro => msg::jellyfin_user_segment_outro(),
        }
    }

    pub(crate) fn prompt(self) -> &'static str {
        use nj_platform::i18n::msg;
        match self {
            Self::Intro => msg::jellyfin_player_segment_intro(),
            Self::Preview => msg::jellyfin_player_segment_preview(),
            Self::Recap => msg::jellyfin_player_segment_recap(),
            Self::Commercial => msg::jellyfin_player_segment_commercial(),
            Self::Outro => msg::jellyfin_player_segment_outro(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SegmentAction {
    #[default]
    None,
    Ask,
    Skip,
}

impl SegmentAction {
    pub(crate) const ALL: [Self; 3] = [Self::None, Self::Ask, Self::Skip];

    pub(crate) fn label(self) -> &'static str {
        use nj_platform::i18n::msg;
        match self {
            Self::None => msg::jellyfin_user_segment_none(),
            Self::Ask => msg::jellyfin_user_segment_ask(),
            Self::Skip => msg::jellyfin_user_segment_skip(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SegmentActions {
    intro: SegmentAction,
    preview: SegmentAction,
    recap: SegmentAction,
    commercial: SegmentAction,
    outro: SegmentAction,
}

impl Default for SegmentActions {
    fn default() -> Self {
        Self::STOCK_DEFAULT
    }
}

impl SegmentActions {
    pub(crate) const STOCK_DEFAULT: Self = Self {
        intro: SegmentAction::Ask, preview: SegmentAction::None, recap: SegmentAction::None,
        commercial: SegmentAction::None, outro: SegmentAction::Ask,
    };
    pub(crate) fn get(self, kind: SegmentKind) -> SegmentAction {
        match kind {
            SegmentKind::Intro => self.intro,
            SegmentKind::Preview => self.preview,
            SegmentKind::Recap => self.recap,
            SegmentKind::Commercial => self.commercial,
            SegmentKind::Outro => self.outro,
        }
    }

    pub(crate) fn with(mut self, kind: SegmentKind, action: SegmentAction) -> Self {
        match kind {
            SegmentKind::Intro => self.intro = action,
            SegmentKind::Preview => self.preview = action,
            SegmentKind::Recap => self.recap = action,
            SegmentKind::Commercial => self.commercial = action,
            SegmentKind::Outro => self.outro = action,
        }
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SegmentTarget {
    pub(crate) sid: crate::catalog::ServerId,
    pub(crate) binding: super::music::Binding,
    pub(crate) kind: SegmentKind,
}

impl SegmentTarget {
    pub(crate) fn current(self) -> SegmentAction {
        if super::music::binding(self.sid) != Some(self.binding) { return SegmentActions::default().get(self.kind); }
        super::store::current_segment_actions().get(self.kind)
    }

    pub(crate) fn change(self, action: SegmentAction) -> bool {
        let Ok(session) = super::signed_in::SignedIn::capture(self.sid) else { return false; };
        if session.binding() != self.binding || !session.is_current() { return false; }
        let Some(client) = crate::catalog::client_for(self.sid) else { return false; };
        super::store::set_segment_action(&client.origin().server_url(), &session.user, self.kind, action)
    }

    pub(crate) fn write(self, c: &mut nj_machine::machine::Canon) {
        c.u32(self.sid.raw().into()).u32(self.binding.0).u32(self.binding.1).u8(self.kind as u8);
    }
}

pub(crate) fn capture_segment_actions(sid: crate::catalog::ServerId) -> SegmentActions {
    if crate::catalog::current_server() != sid { return SegmentActions::default(); }
    let Some(client) = crate::catalog::client_for(sid).filter(|client| client.jf().is_some()) else {
        return SegmentActions::default();
    };
    super::store::segment_actions(&client.origin().server_url(), &client.current_token())
}

pub(crate) fn capture_next_video_overlay(sid: crate::catalog::ServerId) -> Option<bool> {
    if crate::catalog::current_server() != sid { return None; }
    let client = crate::catalog::client_for(sid).filter(|client| client.jf().is_some())?;
    super::store::next_video_overlay(&client.origin().server_url(), &client.current_token())
}

/// A browser-style bitrate cap combines with the existing native route ladder. It never
/// expands an explicit lower native quality or weakens the device raster capability.
pub(crate) fn limit_video_bitrate(ceiling: Option<crate::catalog::Ceiling>, quality: Option<VideoBitrate>,
    max_w: u32, max_h: u32) -> Option<crate::catalog::Ceiling> {
    let Some(kbps) = quality.and_then(VideoBitrate::max_kbps) else { return ceiling; };
    let mut ceiling = ceiling.unwrap_or(crate::catalog::Ceiling {
        max_kbps: kbps, max_w: i64::from(max_w), max_h: i64::from(max_h),
    });
    ceiling.max_kbps = ceiling.max_kbps.min(kbps);
    Some(ceiling)
}

#[cfg(test)]
mod bitrate_tests {
    use super::*;
    use crate::catalog::{Ceiling, probe::Location};

    #[test]
    fn stock_playback_rate_list_is_filtered_by_the_exact_video_stream() {
        let rates = |kbps, codec| VideoBitrate::playback_options(kbps, codec)
            .into_iter().map(|rate| rate.0).collect::<Vec<_>>();
        assert_eq!(rates(2_000, "h264"), [0, 3_000, 1_500, 720, 420]);
        assert_eq!(rates(10_000, "hevc"), [0, 20_000, 15_000, 10_000, 8_000, 6_000, 4_000, 3_000, 1_500, 720, 420]);
        assert_eq!(rates(0, "h264"), VideoBitrate::OPTIONS.map(|rate| rate.0));
    }

    #[test]
    fn exact_stock_caps_keep_stable_codes_and_round_trip_the_quality_preference() {
        use crate::catalog::session::PlaybackQuality;
        for rate in VideoBitrate::OPTIONS[1..].iter().copied() {
            let quality = PlaybackQuality::Stock(rate);
            assert_eq!(PlaybackQuality::from_code(quality.code()), quality);
            assert_eq!(serde_json::from_str::<PlaybackQuality>(&serde_json::to_string(&quality).unwrap()).unwrap(), quality);
        }
        assert_eq!(PlaybackQuality::Original.code(), 1);
        assert_eq!(PlaybackQuality::P480.code(), 6);
        assert_eq!(PlaybackQuality::from_code(255), PlaybackQuality::Original);
    }

    #[test]
    fn stock_network_bitrate_choices_are_distinct_and_only_reduce_the_native_ceiling() {
        assert_eq!(VideoBitrate::OPTIONS.map(|choice| choice.0),
            [0,120000,80000,60000,40000,20000,15000,10000,8000,6000,4000,3000,1500,720,420]);
        let home = VideoBitrate(20000);
        let remote = VideoBitrate(1500);
        let rates = VideoBitrates::default().with(VideoNetwork::Home, home).with(VideoNetwork::Internet, remote);
        assert_eq!(rates.get(VideoNetwork::for_location(Some(Location::Local))), Some(home));
        assert_eq!(rates.get(VideoNetwork::for_location(Some(Location::Remote))), Some(remote));
        assert_eq!(rates.get(VideoNetwork::for_location(None)), Some(remote));
        let base = Ceiling { max_kbps:4000, max_w:1280, max_h:720 };
        let cap = limit_video_bitrate(Some(base), Some(remote), 3840, 2160).unwrap();
        assert_eq!((cap.max_kbps, cap.max_w, cap.max_h), (1500,1280,720));
        let cap = limit_video_bitrate(Some(base), Some(home), 3840, 2160).unwrap();
        assert_eq!((cap.max_kbps, cap.max_w, cap.max_h), (4000,1280,720));
        let cap = limit_video_bitrate(None, Some(home), 3840, 2160).unwrap();
        assert_eq!((cap.max_kbps, cap.max_w, cap.max_h), (20000,3840,2160));
        assert!(limit_video_bitrate(None, Some(VideoBitrate::default()), 3840, 2160).is_none());
        assert_eq!(serde_json::from_str::<VideoBitrate>("999").unwrap(), VideoBitrate::default());
    }
}

/// The independent signed-account-local choices displayed on the native Playback form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct AccountPlaybackDraft {
    pub(crate) channels: AudioChannels,
    pub(crate) skips: SkipLengths,
    pub(crate) bitrates: VideoBitrates,
    pub(crate) segments: SegmentActions,
    pub(crate) next_overlay: Option<bool>,
}

impl AccountPlaybackDraft {
    pub(crate) fn current() -> Self {
        super::store::current_account_playback_preferences()
    }

    pub(crate) fn save(self, sid: crate::catalog::ServerId, binding: super::music::Binding) -> bool {
        let Ok(seat) = super::signed_in::SignedIn::capture(sid) else { return false; };
        if seat.binding() != binding || !seat.is_current() { return false; }
        let Some(client) = crate::catalog::client_for(sid) else { return false; };
        super::store::set_account_playback_preferences(&client.origin().server_url(), &seat.user, self)
    }
}
