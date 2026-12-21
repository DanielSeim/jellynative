//! The account page follows the stock LG NativeShell's settings navigation. Account mutations
//! use captured identity work requests; neither a password nor a Quick Connect code is recorded.

mod preview;
use crate::catalog::session::{SubtitleBurnMode, SubtitleBurnOptions, SubtitleLinePosition, SubtitleTextAppearance};
use crate::jf::preferences::{
    AudioPreferences, PreferenceRequest, PreferenceSnapshot, PreferenceUpdate, SubtitleMode,
};
use crate::jf::user_preferences::{Page, Preferences, Request};
use crate::screens::{
    family::{PickerKind, SettingsPage, PreferenceDraftTarget},
    registry::{
        AccountPreferenceReply, AppFx, AppMsg, PreferenceDraftChoice, ContentArg, ContentReq, HomeTab, LoopReq, MetadataLike,
        PreferenceCmd, SyncPlayLike,
    },
};
use crate::ui::screen::{
    Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable, GroupKind, GroupSpec,
    Hover, Placed, RenderStrategy, Screen, ScreenEvent, Seat, Step, Stop,
};
use crate::ui::{
    Painter, Rect,
    icons::{self, Icon},
    label::{HAlign, Label},
    text_buffer::TextBuffer,
    text_view::TextView,
    theme, widgets,
};
use nj_machine::machine::{
    Canon, Cx, Delivery, Edge, Effects, EntryId, FocusKey, Fx, GroupId, Handled, InputKind,
    InstanceId, Key, LogicalState, Machine, MachineId, TextEdit,
};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;

pub(crate) const SHAPE: &str = "NativePreferences{entry:u32,instance:u32,preferences:Preferences,scroll:u32,editing:opt<u32>,field_lengths:[u64;3],pending:bool,result:opt<bool>,account:opt<AudioPreferencesV3{home_libraries:[(bool,bool,opt<u8>)]}>,account_pending:bool,account_failed:bool,home_orientation:opt<u8>,home_layout:opt<[u8;10]>,saving_home:bool,saving_playback:bool,library_order:[u64],groups:[bool],pending_home_focus:opt<(u8,str,bool)>,playback_skip:opt<(u8,u8)>,playback_account_local:opt<(u8,opt<bool>)>,direct_play_draft:opt<u8>,display_language:opt<str>,date_locale:opt<str>,library_page_size:opt<u32>,screensaver:opt<(u8,u32,u32)>,artwork:opt<(bool,bool)>,display_theme:opt<u8>,theme_media:opt<(bool,bool)>,network_bitrates:opt<(opt<u64>,opt<u64>)>,segment_actions:opt<[u8;5]>,video_resolution:opt<(u8,bool)>,transcode_codecs:opt<(u8,u8,bool,bool)>,subtitle_draft:opt<(str,str,u8,u8,u8,bool,bool,u8,u8,u8,u8,u8,opt<u8>)>,can_transcode_video:bool,saving_subtitles:bool,preview_subtitles:bool}";
const HEADER: GroupId = GroupId(1);
const BODY: GroupId = GroupId(2);
const BACK: u32 = 1;
const HOME: u32 = 2;
const GROUP: u32 = 3;
const SEARCH: u32 = 4;
const ACCOUNT: u32 = 5;
const PLAYER: u32 = 7;
const ROW: u32 = 16;
const FIELD: u32 = 64;
const SUBMIT: u32 = 68;
const HOME_FIXED_ROWS: usize = 12;
const HOME_ORDER_TOP: f32 = 2383.0;
const HOME_ORDER_ROW: f32 = 90.7;
const HEADER_FRAME: Rect = Rect::new(0.0, 0.0, 1920.0, 117.0);
const BODY_CLIP: Rect = Rect::new(0.0, 117.0, 1920.0, 963.0);

#[derive(Clone, Copy)]
enum Action {
    Page(Page),
    Settings(SettingsPage),
    DefaultTrack,
    RememberAudio,
    RememberSubtitle,
    AutoNextEpisode,
    NextVideoOverlay,
    EpisodeHomeImages,
    DetailBackdrops,
    NextUpDays,
    LibraryPageSize,
    ScreensaverTime,
    ScreensaverInterval,
    ThemeSongs,
    ThemeVideos,
    FastImageFade,
    BlurHash,
    NextUpRewatch,
    LimitSupportedResolution,
    DtsToggle,
    TruehdToggle,
    HidePlayed,
    HomeLibrary(usize),
    HomeMedia(usize),
    HomeLanding(usize, crate::jf::home_preferences::LandingTarget),
    HomeOrder(usize, bool),
    HomeGroup(usize),
    SignOut,
    SwitchUser,
    AddUser,
    SaveSubtitles,
    SaveDisplay,
    SaveHome,
    SavePlayback,
    RenderPgs,
    AlwaysBurnSubtitles,
    VerticalSubtitleLine,
    PreviewSubtitles,
}

impl Action {
    fn form_help(self) -> Option<&'static str> {
        match self {
            Self::RememberAudio => Some(msg::jellyfin_user_remember_audio_help()),
            Self::RememberSubtitle => Some(msg::jellyfin_user_remember_subtitle_help()),
            Self::NextVideoOverlay => Some(msg::jellyfin_user_next_video_overlay_help()),
            Self::EpisodeHomeImages => Some(msg::jellyfin_user_episode_home_images_help()),
            Self::DetailBackdrops => Some(msg::jellyfin_user_backdrops_help()),
            Self::NextUpDays => Some(msg::jellyfin_user_next_up_days_help()),
            Self::LibraryPageSize => Some(msg::jellyfin_user_library_page_size_help()),
            Self::ScreensaverTime => Some(msg::jellyfin_user_screensaver_time_help()),
            Self::ScreensaverInterval => Some(msg::jellyfin_user_screensaver_interval_help()),
            Self::ThemeSongs => Some(msg::jellyfin_user_theme_songs_help()),
            Self::ThemeVideos => Some(msg::jellyfin_user_theme_videos_help()),
            Self::FastImageFade => Some(msg::jellyfin_user_fast_image_fade_help()),
            Self::BlurHash => Some(msg::jellyfin_user_blurhash_help()),
            Self::NextUpRewatch => Some(msg::jellyfin_user_next_up_rewatch_help()),
            Self::LimitSupportedResolution => Some(msg::jellyfin_user_limit_supported_resolution_help()),
            Self::DtsToggle => Some(msg::jellyfin_user_enable_dts_help()),
            Self::TruehdToggle => Some(msg::jellyfin_user_enable_truehd_help()),
            Self::Settings(SettingsPage::NativePicker(PickerKind::SubtitleBurn)) => Some(msg::jellyfin_user_burn_subtitles_help()),
            Self::RenderPgs => Some(msg::jellyfin_user_render_pgs_help()),
            Self::AlwaysBurnSubtitles => Some(msg::jellyfin_user_always_burn_subtitles_help()),
            Self::VerticalSubtitleLine => Some(msg::jellyfin_user_subtitle_vertical_position_help()),
            Self::Settings(SettingsPage::NativePicker(PickerKind::SubtitleStyling)) => Some(msg::jellyfin_user_subtitle_styling_auto_help()),
            _ => None,
        }
    }

    fn home_library_index(self) -> Option<usize> {
        match self {
            Self::HomeLibrary(index) | Self::HomeMedia(index) | Self::HomeLanding(index, _) => Some(index),
            _ => None,
        }
    }
}

enum PendingHomeFocus {
    Order { id: String, down: bool },
    Group { id: String },
}

struct MenuRow {
    name: &'static str,
    icon: Icon,
    action: Action,
}

#[derive(Clone, Copy)]
struct PlaybackDraft {
    local: crate::jf::video_preferences::AccountPlaybackDraft,
    install: crate::route::InstallPlaybackDraft,
}

impl PlaybackDraft {
    fn current() -> Self {
        Self { local: crate::jf::video_preferences::AccountPlaybackDraft::current(), install: crate::route::InstallPlaybackDraft::current() }
    }

    fn overlay(self) -> bool {
        self.local.next_overlay.unwrap_or(crate::route::next_episode_mode() == crate::route::NextEpisodeMode::Countdown)
    }

    fn value(self, field: PickerKind, account: Option<&AudioPreferences>) -> Option<super::preferences::Value> {
        use super::preferences::Value;
        Some(match field {
            PickerKind::AudioLanguage => Value::Language(account?.audio_language.clone().unwrap_or_default()),
            PickerKind::VideoAudioChannels => Value::VideoAudioChannels(self.local.channels),
            PickerKind::NetworkBitrate(target) => Value::NetworkBitrate(target, self.local.bitrates.get(target.network).unwrap_or_default()),
            PickerKind::PlaybackSkip(target) => Value::PlaybackSkip(target, self.local.skips.get(target.direction)),
            PickerKind::SegmentAction(target) => Value::SegmentAction(target, self.local.segments.get(target.kind)),
            PickerKind::DirectPlay => Value::DirectPlay(self.install.direct_play),
            PickerKind::VideoResolution => Value::VideoResolution(self.install.resolution),
            PickerKind::PreferredVideoCodec => Value::PreferredVideoCodec(self.install.codecs.video),
            PickerKind::PreferredVideoAudioCodec => Value::PreferredVideoAudioCodec(self.install.codecs.audio),
            _ => return None,
        })
    }

    fn apply(&mut self, field: PickerKind, choice: &PreferenceDraftChoice) {
        match (field, choice) {
            (PickerKind::VideoAudioChannels, PreferenceDraftChoice::VideoAudioChannels(value)) => self.local.channels = *value,
            (PickerKind::NetworkBitrate(target), PreferenceDraftChoice::NetworkBitrate(value)) => self.local.bitrates = self.local.bitrates.with(target.network, *value),
            (PickerKind::PlaybackSkip(target), PreferenceDraftChoice::PlaybackSkip(value)) => self.local.skips = self.local.skips.with(target.direction, *value),
            (PickerKind::SegmentAction(target), PreferenceDraftChoice::SegmentAction(value)) => self.local.segments = self.local.segments.with(target.kind, *value),
            (PickerKind::DirectPlay, PreferenceDraftChoice::DirectPlay(value)) => self.install.direct_play = *value,
            (PickerKind::VideoResolution, PreferenceDraftChoice::VideoResolution(value)) => self.install.resolution = *value,
            (PickerKind::PreferredVideoCodec, PreferenceDraftChoice::PreferredVideoCodec(value)) => self.install.codecs.video = *value,
            (PickerKind::PreferredVideoAudioCodec, PreferenceDraftChoice::PreferredVideoAudioCodec(value)) => self.install.codecs.audio = *value,
            _ => (),
        }
    }
}

struct SubtitleDraft {
    language: String,
    mode: SubtitleMode,
    size: crate::catalog::session::SubtitleSize,
    position: crate::catalog::session::SubtitlePosition,
    burn: SubtitleBurnOptions,
    text: SubtitleTextAppearance,
}

impl SubtitleDraft {
    fn new(prefs: &AudioPreferences) -> Self {
        Self {
            language: prefs.subtitle_language.clone().unwrap_or_default(),
            mode: prefs.subtitle_mode,
            size: crate::route::subtitle_size(),
            position: crate::route::subtitle_position(),
            burn: crate::catalog::session::current_subtitle_burn(),
            text: crate::catalog::session::current_subtitle_text(),
        }
    }

    fn value(&self, field: PickerKind) -> Option<super::preferences::Value> {
        use super::preferences::Value;
        Some(match field {
            PickerKind::SubtitleLanguage => Value::Language(self.language.clone()),
            PickerKind::SubtitleMode => Value::Mode(self.mode),
            PickerKind::SubtitleBurn => Value::SubtitleBurn(self.burn.mode),
            PickerKind::SubtitleWeight => Value::SubtitleWeight(self.text.weight),
            PickerKind::SubtitleColor => Value::SubtitleColor(self.text.color),
            PickerKind::SubtitleStyling => Value::SubtitleStyling(self.text.styling),
            PickerKind::SubtitleShadow => Value::SubtitleShadow(self.text.shadow),
            PickerKind::SubtitleFont => Value::SubtitleFont(self.text.font),
            PickerKind::SubtitleSize => Value::SubtitleSize(self.size),
            PickerKind::SubtitlePosition => Value::SubtitlePosition(self.position),
            _ => return None,
        })
    }

    fn apply(&mut self, field: PickerKind, choice: &PreferenceDraftChoice) {
        match (field, choice) {
            (PickerKind::SubtitleLanguage, PreferenceDraftChoice::Language(value)) => self.language = value.clone(),
            (PickerKind::SubtitleMode, PreferenceDraftChoice::Mode(value)) => self.mode = *value,
            (PickerKind::SubtitleBurn, PreferenceDraftChoice::Burn(value)) => self.burn.mode = *value,
            (PickerKind::SubtitleWeight, PreferenceDraftChoice::Weight(value)) => self.text.weight = *value,
            (PickerKind::SubtitleColor, PreferenceDraftChoice::Color(value)) => self.text.color = *value,
            (PickerKind::SubtitleStyling, PreferenceDraftChoice::Styling(value)) => self.text.styling = *value,
            (PickerKind::SubtitleShadow, PreferenceDraftChoice::Shadow(value)) => self.text.shadow = *value,
            (PickerKind::SubtitleFont, PreferenceDraftChoice::Font(value)) => self.text.font = *value,
            (PickerKind::SubtitleSize, PreferenceDraftChoice::Size(value)) => self.size = *value,
            (PickerKind::SubtitlePosition, PreferenceDraftChoice::Position(value)) => self.position = *value,
            _ => (),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DisplayNumber { LibraryPageSize, NextUpDays, ScreensaverTime, ScreensaverInterval }

impl DisplayNumber {
    fn from_action(action: Action) -> Option<Self> {
        match action {
            Action::LibraryPageSize => Some(Self::LibraryPageSize),
            Action::NextUpDays => Some(Self::NextUpDays),
            Action::ScreensaverTime => Some(Self::ScreensaverTime),
            Action::ScreensaverInterval => Some(Self::ScreensaverInterval),
            _ => None,
        }
    }

    fn value(self, choices: crate::jf::preferences::DisplayPreferences) -> u32 {
        match self {
            Self::LibraryPageSize => u32::from(choices.library_page_size),
            Self::NextUpDays => u32::from(choices.next_up.days),
            Self::ScreensaverTime => choices.screensaver.idle_seconds,
            Self::ScreensaverInterval => choices.screensaver.interval_seconds,
        }
    }

    fn valid(self, value: u32) -> bool {
        use crate::jf::preferences::{DisplayPreferences, ScreensaverPreferences};
        match self {
            Self::LibraryPageSize => value <= u32::from(DisplayPreferences::MAX_PAGE_SIZE),
            Self::NextUpDays => value <= u32::from(crate::jf::home_preferences::NextUp::MAX_DAYS),
            Self::ScreensaverTime => ScreensaverPreferences::IDLE_RANGE.contains(&value),
            Self::ScreensaverInterval => ScreensaverPreferences::INTERVAL_RANGE.contains(&value),
        }
    }

    fn set(self, choices: &mut crate::jf::preferences::DisplayPreferences, value: u32) {
        if !self.valid(value) { return; }
        match self {
            Self::LibraryPageSize => choices.library_page_size = value as u16,
            Self::NextUpDays => choices.next_up.days = value as u16,
            Self::ScreensaverTime => choices.screensaver.idle_seconds = value,
            Self::ScreensaverInterval => choices.screensaver.interval_seconds = value,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DisplayDraft {
    language: nj_platform::i18n::Preference,
    choices: crate::jf::preferences::DisplayPreferences,
}

impl DisplayDraft {
    fn current() -> Self {
        Self { language: nj_platform::i18n::saved_preference(), choices: crate::jf::store::current_display_preferences() }
    }

    fn value(self, field: PickerKind) -> Option<super::preferences::Value> {
        use super::preferences::Value;
        Some(match field {
            PickerKind::DisplayLanguage => Value::DisplayLanguage(self.language),
            PickerKind::Screensaver => Value::Screensaver(self.choices.screensaver.mode),
            PickerKind::DisplayTheme => Value::DisplayTheme(self.choices.theme),
            PickerKind::DateTimeLocale(target) => Value::DateTimeLocale(target, self.choices.date_locale),
            _ => return None,
        })
    }

    fn apply(&mut self, field: PickerKind, choice: &PreferenceDraftChoice) {
        match (field, choice) {
            (PickerKind::DisplayLanguage, PreferenceDraftChoice::DisplayLanguage(language)) => self.language = *language,
            (PickerKind::Screensaver, PreferenceDraftChoice::Screensaver(mode)) => self.choices.screensaver.mode = *mode,
            (PickerKind::DisplayTheme, PreferenceDraftChoice::DisplayTheme(theme)) => self.choices.theme = *theme,
            (PickerKind::DateTimeLocale(_), PreferenceDraftChoice::DateLocale(locale)) => self.choices.date_locale = *locale,
            _ => (),
        }
    }
}

pub(crate) struct PreferencesScreen {
    entry: EntryId,
    instance: InstanceId,
    preferences: Preferences,
    scroll: u32,
    editing: Option<u32>,
    fields: [TextBuffer; 3],
    receipt: Option<std::sync::mpsc::Receiver<bool>>,
    result: Option<bool>,
    account: Option<(PreferenceRequest, PreferenceSnapshot)>,
    account_receipt: Option<std::sync::mpsc::Receiver<AccountPreferenceReply>>,
    account_failed: bool,
    pending_home_focus: Option<PendingHomeFocus>,
    refresh_home_on_receipt: bool,
    subtitle_draft: Option<SubtitleDraft>,
    display_draft: Option<DisplayDraft>,
    home_draft: Option<crate::jf::home_preferences::HomeLocalDraft>,
    account_preview: Option<crate::jf::preferences::PreferenceSnapshot>,
    saving_home: bool,
    playback_draft: Option<PlaybackDraft>,
    saving_playback: bool,
    saving_subtitles: bool,
    preview_subtitles: bool,
    preview_raster: preview::Preview,
}

impl PreferencesScreen {
    pub(crate) fn new(entry: EntryId, instance: InstanceId, preferences: Preferences) -> Self {
        let display_draft = (preferences.page == Page::Display).then(DisplayDraft::current);
        let home_draft = (preferences.page == Page::Home).then(crate::jf::home_preferences::HomeLocalDraft::current);
        let playback_draft = (preferences.page == Page::Playback).then(PlaybackDraft::current);
        Self {
            entry,
            instance,
            preferences,
            scroll: 0,
            editing: None,
            fields: std::array::from_fn(|_| TextBuffer::new(String::new(), 0)),
            receipt: None,
            result: None,
            account: None,
            account_receipt: None,
            account_failed: false,
            pending_home_focus: None,
            refresh_home_on_receipt: false,
            subtitle_draft: None,
            display_draft,
            home_draft,
            account_preview: None,
            saving_home: false,
            playback_draft,
            saving_playback: false,
            saving_subtitles: false,
            preview_subtitles: false,
            preview_raster: preview::Preview::default(),
        }
    }
    fn key(&self, elem: u32) -> FocusKey<u32> {
        FocusKey {
            entry: self.entry,
            elem,
        }
    }
    fn title(&self) -> &str {
        match self.preferences.page {
            Page::Root => msg::settings_title(),
            Page::Profile => &self.preferences.name,
            Page::QuickConnect => msg::jellyfin_user_quick_connect(),
            Page::Display => msg::jellyfin_user_display(),
            Page::Controls => msg::jellyfin_user_controls(),
            Page::Playback => msg::jellyfin_user_playback(),
            Page::Subtitles => msg::jellyfin_user_subtitles(),
            Page::Home => msg::browse_chrome_home(),
        }
    }
    fn rows(&self) -> Vec<MenuRow> {
        let row = |name, icon, action| MenuRow { name, icon, action };
        match self.preferences.page {
            Page::Root => vec![
                row(
                    msg::jellyfin_user_profile(),
                    Icon::User,
                    Action::Page(Page::Profile),
                ),
                row(
                    msg::jellyfin_user_quick_connect(),
                    Icon::Phone,
                    Action::Page(Page::QuickConnect),
                ),
                row(
                    msg::jellyfin_user_display(),
                    Icon::LibraryTv,
                    Action::Page(Page::Display),
                ),
                row(
                    msg::browse_chrome_home(),
                    Icon::Home,
                    Action::Page(Page::Home),
                ),
                row(
                    msg::jellyfin_user_playback(),
                    Icon::Play,
                    Action::Page(Page::Playback),
                ),
                row(
                    msg::jellyfin_user_subtitles(),
                    Icon::Cc,
                    Action::Page(Page::Subtitles),
                ),
                row(
                    msg::jellyfin_user_controls(),
                    Icon::SettingsGear,
                    Action::Page(Page::Controls),
                ),
                row(msg::jellyfin_user_switch(), Icon::User, Action::SwitchUser),
                row(msg::jellyfin_user_add(), Icon::User, Action::AddUser),
                row(
                    msg::jellyfin_user_sign_out(),
                    Icon::LockOpen,
                    Action::SignOut,
                ),
                row(
                    msg::jellyfin_user_privacy(),
                    Icon::LockBadgeAlert,
                    Action::Settings(SettingsPage::Privacy),
                ),
                row(
                    msg::jellyfin_user_legal(),
                    Icon::Info,
                    Action::Settings(SettingsPage::Legal),
                ),
                row(
                    msg::jellyfin_user_about(),
                    Icon::Info,
                    Action::Settings(SettingsPage::About),
                ),
            ],
            Page::Display => vec![
                row(msg::jellyfin_user_display_language(), Icon::SettingsGear,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::DisplayLanguage))),
                row(msg::jellyfin_user_date_locale(), Icon::SettingsGear,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::DateTimeLocale(crate::jf::preferences::DateLocaleTarget {
                        sid: self.preferences.sid, binding: self.preferences.binding,
                    })))),
                row(msg::jellyfin_user_theme(), Icon::SettingsGear,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::DisplayTheme))),
                row(msg::jellyfin_user_screensaver(), Icon::SettingsGear,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::Screensaver))),
                row(msg::jellyfin_user_screensaver_time(), Icon::SettingsGear, Action::ScreensaverTime),
                row(msg::jellyfin_user_screensaver_interval(), Icon::SettingsGear, Action::ScreensaverInterval),
                row(msg::jellyfin_user_theme_songs(), Icon::Check, Action::ThemeSongs),
                row(msg::jellyfin_user_theme_videos(), Icon::Check, Action::ThemeVideos),
                row(msg::jellyfin_user_fast_image_fade(), Icon::Check, Action::FastImageFade),
                row(msg::jellyfin_user_blurhash(), Icon::Check, Action::BlurHash),
                row(msg::jellyfin_user_library_page_size(), Icon::SettingsGear, Action::LibraryPageSize),
                row(msg::jellyfin_user_backdrops(), Icon::Check, Action::DetailBackdrops),
                row(msg::jellyfin_user_next_up_days(), Icon::SettingsGear, Action::NextUpDays),
                row(msg::jellyfin_user_next_up_rewatch(), Icon::Check, Action::NextUpRewatch),
                row(msg::jellyfin_user_episode_home_images(), Icon::Check, Action::EpisodeHomeImages),
                row(msg::jellyfin_user_save_settings(), Icon::Check, Action::SaveDisplay),
            ],
            Page::Home => std::iter::once(row(msg::jellyfin_user_home_orientation(), Icon::Home,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::HomeOrientation))))
                .chain(std::iter::once(row(msg::jellyfin_user_home_hide_played(), Icon::Check, Action::HidePlayed)))
                .chain((0..10).map(|slot| row(msg::jellyfin_user_home_section(), Icon::Home,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::HomeSection(slot))))))
                .chain(self.home_libraries().iter().enumerate().flat_map(|(index, _)| [
                    row(msg::jellyfin_user_home_library_order(), Icon::ChevronUp, Action::HomeOrder(index, false)),
                    row(msg::jellyfin_user_home_library_order(), Icon::ChevronDown, Action::HomeOrder(index, true)),
                ]))
                .chain(self.home_libraries().iter().enumerate().flat_map(|(index, library)| {
                    let included = self.account_prefs().is_some_and(|prefs| prefs.library_in_my_media(&library.id));
                    [
                        library.supports_media.then(|| row(msg::jellyfin_user_home_library_my_media(), Icon::Check, Action::HomeMedia(index))),
                        (library.supports_latest && (!library.supports_media || included)).then(|| row(
                            msg::jellyfin_user_home_library_visible(), Icon::Check, Action::HomeLibrary(index))),
                        library.landing_kind.map(|kind| row(msg::jellyfin_user_library_landing(), Icon::Home,
                            Action::HomeLanding(index, crate::jf::home_preferences::LandingTarget {
                                sid: self.preferences.sid, binding: self.preferences.binding,
                                library: library.key, kind,
                            }))),
                    ].into_iter().flatten()
                }))
                .chain((0..self.grouping_options().len()).map(|index| row(
                    msg::jellyfin_user_home_library_folders(), Icon::Check, Action::HomeGroup(index))))
                .chain(std::iter::once(row(msg::jellyfin_user_save_settings(), Icon::Check, Action::SaveHome)))
                .collect(),
            Page::Controls => vec![
                row(
                    msg::settings_playback_skip_interval(),
                    Icon::BackArrow,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::SkipInterval)),
                ),
                row(
                    msg::settings_playback_instant_dpad_seeking(),
                    Icon::BackArrow,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::InstantDpadSeeking)),
                ),
                row(
                    msg::settings_playback_episode_navigation(),
                    Icon::BackArrow,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::EpisodeNavigation)),
                ),
                row(
                    msg::jellyfin_user_root_back(),
                    Icon::BackArrow,
                    Action::Settings(SettingsPage::RootBack),
                ),
            ],
            Page::Playback => vec![
                row(msg::jellyfin_user_channels_title(), Icon::LibraryMusic,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::VideoAudioChannels))),
                row(
                    msg::jellyfin_settings_audio_language(),
                    Icon::LibraryMusic,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::AudioLanguage)),
                ),
                row(
                    msg::jellyfin_settings_default_track(),
                    Icon::LibraryMusic,
                    Action::DefaultTrack,
                ),
                row(msg::jellyfin_settings_home_quality(), Icon::Play,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::NetworkBitrate(crate::jf::video_preferences::BitrateTarget {
                        sid: self.preferences.sid, binding: self.preferences.binding,
                        network: crate::jf::video_preferences::VideoNetwork::Home,
                    })))),
                row(msg::jellyfin_settings_internet_quality(), Icon::Play,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::NetworkBitrate(crate::jf::video_preferences::BitrateTarget {
                        sid: self.preferences.sid, binding: self.preferences.binding,
                        network: crate::jf::video_preferences::VideoNetwork::Internet,
                    })))),
                row(msg::jellyfin_user_maximum_video_resolution(), Icon::LibraryMovie,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::VideoResolution))),
                row(msg::jellyfin_user_limit_supported_resolution(), Icon::Check, Action::LimitSupportedResolution),
                row(msg::jellyfin_user_skip_forward(), Icon::FastForward,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::PlaybackSkip(crate::jf::video_preferences::SkipTarget {
                        sid: self.preferences.sid, binding: self.preferences.binding,
                        direction: crate::jf::video_preferences::SkipDirection::Forward,
                    })))),
                row(msg::jellyfin_user_skip_back(), Icon::Rewind,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::PlaybackSkip(crate::jf::video_preferences::SkipTarget {
                        sid: self.preferences.sid, binding: self.preferences.binding,
                        direction: crate::jf::video_preferences::SkipDirection::Back,
                    })))),
            ].into_iter().chain(crate::jf::video_preferences::SegmentKind::ALL.into_iter().map(|kind| row(
                kind.label(), Icon::FastForward,
                Action::Settings(SettingsPage::NativePicker(PickerKind::SegmentAction(crate::jf::video_preferences::SegmentTarget {
                    sid: self.preferences.sid, binding: self.preferences.binding, kind,
                }))))))
            .chain([
                row(
                    msg::settings_playback_direct_play(),
                    Icon::Play,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::DirectPlay)),
                ),
                row(msg::jellyfin_user_auto_next_episode(), Icon::Check, Action::AutoNextEpisode),
                row(msg::jellyfin_user_remember_audio(), Icon::Check, Action::RememberAudio),
                row(msg::jellyfin_user_remember_subtitle(), Icon::Check, Action::RememberSubtitle),
                row(msg::jellyfin_user_next_video_overlay(), Icon::Check, Action::NextVideoOverlay),
                row(msg::jellyfin_user_enable_dts(), Icon::Check, Action::DtsToggle),
                row(msg::jellyfin_user_enable_truehd(), Icon::Check, Action::TruehdToggle),
                row(msg::jellyfin_user_preferred_video_codec(), Icon::Play,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::PreferredVideoCodec))),
                row(msg::jellyfin_user_preferred_audio_codec(), Icon::LibraryMusic,
                    Action::Settings(SettingsPage::NativePicker(PickerKind::PreferredVideoAudioCodec))),
                row(msg::jellyfin_user_save_settings(), Icon::Check, Action::SavePlayback),
            ]).collect(),
            Page::Subtitles => {
                let mut rows = vec![
                    row(msg::jellyfin_settings_subtitle_language(), Icon::Cc,
                        Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleLanguage))),
                    row(msg::jellyfin_settings_subtitle_mode(), Icon::Cc,
                        Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleMode))),
                ];
                // Until the signed account has arrived, leave only the two fixed rows in the
                // focus graph so an async permission result cannot change a focused action.
                if self.subtitle_draft.is_none() { return rows; }
                if self.can_transcode_video() {
                    rows.push(row(msg::jellyfin_user_burn_subtitles(), Icon::Cc,
                        Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleBurn))));
                }
                if self.subtitle_burn().mode == SubtitleBurnMode::Auto {
                    rows.push(row(msg::jellyfin_user_render_pgs(), Icon::Check, Action::RenderPgs));
                }
                rows.extend([
                    row(msg::jellyfin_user_always_burn_subtitles(), Icon::Check, Action::AlwaysBurnSubtitles),
                    row(msg::jellyfin_user_subtitle_styling(), Icon::Cc,
                        Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleStyling))),
                    row(msg::jellyfin_user_subtitle_text_size(), Icon::Cc,
                        Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleSize))),
                    row(msg::jellyfin_user_subtitle_text_weight(), Icon::Cc,
                        Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleWeight))),
                    row(msg::jellyfin_user_subtitle_font(), Icon::Cc,
                        Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleFont))),
                    row(msg::jellyfin_user_subtitle_text_color(), Icon::Cc,
                        Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleColor))),
                    row(msg::jellyfin_user_subtitle_shadow(), Icon::Cc,
                        Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleShadow))),
                    row(msg::jellyfin_user_subtitle_vertical_position(), Icon::Cc, Action::VerticalSubtitleLine),
                    row(msg::jellyfin_user_subtitle_preview(), Icon::Check, Action::PreviewSubtitles),
                    row(msg::jellyfin_user_save_settings(), Icon::Check, Action::SaveSubtitles),
                ]);
                rows
            }
            _ => Vec::new(),
        }
    }
    fn header_keys<H: SyncPlayLike>(&self, cx: &Cx<'_, H>) -> Vec<u32> {
        let mut keys = vec![BACK, HOME];
        if H::syncplay(cx).access != crate::jf::syncplay::Access::Denied { keys.push(GROUP); }
        if H::music_player_available(cx) { keys.push(PLAYER); }
        keys.extend([SEARCH, ACCOUNT]);
        keys
    }
    fn keys(&self) -> Vec<u32> {
        match self.preferences.page {
            Page::QuickConnect => vec![FIELD, SUBMIT],
            Page::Profile => vec![FIELD, FIELD + 1, FIELD + 2, SUBMIT],
            _ => (ROW..ROW + self.rows().len() as u32).collect(),
        }
    }
    fn rect<H: SyncPlayLike>(&self, elem: u32, cx: &Cx<'_, H>) -> Option<Rect> {
        if self.header_keys(cx).contains(&elem) {
            let search = widgets::TvLibraryChrome::SEARCH_FRAME;
            let account = widgets::TvLibraryChrome::ACCOUNT_FRAME;
            return Some(match elem {
                BACK => Rect::new(30.0, 22.0, 75.0, 75.0),
                HOME => Rect::new(120.0, 22.0, 75.0, 75.0),
                GROUP => widgets::TvLibraryChrome::auxiliary_frame(search, 1 + u32::from(H::music_player_available(cx))),
                PLAYER => widgets::TvLibraryChrome::auxiliary_frame(search, 1),
                SEARCH => search,
                _ if self.preferences.page == Page::Root => account.scaled(1.3),
                _ => account,
            });
        }
        if !self.keys().contains(&elem) {
            return None;
        }
        if self.preferences.page == Page::Home {
            if self.rows().get((elem - ROW) as usize).is_some_and(|row| matches!(row.action, Action::SaveHome)) {
                return Some(Rect::new(231.0, self.form_y((elem - ROW) as usize) - self.scroll as f32, 1458.0, 85.0));
            }
            if let Some(Action::HomeOrder(index, down)) = elem.checked_sub(ROW)
                .and_then(|index| self.rows().get(index as usize).map(|row| row.action)) {
                let x = if down { 1599.36 } else { 1508.64 };
                return Some(Rect::new(x, HOME_ORDER_TOP + HOME_ORDER_ROW * index as f32 + 7.8 - self.scroll as f32, 75.0, 75.0));
            }
        }
        if matches!(self.preferences.page, Page::Subtitles | Page::Display | Page::Playback) {
            let index = (elem - ROW) as usize;
            let action = self.rows().get(index)?.action;
            let height = match action {
                Action::SaveSubtitles | Action::SaveDisplay | Action::SaveHome | Action::SavePlayback => 85.0,
                Action::RenderPgs | Action::AlwaysBurnSubtitles | Action::PreviewSubtitles => 76.0,
                _ => 68.0,
            };
            return Some(Rect::new(231.0, self.form_y(index) - self.scroll as f32, 1458.0, height));
        }
        match self.preferences.page {
            Page::QuickConnect => Some(if elem == FIELD {
                Rect::new(63.0, 490.0, 1458.0, 64.0)
            } else {
                Rect::new(63.0, 602.0, 1458.0, 85.0)
            }),
            Page::Profile => Some(if elem == SUBMIT {
                Rect::new(231.0, 953.0, 1458.0, 85.0)
            } else {
                Rect::new(231.0, 481.0 + (elem - FIELD) as f32 * 157.5, 1458.0, 65.0)
            }),
            Page::Root => {
                let index = (elem - ROW) as f32;
                let y = if index < 7.0 {
                    360.0 + index * 76.0
                } else {
                    1052.0 + (index - 7.0) * 76.0
                };
                Some(Rect::new(231.0, y - self.scroll as f32, 1458.0, 76.0))
            }
            _ => Some(Rect::new(
                231.0,
                self.form_y((elem - ROW) as usize) - self.scroll as f32,
                1458.0,
                68.0,
            )),
        }
    }
    fn form_y(&self, index: usize) -> f32 {
        if self.preferences.page == Page::Playback {
            match index {
                0 => 377.0,
                1 => 537.0,
                2 => 697.0,
                _ => 1086.0 + (index - 3) as f32 * 158.0
                    + if index >= 9 { 90.0 } else { 0.0 }
                    + if index >= 15 { 90.0 } else { 0.0 }
                    + if index >= 19 { 90.0 } else { 0.0 }
                    - if index >= 16 { 45.5 } else { 0.0 }
                    - if index >= 17 { 9.5 } else { 0.0 }
                    - if index >= 18 { 9.5 } else { 0.0 },
            }
        } else if self.preferences.page == Page::Home {
            match index {
                0 => 377.0,
                1 => 530.5,
                2..=11 => 716.0 + (index - 2) as f32 * 158.0,
                _ => {
                    let start = HOME_FIXED_ROWS + 2 * self.home_libraries().len();
                    let mut y = HOME_ORDER_TOP + HOME_ORDER_ROW * self.home_libraries().len() as f32 + 190.0;
                    if index < start { return HOME_ORDER_TOP + HOME_ORDER_ROW * ((index - HOME_FIXED_ROWS) / 2) as f32; }
                    let mut previous = None;
                    let mut previous_landing = false;
                    let mut previous_group = false;
                    for row in self.rows().iter().skip(start).take(index - start + 1) {
                        if matches!(row.action, Action::SaveHome) { y += 180.0; break; }
                        let library = row.action.home_library_index();
                        let landing = matches!(row.action, Action::HomeLanding(_, _));
                        let group = matches!(row.action, Action::HomeGroup(_));
                        if group {
                            y += if previous_group { 77.0 } else if previous.is_some() { 278.0 } else { 135.0 };
                        } else if previous.is_some() {
                            y += if previous == library {
                                if landing { 134.0 } else { 76.0 }
                            } else if previous_landing { 242.0 } else { 218.0 };
                        }
                        previous = library;
                        previous_landing = landing;
                        previous_group = group;
                    }
                    y
                },
            }
        } else if self.preferences.page == Page::Display {
            match index {
                0 => 377.0,
                1 => 580.0,
                2 => 850.0,
                3 => 1008.0,
                4 => 1166.5,
                5 => 1367.2,
                6 => 1567.9,
                7 => 1725.9,
                8 => 2039.9,
                9 => 2197.9,
                10 => 2511.9,
                _ => 2669.9 + (index - 11) as f32 * 158.0,
            }
        } else if self.preferences.page == Page::Subtitles {
            let pgs_height = if self.subtitle_burn().mode == SubtitleBurnMode::Auto { 160.0 } else { 0.0 };
            let after_burn = if self.can_transcode_video() { 973.0 } else { 775.0 };
            let appearance = after_burn + pgs_height + 570.2 + self.subtitle_sample_height();
            match self.rows().get(index).map(|row| row.action) {
                Some(Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleLanguage))) => 377.0,
                Some(Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleMode))) => 537.0,
                Some(Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleBurn))) => 775.0,
                Some(Action::RenderPgs) => after_burn,
                Some(Action::AlwaysBurnSubtitles) => after_burn + pgs_height,
                Some(Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleStyling))) => appearance,
                Some(Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleSize))) => appearance + 228.0,
                Some(Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleWeight))) => appearance + 386.0,
                Some(Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleFont))) => appearance + 544.0,
                Some(Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleColor))) => appearance + 702.0,
                Some(Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleShadow))) => appearance + 860.0,
                Some(Action::VerticalSubtitleLine) => appearance + 1018.0,
                Some(Action::PreviewSubtitles) => appearance + 1192.0,
                Some(Action::SaveSubtitles) => appearance + 1308.0,
                _ => 377.0,
            }
        } else {
            377.0 + index as f32 * 158.0
        }
    }

    fn account_page(&self) -> bool {
        matches!(self.preferences.page, Page::Playback | Page::Subtitles | Page::Home)
    }

    fn playback(&self) -> PlaybackDraft { self.playback_draft.unwrap_or_else(PlaybackDraft::current) }

    fn effective_account(&self) -> Option<&crate::jf::preferences::PreferenceSnapshot> {
        self.account_preview.as_ref().or_else(|| self.account.as_ref().map(|(_, snapshot)| snapshot))
    }

    fn account_prefs(&self) -> Option<&AudioPreferences> {
        self.effective_account().map(|snapshot| &snapshot.preferences)
    }

    fn home_libraries(&self) -> &[crate::jf::preferences::HomeLibrary] {
        self.effective_account().map_or(&[], |snapshot| snapshot.home_libraries.as_slice())
    }

    fn grouping_options(&self) -> &[crate::jf::preferences::GroupingOption] {
        self.effective_account().map_or(&[], |snapshot| snapshot.grouping_options.as_slice())
    }

    fn home_landing(&self, target: crate::jf::home_preferences::LandingTarget) -> crate::jf::home_preferences::Landing {
        self.home_draft.as_ref().map_or_else(|| target.current(), |draft| draft.landing(target))
    }

    fn home_picker_value(&self, field: PickerKind) -> Option<super::preferences::Value> {
        use super::preferences::Value;
        let draft = self.home_draft.as_ref()?;
        Some(match field {
            PickerKind::HomeOrientation => Value::HomeOrientation(draft.orientation),
            PickerKind::HomeSection(slot) => Value::HomeSection(slot, *draft.layout.0.get(slot as usize)?),
            PickerKind::LibraryLanding(target) => Value::LibraryLanding(target, draft.landing(target)),
            _ => return None,
        })
    }

    fn apply_home_choice(&mut self, field: PickerKind, choice: &PreferenceDraftChoice) {
        let Some(draft) = &mut self.home_draft else { return; };
        match (field, choice) {
            (PickerKind::HomeOrientation, PreferenceDraftChoice::HomeOrientation(value)) => draft.orientation = Some(*value),
            (PickerKind::HomeSection(slot), PreferenceDraftChoice::HomeSection(value)) => {
                if let Some(section) = draft.layout.0.get_mut(slot as usize) { *section = *value; }
            }
            (PickerKind::LibraryLanding(target), PreferenceDraftChoice::LibraryLanding(value)) => draft.select_landing(target, *value),
            _ => (),
        }
    }

    fn subtitle_line_row(&self) -> Option<u32> {
        if self.preferences.page != Page::Subtitles { return None; }
        self.rows().iter().position(|row| matches!(row.action, Action::VerticalSubtitleLine)).map(|index| ROW + index as u32)
    }

    fn subtitle_preview_style(&self) -> Option<crate::player::text_style::TextStyle> {
        self.subtitle_draft.as_ref().map(|draft| crate::player::text_style::TextStyle {
            size: draft.size, position: draft.position, appearance: draft.text,
        })
    }

    fn subtitle_sample_height(&self) -> f32 {
        use crate::catalog::session::SubtitleFont;
        let Some(style) = self.subtitle_preview_style() else { return 149.44 };
        let face = 36.72 * style.scale();
        let average_width = match style.appearance.font {
            SubtitleFont::Typewriter | SubtitleFont::Console => 0.60,
            SubtitleFont::Default | SubtitleFont::Cursive => 0.43,
            SubtitleFont::Print | SubtitleFont::Casual => 0.48,
            SubtitleFont::SmallCaps => 0.55,
        };
        let columns = msg::jellyfin_user_subtitle_preview_text().chars().count() as f32;
        let lines = (columns * face * average_width / 1312.0).ceil().max(1.0);
        99.875 + 1.35 * face * lines
    }

    fn preview_panel_visible(&self) -> bool {
        self.preview_subtitles || self.rows().iter().enumerate().any(|(index, row)| {
            let y = self.form_y(index) - self.scroll as f32;
            let rect = match row.action {
                Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleStyling)) => {
                    let height = self.subtitle_sample_height();
                    Rect::new(231.0, y-268.6-height, 1458.0, height)
                },
                Action::VerticalSubtitleLine => Rect::new(231.0, y, 1458.0, 76.0),
                _ => return false,
            };
            rect.intersect(BODY_CLIP).h > 0.0
        })
    }

    fn subtitle_text(&self) -> SubtitleTextAppearance {
        self.subtitle_draft.as_ref().map_or_else(crate::catalog::session::current_subtitle_text, |draft| draft.text)
    }

    fn subtitle_line(&self) -> SubtitleLinePosition {
        self.subtitle_draft.as_ref().map_or_else(|| crate::catalog::session::current_subtitle_text().effective_line(crate::route::subtitle_position()),
            |draft| draft.text.effective_line(draft.position))
    }

    fn set_subtitle_line<H: SyncPlayLike>(&mut self, line: SubtitleLinePosition, fx: &mut Effects<'_, H>) {
        if self.saving_subtitles { return; }
        if let Some(draft) = &mut self.subtitle_draft {
            draft.text.line_position = Some(line);
            draft.position = line.legacy_position();
            self.result = None;
            fx.invalidate(Provenance::Input);
        }
    }

    fn can_transcode_video(&self) -> bool {
        self.account.as_ref().is_some_and(|(_, snapshot)| snapshot.can_transcode_video)
    }

    fn subtitle_burn(&self) -> SubtitleBurnOptions {
        self.subtitle_draft.as_ref().map_or_else(crate::catalog::session::current_subtitle_burn, |draft| draft.burn)
    }

    fn open_draft_picker<H: SyncPlayLike>(&self, field: PickerKind, fx: &mut Effects<'_, H>) {
        if self.saving_subtitles || self.saving_home || self.saving_playback || self.receipt.is_some() { return; }
        let value = self.subtitle_draft.as_ref().and_then(|draft| draft.value(field))
            .or_else(|| self.display_draft.and_then(|draft| draft.value(field)))
            .or_else(|| self.home_picker_value(field))
            .or_else(|| self.playback_draft.and_then(|draft| draft.value(field, self.account_prefs())));
        let Some(value) = value else { return; };
        let options = super::preferences::native_options(field, crate::route::quality(), crate::route::direct_play_mode(), self.account_prefs());
        let selected = match options.iter().position(|(_, option)| *option == value) {
            Some(selected) => selected,
            None if field == PickerKind::HomeOrientation => 0,
            None => return,
        };
        self.request(fx, ContentReq::NativeSettings(SettingsPage::PreferenceDraftPicker(PreferenceDraftTarget {
            owner: self.instance, sid: self.preferences.sid, binding: self.preferences.binding,
            field, selected: selected as u32,
        })));
    }

    fn display(&self) -> DisplayDraft {
        self.display_draft.unwrap_or_else(DisplayDraft::current)
    }

    fn display_number_at(&self, elem: u32) -> Option<DisplayNumber> {
        if self.preferences.page != Page::Display { return None; }
        let index = elem.checked_sub(ROW)? as usize;
        DisplayNumber::from_action(self.rows().get(index)?.action)
    }

    fn editing_display_number(&self) -> Option<DisplayNumber> {
        self.editing.and_then(|elem| self.display_number_at(elem))
    }

    fn finish_display_number<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) -> bool {
        let Some(number) = self.editing_display_number() else { return false; };
        let Some(value) = self.fields[0].text().parse::<u32>().ok().filter(|value| number.valid(*value)) else {
            self.result = Some(false);
            fx.invalidate(Provenance::Input);
            return false;
        };
        if let Some(draft) = &mut self.display_draft { number.set(&mut draft.choices, value); }
        self.close_keyboard(fx);
        self.result = None;
        fx.invalidate(Provenance::Input);
        true
    }

    fn save_display<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) {
        let Some(draft) = self.display_draft else { return; };
        if self.receipt.is_some() || crate::jf::favorites::binding(self.preferences.sid) != Some(self.preferences.binding) { return; }
        self.close_keyboard(fx);
        self.result = None;
        let (reply, receipt) = std::sync::mpsc::channel();
        self.receipt = Some(receipt);
        self.refresh_home_on_receipt = true;
        fx.push(Fx::App(AppFx::Preferences(PreferenceCmd::DisplayPreferences {
            sid: self.preferences.sid, binding: self.preferences.binding,
            language: draft.language, choices: draft.choices, reply,
        })));
        fx.invalidate(Provenance::Input);
    }

    fn save_subtitles<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.saving_subtitles || self.account_receipt.is_some() { return; }
        let Some(draft) = &self.subtitle_draft else { self.load_account(fx); return; };
        let Some((request, base)) = &self.account else { self.load_account(fx); return; };
        if !request.is_current() || crate::jf::favorites::binding(self.preferences.sid) != Some(self.preferences.binding) { return; }
        let update = PreferenceUpdate {
            subtitle_language: (base.preferences.subtitle_language.as_deref().unwrap_or_default() != draft.language.as_str()).then(|| draft.language.clone()),
            subtitle_mode: (base.preferences.subtitle_mode != draft.mode).then_some(draft.mode),
            ..Default::default()
        };
        self.saving_subtitles = true;
        self.result = None;
        self.account_failed = false;
        if update.subtitle_language.is_some() || update.subtitle_mode.is_some() {
            let (reply, receiver) = std::sync::mpsc::channel();
            self.account_receipt = Some(receiver);
            fx.push(Fx::App(AppFx::Preferences(PreferenceCmd::Save { request: request.clone(), base: base.clone(), update, reply })));
        } else {
            self.save_subtitle_appearance(fx);
        }
        fx.invalidate(Provenance::Input);
    }

    fn save_subtitle_appearance<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) {
        if crate::jf::favorites::binding(self.preferences.sid) != Some(self.preferences.binding) {
            self.saving_subtitles = false;
            self.result = Some(false);
            return;
        }
        let Some(draft) = &self.subtitle_draft else { self.saving_subtitles = false; return; };
        let durable = crate::catalog::session::peek();
        if durable.subtitle_size() == draft.size && durable.subtitle_position() == draft.position && durable.subtitle_burn() == draft.burn
            && crate::route::subtitle_size() == draft.size && crate::route::subtitle_position() == draft.position
            && crate::catalog::session::current_subtitle_burn() == draft.burn
            && durable.subtitle_text() == draft.text && crate::catalog::session::current_subtitle_text() == draft.text {
            self.saving_subtitles = false;
            self.result = Some(true);
            return;
        }
        let (reply, receiver) = std::sync::mpsc::channel();
        self.receipt = Some(receiver);
        fx.push(Fx::App(AppFx::Preferences(PreferenceCmd::SubtitleAppearance { size: draft.size, position: draft.position, burn: draft.burn, text: draft.text, reply })));
    }

    fn load_account<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) {
        if !self.account_page() || self.account_receipt.is_some() {
            return;
        }
        let (reply, receiver) = std::sync::mpsc::channel();
        self.account_receipt = Some(receiver);
        self.account_failed = false;
        let command = if self.preferences.page == Page::Home { PreferenceCmd::LoadHome { reply } }
            else { PreferenceCmd::Load { reply } };
        fx.push(Fx::App(AppFx::Preferences(command)));
        fx.invalidate(Provenance::Input);
    }

    fn poll_account<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) {
        let Some(receiver) = &self.account_receipt else {
            return;
        };
        match receiver.try_recv() {
            Ok(reply) => {
                self.account_receipt = None;
                match (reply.request, reply.outcome) {
                    (Some(request), Ok(snapshot)) if request.is_current() => {
                        if self.account_prefs().is_some_and(|previous|
                            previous.hide_played_in_latest != snapshot.preferences.hide_played_in_latest
                            || previous.latest_items_excludes != snapshot.preferences.latest_items_excludes
                            || previous.my_media_excludes != snapshot.preferences.my_media_excludes
                            || previous.ordered_views != snapshot.preferences.ordered_views
                            || previous.grouped_folders != snapshot.preferences.grouped_folders) {
                            fx.push(Fx::App(AppFx::Store(crate::stores::StoreId::Hubs,
                                crate::stores::StoreCmd::Hubs(crate::stores::hubs::HubsCmd::RefetchHubs))));
                        }
                        if self.preferences.page == Page::Home {
                            self.account_preview = Some(snapshot.clone());
                            if self.saving_home {
                                self.home_draft = Some(crate::jf::home_preferences::HomeLocalDraft::current());
                                self.saving_home = false;
                                self.result = Some(true);
                                fx.push(Fx::App(AppFx::Store(crate::stores::StoreId::Hubs,
                                    crate::stores::StoreCmd::Hubs(crate::stores::hubs::HubsCmd::RefetchHubs))));
                            }
                        }
                        if self.preferences.page == Page::Playback {
                            self.account_preview = Some(snapshot.clone());
                            if self.saving_playback {
                                self.playback_draft = Some(PlaybackDraft::current());
                                self.saving_playback = false;
                                self.result = Some(true);
                            }
                        }
                        if self.preferences.page == Page::Subtitles && self.subtitle_draft.is_none() {
                            self.subtitle_draft = Some(SubtitleDraft::new(&snapshot.preferences));
                        }
                        self.account = Some((request, snapshot));
                        self.account_failed = false;
                        if self.saving_subtitles { self.save_subtitle_appearance(fx); }
                        self.restore_home_focus(fx);
                    }
                    (_, Err(crate::jf::preferences::PreferenceError::Stale)) => {
                        self.pending_home_focus = None;
                        self.account = None;
                        self.account_preview = None;
                        if self.saving_home {
                            self.saving_home = false;
                            self.result = Some(false);
                            self.home_draft = Some(crate::jf::home_preferences::HomeLocalDraft::current());
                        }
                        if self.saving_playback {
                            self.saving_playback = false;
                            self.result = Some(false);
                            self.playback_draft = Some(PlaybackDraft::current());
                        }
                        if self.saving_subtitles {
                            self.saving_subtitles = false;
                            self.result = Some(false);
                        }
                        self.load_account(fx);
                    }
                    _ => {
                        self.pending_home_focus = None;
                        self.account_failed = true;
                        if std::mem::take(&mut self.saving_home) || std::mem::take(&mut self.saving_playback) { self.result = Some(false); }
                        self.saving_subtitles = false;
                    }
                }
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.account_receipt = None;
                self.pending_home_focus = None;
                self.account_failed = true;
                if std::mem::take(&mut self.saving_home) || std::mem::take(&mut self.saving_playback) { self.result = Some(false); }
                self.saving_subtitles = false;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
        }
        fx.invalidate(Provenance::Input);
    }

    fn restore_home_focus<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) {
        let target = match self.pending_home_focus.take() {
            Some(PendingHomeFocus::Order { id, down }) => self.home_libraries().iter().position(|library| library.id == id)
                .map(|index| ROW + (HOME_FIXED_ROWS + index * 2 + usize::from(down)) as u32),
            Some(PendingHomeFocus::Group { id }) => self.grouping_options().iter().position(|folder| folder.id == id)
                .and_then(|folder| self.rows().iter().position(|row| matches!(row.action, Action::HomeGroup(index) if index == folder)))
                .map(|index| ROW + index as u32),
            None => None,
        };
        if let Some(key) = target {
            fx.push(Fx::Deliver(MachineId::Instance(self.instance), Delivery::Screen(
                ScreenEvent::Enter(crate::ui::screen::Enter::Fresh { focus: crate::ui::screen::FocusTarget::Elem(self.key(key)) }))));
            fx.remember(BODY, key);
        }
    }

    fn save_home<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.account_receipt.is_some() || self.saving_home || crate::jf::favorites::binding(self.preferences.sid) != Some(self.preferences.binding) { return; }
        let (Some((request, base)), Some(desired), Some(local)) = (&self.account, &self.account_preview, &self.home_draft) else {
            self.load_account(fx);
            return;
        };
        let (reply, receiver) = std::sync::mpsc::channel();
        self.account_receipt = Some(receiver);
        self.account_failed = false;
        self.result = None;
        self.saving_home = true;
        fx.push(Fx::App(AppFx::Preferences(PreferenceCmd::SaveHome {
            request: request.clone(), base: base.clone(), desired: desired.clone(), local: local.clone(),
            sid: self.preferences.sid, binding: self.preferences.binding, reply,
        })));
        fx.invalidate(Provenance::Input);
    }

    fn save_playback<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.account_receipt.is_some() || self.saving_playback || crate::jf::favorites::binding(self.preferences.sid) != Some(self.preferences.binding) { return; }
        let (Some((request, base)), Some(desired), Some(draft)) = (&self.account, &self.account_preview, self.playback_draft) else {
            self.load_account(fx);
            return;
        };
        let (reply, receiver) = std::sync::mpsc::channel();
        self.account_receipt = Some(receiver);
        self.account_failed = false;
        self.result = None;
        self.saving_playback = true;
        fx.push(Fx::App(AppFx::Preferences(PreferenceCmd::SavePlayback {
            request: request.clone(), base: base.clone(), desired: desired.clone(), local: draft.local, install: draft.install,
            sid: self.preferences.sid, binding: self.preferences.binding, reply,
        })));
        fx.invalidate(Provenance::Input);
    }

    fn apply_playback_choice(&mut self, field: PickerKind, choice: &PreferenceDraftChoice) {
        let Some(draft) = &mut self.playback_draft else { return; };
        if let (PickerKind::AudioLanguage, PreferenceDraftChoice::Language(language)) = (field, choice) {
            if let (Some((request, _)), Some(preview)) = (&self.account, &self.account_preview) {
                let update = PreferenceUpdate { audio_language: Some(language.clone()), ..Default::default() };
                if let Ok(next) = request.preview_update(preview, update) { self.account_preview = Some(next); }
                else { self.account_failed = true; }
            }
        } else { draft.apply(field, choice); }
    }

    fn save_account_action<H: SyncPlayLike>(&mut self, action: Action, fx: &mut Effects<'_, H>) {
        if self.account_receipt.is_some() {
            return;
        }
        let Some((request, saved)) = self.account.as_ref() else {
            self.load_account(fx);
            return;
        };
        let request = request.clone();
        let base = self.account_preview.as_ref().unwrap_or(saved).clone();
        let update = match action {
            Action::RememberAudio => PreferenceUpdate { remember_audio: Some(!base.preferences.remember_audio), ..Default::default() },
            Action::AutoNextEpisode => PreferenceUpdate { auto_next_episode: Some(!base.preferences.auto_next_episode), ..Default::default() },
            Action::RememberSubtitle => PreferenceUpdate { remember_subtitle: Some(!base.preferences.remember_subtitle), ..Default::default() },
            Action::DefaultTrack => PreferenceUpdate { play_default_audio_track: Some(!base.preferences.play_default_audio_track), ..Default::default() },
            Action::HidePlayed => PreferenceUpdate { hide_played_in_latest: Some(!base.preferences.hide_played_in_latest), ..Default::default() },
            Action::HomeLibrary(index) => {
                let Some(library) = base.home_libraries.get(index) else { return; };
                PreferenceUpdate { latest_library: Some((library.id.clone(), !base.preferences.library_in_home(&library.id))), ..Default::default() }
            },
            Action::HomeMedia(index) => {
                let Some(library) = base.home_libraries.get(index) else { return; };
                PreferenceUpdate { media_library: Some((library.id.clone(), !base.preferences.library_in_my_media(&library.id))), ..Default::default() }
            },
            Action::HomeOrder(index, down) => {
                let Some(library) = base.home_libraries.get(index) else { return; };
                if (down && index + 1 >= base.home_libraries.len()) || (!down && index == 0) { return; }
                self.pending_home_focus = Some(PendingHomeFocus::Order { id: library.id.clone(), down });
                PreferenceUpdate { move_library: Some((library.id.clone(), down)), ..Default::default() }
            },
            Action::HomeGroup(index) => {
                let Some(folder) = base.grouping_options.get(index) else { return; };
                self.pending_home_focus = Some(PendingHomeFocus::Group { id: folder.id.clone() });
                PreferenceUpdate { group_folder: Some((folder.id.clone(), !base.preferences.folder_grouped(&folder.id))), ..Default::default() }
            },
            _ => return,
        };
        if matches!(self.preferences.page, Page::Home | Page::Playback) {
            match request.preview_update(&base, update) {
                Ok(next) => {
                    self.account_preview = Some(next);
                    self.result = None;
                    self.account_failed = false;
                    self.restore_home_focus(fx);
                }
                Err(_) => {
                    self.pending_home_focus = None;
                    self.result = Some(false);
                }
            }
            fx.invalidate(Provenance::Input);
            return;
        }
        let (reply, receiver) = std::sync::mpsc::channel();
        self.account_receipt = Some(receiver);
        self.account_failed = false;
        fx.push(Fx::App(AppFx::Preferences(PreferenceCmd::Save {
            request,
            base,
            update,
            reply,
        })));
        fx.invalidate(Provenance::Input);
    }

    fn language_value(&self, audio: bool) -> String {
        let Some(prefs) = self.account_prefs() else {
            return String::new();
        };
        let code = if audio {
            prefs.audio_language.as_deref()
        } else {
            self.subtitle_draft.as_ref().map(|draft| draft.language.as_str()).or(prefs.subtitle_language.as_deref()).filter(|code| !code.is_empty())
        };
        code.map(|code| {
            prefs
                .cultures
                .iter()
                .find(|culture| culture.code == code)
                .map_or_else(|| code.to_owned(), |culture| culture.name.clone())
        })
        .unwrap_or_else(|| msg::jellyfin_settings_any_language().to_owned())
    }

    fn form_value(&self, action: Action) -> String {
        use crate::route::{
            DirectPlayMode, EpisodeNavigation, InstantDpadSeeking, NextEpisodeMode,
        };
        match action {
            Action::NextUpDays | Action::LibraryPageSize | Action::ScreensaverTime | Action::ScreensaverInterval => {
                let number = DisplayNumber::from_action(action).unwrap();
                if self.editing_display_number() == Some(number) { self.fields[0].text().to_owned() }
                else { number.value(self.display().choices).to_string() }
            },
            Action::Settings(SettingsPage::RootBack) => match crate::route::root_back() {
                crate::catalog::session::RootBack::PlatformHome => {
                    msg::settings_root_back_home().into()
                }
                crate::catalog::session::RootBack::Exit => msg::settings_root_back_exit().into(),
                crate::catalog::session::RootBack::LaunchApp(name) => name,
            },
            Action::HomeLanding(_, target) => self.home_landing(target).label().into(),
            Action::Settings(SettingsPage::NativePicker(field)) => match field {
                PickerKind::DisplayLanguage => super::preferences::display_language_label(self.display().language).into(),
                PickerKind::Screensaver => self.display().choices.screensaver.mode.label().into(),
                PickerKind::DisplayTheme => self.display().choices.theme.label().into(),
                PickerKind::DateTimeLocale(_) => self.display().choices.date_locale.label().into(),
                PickerKind::NetworkBitrate(target) => self.playback().local.bitrates.get(target.network).unwrap_or_default().label(),
                PickerKind::SegmentAction(target) => self.playback().local.segments.get(target.kind).label().into(),
                PickerKind::VideoResolution => self.playback().install.resolution.label().into(),
                PickerKind::PreferredVideoCodec => self.playback().install.codecs.video.label().into(),
                PickerKind::PreferredVideoAudioCodec => self.playback().install.codecs.audio.label().into(),
                PickerKind::VideoAudioChannels => self.playback().local.channels.label().into(),
                PickerKind::PlaybackSkip(target) => self.playback().local.skips.get(target.direction).label(),
                PickerKind::HomeOrientation =>
                    self.home_draft.as_ref().and_then(|draft| draft.orientation).map_or_else(String::new, |value| value.label().into()),
                PickerKind::LibraryLanding(target) => self.home_landing(target).label().into(),
                PickerKind::HomeSection(slot) => self.home_draft.as_ref().and_then(|draft| draft.layout.0.get(slot as usize))
                    .copied().unwrap_or_default().label().into(),
                PickerKind::AudioLanguage => self.language_value(true),
                PickerKind::SubtitleLanguage => self.language_value(false),
                PickerKind::SubtitleMode => {
                    self.account_prefs().map_or_else(String::new, |prefs| {
                        match self.subtitle_draft.as_ref().map_or(prefs.subtitle_mode, |draft| draft.mode) {
                            SubtitleMode::Default => msg::jellyfin_settings_mode_default(),
                            SubtitleMode::Smart => msg::jellyfin_settings_mode_smart(),
                            SubtitleMode::Always => msg::jellyfin_settings_mode_always(),
                            SubtitleMode::OnlyForced => msg::jellyfin_settings_mode_forced(),
                            SubtitleMode::None => msg::jellyfin_settings_mode_none(),
                        }
                        .into()
                    })
                }
                PickerKind::Quality => crate::route::quality().label(),
                PickerKind::DirectPlay => match self.playback().install.direct_play {
                    DirectPlayMode::Auto => msg::settings_playback_auto(),
                    DirectPlayMode::Forced => msg::settings_playback_forced_short(),
                    DirectPlayMode::Disabled => msg::settings_playback_disabled(),
                }
                .into(),
                PickerKind::NextEpisode => match crate::route::next_episode_mode() {
                    NextEpisodeMode::Countdown => msg::settings_playback_next_episode_countdown(),
                    NextEpisodeMode::AfterCredits => {
                        msg::settings_playback_next_episode_after_credits()
                    }
                    NextEpisodeMode::Off => msg::settings_playback_next_episode_off(),
                }
                .into(),
                PickerKind::SkipInterval => msg::settings_playback_skip_interval_seconds(
                    crate::route::skip_interval().seconds(),
                ),
                PickerKind::InstantDpadSeeking => {
                    enabled(crate::route::instant_dpad_seeking() == InstantDpadSeeking::On)
                }
                PickerKind::EpisodeNavigation => {
                    enabled(crate::route::episode_navigation() == EpisodeNavigation::On)
                }
                PickerKind::DtsPassthrough => enabled(crate::route::dts_passthrough().is_on()),
                PickerKind::TruehdPassthrough => {
                    enabled(crate::route::truehd_passthrough().is_on())
                }
                PickerKind::SubtitleBurn => self.subtitle_burn().mode.label().into(),
                PickerKind::SubtitleWeight => self.subtitle_text().weight.label().into(),
                PickerKind::SubtitleColor => self.subtitle_text().color.label().into(),
                PickerKind::SubtitleStyling => self.subtitle_text().styling.label().into(),
                PickerKind::SubtitleShadow => self.subtitle_text().shadow.label().into(),
                PickerKind::SubtitleFont => self.subtitle_text().font.label().into(),
                PickerKind::SubtitleSize => {
                    crate::appkit::track_menu::subtitle_size_label(self.subtitle_draft.as_ref().map_or_else(crate::route::subtitle_size, |draft| draft.size))
                        .into()
                }
                PickerKind::SubtitlePosition => crate::appkit::track_menu::subtitle_position_label(
                    self.subtitle_draft.as_ref().map_or_else(crate::route::subtitle_position, |draft| draft.position),
                )
                .into(),
                _ => String::new(),
            },
            _ => String::new(),
        }
    }

    fn request<H: SyncPlayLike>(&self, fx: &mut Effects<'_, H>, req: ContentReq) {
        if !self.saving_subtitles && !self.saving_home && !self.saving_playback { fx.push(Fx::App(AppFx::Content(req))); }
    }
    fn close_keyboard<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.editing.take().is_some() {
            fx.push(Fx::Deliver(
                MachineId::Instance(self.instance),
                Delivery::Keyboard { up: false },
            ));
        }
    }
    fn open_keyboard<H: SyncPlayLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if self.receipt.is_some() {
            return;
        }
        let was_up = self.editing.is_some();
        self.editing = Some(elem);
        if !was_up {
            fx.push(Fx::Deliver(
                MachineId::Instance(self.instance),
                Delivery::Keyboard { up: true },
            ));
        }
        self.result = None;
        fx.invalidate(Provenance::Input);
    }
    fn clear_fields(&mut self) {
        for field in &mut self.fields {
            field.clear();
        }
    }
    fn submit<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.receipt.is_some() {
            return;
        }
        self.close_keyboard(fx);
        let valid = match self.preferences.page {
            Page::QuickConnect => {
                self.fields[0].text().len() == 6
                    && self.fields[0]
                        .text()
                        .bytes()
                        .all(|byte| byte.is_ascii_digit())
            }
            Page::Profile => {
                !self.fields[1].text().is_empty() && self.fields[1].text() == self.fields[2].text()
            }
            _ => false,
        };
        if !valid {
            self.result = Some(false);
            fx.invalidate(Provenance::Input);
            return;
        }
        let request = if self.preferences.page == Page::QuickConnect {
            Request::Authorize(self.fields[0].text().to_owned())
        } else {
            Request::Password {
                current: self.fields[0].text().to_owned(),
                new: self.fields[1].text().to_owned(),
            }
        };
        self.clear_fields();
        self.result = None;
        let (reply, receipt) = std::sync::mpsc::channel();
        self.receipt = Some(receipt);
        fx.push(Fx::App(AppFx::UserPreferenceAction {
            preferences: self.preferences.clone(),
            request,
            reply,
        }));
        fx.invalidate(Provenance::Input);
    }
    fn stage_playback_toggle<H: SyncPlayLike>(&mut self, action: Action, fx: &mut Effects<'_, H>) {
        use crate::catalog::session::DtsPassthrough;
        let Some(draft) = &mut self.playback_draft else { return; };
        let toggle = |current: DtsPassthrough| if current.is_on() { DtsPassthrough::Off } else { DtsPassthrough::On };
        match action {
            Action::LimitSupportedResolution => draft.install.limit_resolution = !draft.install.limit_resolution,
            Action::NextVideoOverlay => draft.local.next_overlay = Some(!draft.overlay()),
            Action::DtsToggle => draft.install.dts = toggle(draft.install.dts),
            Action::TruehdToggle => draft.install.truehd = toggle(draft.install.truehd),
            _ => return,
        }
        self.result = None;
        fx.invalidate(Provenance::Input);
    }

    fn activate<H: SyncPlayLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if self.saving_subtitles || self.saving_home || self.saving_playback || self.preferences.page == Page::Display && self.receipt.is_some() { return; }
        if self.editing.is_some() && self.editing != Some(elem) {
            if self.editing_display_number().is_some() {
                if !self.finish_display_number(fx) { return; }
            } else { self.close_keyboard(fx); }
        }
        match elem {
            BACK => self.request(fx, ContentReq::Back),
            HOME => self.request(fx, ContentReq::MainTab(HomeTab::Home)),
            GROUP => self.request(fx, ContentReq::SyncPlayOpen),
            PLAYER => self.request(fx, ContentReq::MusicShow),
            SEARCH => self.request(fx, ContentReq::MainTab(HomeTab::Search)),
            ACCOUNT => self.request(fx, ContentReq::Account),
            SUBMIT if matches!(self.preferences.page, Page::Profile | Page::QuickConnect) => self.submit(fx),
            elem if matches!(self.preferences.page, Page::Profile | Page::QuickConnect) && (FIELD..FIELD + 3).contains(&elem) => self.open_keyboard(elem, fx),
            elem if elem >= ROW => {
                if let Some(row) = self.rows().get((elem - ROW) as usize) {
                    match row.action {
                        Action::Page(page) => {
                            let mut target = self.preferences.clone();
                            target.page = page;
                            self.request(fx, ContentReq::Push(ContentArg::UserPreferences(target)));
                        }
                        Action::Settings(SettingsPage::NativePicker(field)) if matches!(self.preferences.page, Page::Subtitles | Page::Display | Page::Home | Page::Playback) => self.open_draft_picker(field, fx),
                        Action::Settings(page) => {
                            self.request(fx, ContentReq::NativeSettings(page))
                        }
                        Action::SaveSubtitles => self.save_subtitles(fx),
                        Action::SaveDisplay => self.save_display(fx),
                        Action::SaveHome => self.save_home(fx),
                        Action::SavePlayback => self.save_playback(fx),
                        Action::VerticalSubtitleLine => (),
                        Action::PreviewSubtitles => {
                            self.preview_subtitles = self.subtitle_draft.is_some() && !self.preview_subtitles;
                            fx.invalidate(Provenance::Input);
                        }
                        Action::RenderPgs | Action::AlwaysBurnSubtitles => {
                            if let Some(draft) = &mut self.subtitle_draft {
                                if matches!(row.action, Action::RenderPgs) { draft.burn.render_pgs = !draft.burn.render_pgs; }
                                else { draft.burn.always_transcoding = !draft.burn.always_transcoding; }
                                self.result = None;
                                fx.invalidate(Provenance::Input);
                            }
                        }
                        Action::HomeLanding(_, target) => self.open_draft_picker(PickerKind::LibraryLanding(target), fx),

                        Action::DefaultTrack | Action::RememberAudio | Action::RememberSubtitle | Action::AutoNextEpisode | Action::HidePlayed | Action::HomeLibrary(_) | Action::HomeMedia(_) | Action::HomeOrder(_, _) | Action::HomeGroup(_) => self.save_account_action(row.action, fx),
                        Action::LimitSupportedResolution | Action::DtsToggle | Action::TruehdToggle | Action::NextVideoOverlay => self.stage_playback_toggle(row.action, fx),
                        Action::EpisodeHomeImages | Action::DetailBackdrops | Action::NextUpRewatch | Action::ThemeSongs | Action::ThemeVideos | Action::FastImageFade | Action::BlurHash => {
                            if let Some(draft) = &mut self.display_draft {
                                match row.action {
                                    Action::EpisodeHomeImages => draft.choices.episode_home_images = !draft.choices.episode_home_images,
                                    Action::DetailBackdrops => draft.choices.detail_backdrops = !draft.choices.detail_backdrops,
                                    Action::NextUpRewatch => draft.choices.next_up.rewatch = !draft.choices.next_up.rewatch,
                                    Action::ThemeSongs => draft.choices.theme_media.songs = !draft.choices.theme_media.songs,
                                    Action::ThemeVideos => draft.choices.theme_media.videos = !draft.choices.theme_media.videos,
                                    Action::FastImageFade => draft.choices.artwork.fast_fade = !draft.choices.artwork.fast_fade,
                                    Action::BlurHash => draft.choices.artwork.blurhash = !draft.choices.artwork.blurhash,
                                    _ => (),
                                }
                                self.result = None;
                                fx.invalidate(Provenance::Input);
                            }
                        },
                        Action::NextUpDays | Action::LibraryPageSize | Action::ScreensaverTime | Action::ScreensaverInterval => {
                            let value = DisplayNumber::from_action(row.action).unwrap().value(self.display().choices).to_string();
                            let len = value.len();
                            self.fields[0] = TextBuffer::new(value, len);
                            self.open_keyboard(elem, fx);
                        }
                        Action::SignOut => fx.push(Fx::App(AppFx::Loop(LoopReq::AccountSignOut))),
                        Action::SwitchUser => {
                            fx.push(Fx::App(AppFx::Loop(LoopReq::AccountSwitchUser)))
                        }
                        Action::AddUser => fx.push(Fx::App(AppFx::Loop(LoopReq::AccountAddUser))),
                    }
                }
            }
            _ => {}
        }
    }
    fn edit<H: SyncPlayLike>(&mut self, edit: &TextEdit, fx: &mut Effects<'_, H>) {
        if self.editing_display_number().is_some() {
            match edit {
                TextEdit::Commit(value) if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) && self.fields[0].text().len() + value.len() <= 5 => self.fields[0].insert(value),
                TextEdit::Commit(_) => {},
                _ => self.fields[0].edit(edit),
            }
            self.result = None;
            fx.invalidate(Provenance::Input);
            return;
        }

        let Some(index) = self
            .editing
            .and_then(|elem| elem.checked_sub(FIELD))
            .map(|index| index as usize)
            .filter(|index| *index < 3)
        else {
            return;
        };
        if self.preferences.page == Page::QuickConnect {
            if let TextEdit::Commit(value) = edit {
                let code: String = value.chars().filter(char::is_ascii_digit).take(6).collect();
                if !code.is_empty() {
                    self.fields[index].edit(&TextEdit::Commit(code.into()));
                }
                if self.fields[index].text().len() > 6 {
                    self.fields[index] =
                        TextBuffer::new(self.fields[index].text()[..6].to_owned(), 6);
                }
            } else {
                self.fields[index].edit(edit);
            }
        } else if !matches!(edit,TextEdit::Commit(value) if self.fields[index].text().len()+value.len()>1024)
        {
            self.fields[index].edit(edit);
        }
        self.result = None;
        fx.invalidate(Provenance::Input);
    }
}

impl LogicalState for PreferencesScreen {
    fn write(&self, c: &mut Canon) {
        c.u32(self.entry.0).u32(self.instance.0);
        self.preferences.write(c);
        c.u32(self.scroll).bool(self.editing.is_some());
        if let Some(elem) = self.editing {
            c.u32(elem);
        }
        for field in &self.fields {
            c.u64(field.text().len() as u64);
        }
        c.bool(self.receipt.is_some()).bool(self.refresh_home_on_receipt)
            .option(self.result, |c, result| {
                c.bool(result);
            });
        c.bool(self.account_receipt.is_some())
            .bool(self.account_failed);
        c.bool(self.account_prefs().is_some());
        if let Some(prefs) = self.account_prefs() {
            c.str(prefs.audio_language.as_deref().unwrap_or_default())
                .bool(prefs.play_default_audio_track)
                .bool(prefs.remember_audio)
                .bool(prefs.remember_subtitle)
                .bool(prefs.auto_next_episode)
                .bool(prefs.hide_played_in_latest)
                .str(prefs.subtitle_language.as_deref().unwrap_or_default())
                .str(prefs.subtitle_mode.as_str());
            c.seq(self.home_libraries().len());
            for library in self.home_libraries() {
                c.bool(prefs.library_in_home(&library.id)).bool(prefs.library_in_my_media(&library.id));
                c.option(library.landing_kind, |c, kind| {
                    let target = crate::jf::home_preferences::LandingTarget {
                        sid: self.preferences.sid, binding: self.preferences.binding, library: library.key, kind,
                    };
                    c.u8(self.home_landing(target) as u8);
                });
            }
        }
        let orientation = self.home_draft.as_ref().and_then(|draft| draft.orientation);
        c.option(orientation, |c, value| { c.u8(value as u8); });
        c.option(self.home_draft.as_ref(), |c, draft| { for section in draft.layout.0 { c.u8(section as u8); } });
        c.bool(self.saving_home).bool(self.saving_playback);
        c.seq(self.home_libraries().len());
        for library in self.home_libraries() { c.u64(library.key as u64); }
        c.seq(self.grouping_options().len());
        for option in self.grouping_options() { c.bool(self.account_prefs().is_some_and(|prefs| prefs.folder_grouped(&option.id))); }
        c.option(self.pending_home_focus.as_ref(), |c, pending| {
            match pending {
                PendingHomeFocus::Order { id, down } => { c.u8(0).str(id).bool(*down); }
                PendingHomeFocus::Group { id } => { c.u8(1).str(id); }
            }
        });
        c.option(self.playback_draft.map(|draft| draft.local.skips), |c, lengths| {
            c.u8(lengths.forward as u8).u8(lengths.back as u8);
        });
        c.option(self.playback_draft.map(|draft| draft.local), |c, local| {
            c.u8(local.channels as u8).option(local.next_overlay, |c, enabled| { c.bool(enabled); });
        });
        c.option(self.playback_draft.map(|draft| draft.install.direct_play), |c, mode| { c.u8(mode as u8); });
        c.option(self.display_draft.map(|draft| draft.language), |c, language| {
            c.str(language.tag());
        });
        c.option(self.display_draft.map(|draft| draft.choices.date_locale), |c, choice| {
            c.str(choice.tag());
        });
        c.option(self.display_draft.map(|draft| draft.choices.library_page_size), |c, size| { c.u32(u32::from(size)); });
        c.option(self.display_draft.map(|draft| draft.choices.screensaver), |c, choice| { c.u8(choice.mode as u8).u32(choice.idle_seconds).u32(choice.interval_seconds); });
        c.option(self.display_draft.map(|draft| draft.choices.artwork), |c, choice| { c.bool(choice.fast_fade).bool(choice.blurhash); });
        c.option(self.display_draft.map(|draft| draft.choices.theme), |c, theme| { c.u8(theme as u8); });
        c.option(self.display_draft.map(|draft| draft.choices.theme_media), |c, choice| { c.bool(choice.songs).bool(choice.videos); });
        c.option(self.display_draft.map(|draft| draft.choices.episode_home_images), |c, enabled| { c.bool(enabled); });
        c.option(self.display_draft.map(|draft| draft.choices.detail_backdrops), |c, enabled| { c.bool(enabled); });
        c.option(self.display_draft.map(|draft| draft.choices.next_up), |c, prefs| { c.u32(u32::from(prefs.days)).bool(prefs.rewatch); });
        c.option(self.playback_draft.map(|draft| draft.local.bitrates), |c, choices| {
            use crate::jf::video_preferences::VideoNetwork;
            for network in [VideoNetwork::Home, VideoNetwork::Internet] {
                c.option(choices.get(network), |c, choice| { c.u64(choice.max_kbps().unwrap_or(0) as u64); });
            }
        });
        c.option(self.playback_draft.map(|draft| draft.local.segments), |c, actions| {
            for kind in crate::jf::video_preferences::SegmentKind::ALL { c.u8(actions.get(kind) as u8); }
        });
        c.option(self.playback_draft.map(|draft| draft.install), |c, install| { c.u8(install.resolution as u8).bool(install.limit_resolution); });
        c.option(self.playback_draft.map(|draft| draft.install),
            |c, install| { c.u8(install.codecs.video as u8).u8(install.codecs.audio as u8)
                .bool(install.dts.is_on()).bool(install.truehd.is_on()); });
        c.option(self.subtitle_draft.as_ref(), |c, draft| {
            c.str(&draft.language).str(draft.mode.as_str()).u8(draft.size.index()).u8(draft.position.index())
                .u8(draft.burn.mode as u8).bool(draft.burn.render_pgs).bool(draft.burn.always_transcoding)
                .u8(draft.text.weight as u8).u8(draft.text.color as u8).u8(draft.text.styling as u8).u8(draft.text.shadow as u8).u8(draft.text.font as u8);
            c.option(draft.text.line_position, |c, line| { c.u8(line.value() as u8); });
        });
        c.bool(self.preferences.page == Page::Subtitles && self.can_transcode_video()).bool(self.saving_subtitles).bool(self.preview_subtitles);
    }
    fn probe(&self, out: &mut String) {
        use std::fmt::Write;
        let _ = write!(
            out,
            "page={:?} busy={} result={:?}",
            self.preferences.page,
            self.receipt.is_some(),
            self.result
        );
        if let Some(draft) = &self.subtitle_draft {
            let _ = write!(out, " subtitle_draft_language={} subtitle_draft_mode={} subtitle_draft_size={:?} subtitle_draft_position={:?} subtitle_saving={}", draft.language, draft.mode.as_str(), draft.size, draft.position, self.saving_subtitles);
            let _ = write!(out, " subtitle_burn={:?} render_pgs={} always_burn_transcoding={} can_transcode_video={}", draft.burn.mode, draft.burn.render_pgs, draft.burn.always_transcoding, self.can_transcode_video());
            let _ = write!(out, " subtitle_text_weight={:?} subtitle_text_color={:?} subtitle_styling={:?} subtitle_shadow={:?} subtitle_font={:?}", draft.text.weight, draft.text.color, draft.text.styling, draft.text.shadow, draft.text.font);
            let ready = self.subtitle_preview_style().is_some_and(|style| self.preview_raster.ready(style));
            let _ = write!(out, " subtitle_line={} subtitle_preview={} subtitle_preview_ready={}", self.subtitle_line().value(), self.preview_subtitles, ready);
        }
        if self.preferences.page == Page::Display {
            let _ = write!(out, " display_language={} applied_language={}",
                self.display().language.tag(), nj_platform::i18n::current().preference().tag());
            let _ = write!(out, " date_locale={} applied_date_locale={}",
                self.display().choices.date_locale.tag(), nj_platform::i18n::current().date_locale().tag());
            let _ = write!(out, " episode_home_images={} backdrops={}", self.display().choices.episode_home_images, self.display().choices.detail_backdrops);
            let media = self.display().choices.theme_media;
            let _ = write!(out, " theme_songs={} theme_videos={}", media.songs, media.videos);
            let artwork = self.display().choices.artwork;
            let _ = write!(out, " fast_image_fade={} blurhash={}", artwork.fast_fade, artwork.blurhash);
            let _ = write!(out, " display_theme={:?}", self.display().choices.theme);
            let saver = self.display().choices.screensaver;
            let _ = write!(out, " screensaver={:?} screensaver_time={} screensaver_interval={}", saver.mode, saver.idle_seconds, saver.interval_seconds);
            let next_up = self.display().choices.next_up;
            let _ = write!(out, " next_up_days={} next_up_rewatch={} library_page_size={}", next_up.days, next_up.rewatch, self.display().choices.library_page_size);
        }
        if self.preferences.page == Page::Playback {
            let draft = self.playback();
            let _ = write!(out, " video_channels={:?} playback_saving={}", draft.local.channels, self.saving_playback);
            let skip = draft.local.skips;
            let _ = write!(out, " skip_forward={} skip_back={}", skip.forward.seconds(), skip.back.seconds());
            let bitrates = draft.local.bitrates;
            use crate::jf::video_preferences::VideoNetwork;
            let _ = write!(out, " home_bitrate={} internet_bitrate={}",
                bitrates.get(VideoNetwork::Home).and_then(|choice| choice.max_kbps()).unwrap_or(0),
                bitrates.get(VideoNetwork::Internet).and_then(|choice| choice.max_kbps()).unwrap_or(0));
            let _ = write!(out, " max_video_resolution={:?} effective_video_width={} limit_supported_resolution={}",
                draft.install.resolution, crate::catalog::session::current_video_width_limit().unwrap_or(0),
                draft.install.limit_resolution);
            let _ = write!(out, " dts_passthrough={} truehd_passthrough={}",
                draft.install.dts.is_on(), draft.install.truehd.is_on());
            let _ = write!(out, " next_video_overlay={} direct_play={:?}", draft.overlay(), draft.install.direct_play);
            let codecs = draft.install.codecs;
            let _ = write!(out, " preferred_video_codec={:?} preferred_video_audio_codec={:?}", codecs.video, codecs.audio);
            let actions = draft.local.segments;
            for kind in crate::jf::video_preferences::SegmentKind::ALL {
                let _ = write!(out, " segment_{:?}={:?}", kind, actions.get(kind));
            }
        }
        if self.account_page() {
            let _ = write!(
                out,
                " account_ready={} account_busy={} account_failed={}",
                self.account.is_some(),
                self.account_receipt.is_some(),
                self.account_failed
            );
            if let Some(prefs) = self.account_prefs() {
                let _ = write!(
                    out,
                    " default_audio={} remember_audio={} remember_subtitle={} auto_next_episode={} subtitle_mode={} hide_played={}",
                    prefs.play_default_audio_track,
                    prefs.remember_audio,
                    prefs.remember_subtitle,
                    prefs.auto_next_episode,
                    prefs.subtitle_mode.as_str(), prefs.hide_played_in_latest
                );
                if self.preferences.page == Page::Playback {
                    let _ = write!(out, " audio_language={}", prefs.audio_language.as_deref().unwrap_or(""));
                }
                if self.preferences.page == Page::Home {
                    let libraries = self.home_libraries();
                    let visible = libraries.iter().filter(|library| library.supports_latest && prefs.library_in_home(&library.id)).count();
                    let media_visible = libraries.iter().filter(|library| library.supports_media && prefs.library_in_my_media(&library.id)).count();
                    let _ = write!(out, " home_libraries={} home_visible={visible} my_media_visible={media_visible}", libraries.len());
                    let _ = write!(out, " home_orientation={:?} home_saving={}", self.home_draft.as_ref().and_then(|draft| draft.orientation), self.saving_home);
                    if let Some(draft) = &self.home_draft { let _ = write!(out, " home_section_one={:?}", draft.layout.0[0]); }
                    let grouped = self.grouping_options().iter().filter(|option| prefs.folder_grouped(&option.id)).count();
                    let _ = write!(out, " home_grouping_options={} home_grouped={grouped}", self.grouping_options().len());
                }
            }
        }
    }
}

impl<H: SyncPlayLike> Machine<H> for PreferencesScreen {
    type Ev = ScreenEvent<H>;
    fn step(&mut self, event: &Self::Ev, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) -> Handled {
        match event {
            ScreenEvent::Mount => {
                let elem = match self.preferences.page {
                    Page::Root => ACCOUNT,
                    Page::Profile | Page::QuickConnect => FIELD,
                    Page::Display | Page::Controls | Page::Playback | Page::Subtitles | Page::Home => ROW,
                };
                self.load_account(fx);
                fx.push(Fx::Deliver(
                    MachineId::Instance(self.instance),
                    Delivery::Screen(ScreenEvent::Enter(crate::ui::screen::Enter::Fresh {
                        focus: crate::ui::screen::FocusTarget::Elem(self.key(elem)),
                    })),
                ));
            }
            ScreenEvent::Tick(_) => {
                if crate::jf::favorites::binding(self.preferences.sid)
                    != Some(self.preferences.binding)
                {
                    self.close_keyboard(fx);
                    self.clear_fields();
                    self.receipt = None;
                    self.account_receipt = None;
                    self.saving_subtitles = false;
                    self.saving_home = false;
                    self.saving_playback = false;
                    self.preview_raster.reset();
                    self.request(fx, ContentReq::Back);
                    return Handled::Yes;
                }
                self.poll_account(fx);
                if self.preferences.page == Page::Subtitles && self.preview_panel_visible() {
                    if let Some(style) = self.subtitle_preview_style() {
                        if self.preview_raster.update(style) { fx.invalidate(Provenance::Input); }
                    }
                }
                if let Some(receipt) = &self.receipt {
                    let result = match receipt.try_recv() {
                        Ok(result) => result,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
                        Err(std::sync::mpsc::TryRecvError::Empty) => return Handled::Yes,
                    };
                    self.receipt = None;
                    if std::mem::take(&mut self.refresh_home_on_receipt) && result {
                        fx.push(Fx::App(AppFx::Store(crate::stores::StoreId::Hubs,
                            crate::stores::StoreCmd::Hubs(crate::stores::hubs::HubsCmd::RefetchHubs))));
                    }
                    self.result = Some(result);
                    self.saving_subtitles = false;
                    fx.invalidate(Provenance::Input);
                }
            }
            ScreenEvent::Uncover if self.preferences.page == Page::Subtitles && self.subtitle_draft.is_some() => (),
            ScreenEvent::Uncover if self.preferences.page == Page::Home && self.home_draft.is_some() => (),
            ScreenEvent::Uncover if self.preferences.page == Page::Playback && self.playback_draft.is_some() => (),
            ScreenEvent::Uncover => self.load_account(fx),
            ScreenEvent::App(AppMsg::PreferenceDraftPick { target, choice }) => {
                if target.owner == self.instance && target.sid == self.preferences.sid && target.binding == self.preferences.binding
                    && !self.saving_subtitles && !self.saving_home && !self.saving_playback && self.receipt.is_none() && crate::jf::favorites::binding(target.sid) == Some(target.binding) {
                    if let Some(draft) = &mut self.subtitle_draft { draft.apply(target.field, choice); }
                    if let Some(draft) = &mut self.display_draft { draft.apply(target.field, choice); }
                    self.apply_home_choice(target.field, choice);
                    self.apply_playback_choice(target.field, choice);
                    self.result = None;
                    fx.invalidate(Provenance::Input);
                }
            }
            ScreenEvent::WillLeave(_)
            | ScreenEvent::Unmount
            | ScreenEvent::Cover
            | ScreenEvent::Suspend => {
                self.close_keyboard(fx);
                self.clear_fields();
                if !matches!(event, ScreenEvent::Cover) {
                    self.preview_subtitles = false;
                    self.preview_raster.reset();
                }
            }
            ScreenEvent::Activate(elem) => self.activate(*elem, fx),
            ScreenEvent::FocusMoved { to, .. } => {
                if self.editing.is_some_and(|elem| elem != to.elem) {
                    if self.editing_display_number().is_some() {
                        self.finish_display_number(fx);
                    } else { self.close_keyboard(fx); }
                }
                if !self.rows().is_empty()
                    && to.elem >= ROW
                    && !self.header_keys(cx).contains(&to.elem)
                {
                    if let Some(rect) = self.rect(to.elem, cx) {
                        let rows = self.rows();
                        let action = rows.get((to.elem - ROW) as usize).map(|row| row.action);
                        let help_height = if action.is_some_and(|action| action.form_help().is_some()) { 68.0 } else { 0.0 };
                        let limit = if matches!(action, Some(Action::SaveSubtitles | Action::SaveDisplay | Action::SaveHome | Action::SavePlayback)) { 939.0 } else { 990.0 };
                        let upper = if matches!(action, Some(Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleStyling)))) {
                            // Present the gradient sample when returning from lower appearance
                            // controls, instead of scrolling the styling selector alone to the top.
                            (BODY_CLIP.y + 119.6 + self.subtitle_sample_height() + 268.6)
                                .min(limit - rect.h - help_height).max(230.0)
                        } else { 230.0 };
                        let bottom = rect.y + rect.h + help_height;
                        if rect.y < upper {
                            self.scroll = self.scroll.saturating_sub((upper - rect.y) as u32);
                        } else if bottom > limit {
                            self.scroll = self.scroll.saturating_add((bottom - limit) as u32);
                        }
                    }
                } else if self.header_keys(cx).contains(&to.elem) {
                    self.scroll = 0;
                }
                fx.invalidate(Provenance::Input);
            }
            ScreenEvent::Input(input) => match &input.kind {
                InputKind::Click { x, y, .. } | InputKind::Drag { x, y, .. } if self.subtitle_line_row()
                    .and_then(|elem| self.rect(elem, cx)).is_some_and(|rect| rect.contains(*x, *y) && BODY_CLIP.contains(*x, *y)) => {
                    if let Some(elem) = self.subtitle_line_row() {
                        if let Some(rect) = self.rect(elem, cx) {
                            let rail = widgets::tv_form_slider_rail(rect);
                            self.set_subtitle_line(SubtitleLinePosition::from_fraction((*x - rail.x) / rail.w), fx);
                            fx.push(Fx::Deliver(MachineId::Instance(self.instance), Delivery::Screen(ScreenEvent::Enter(
                                crate::ui::screen::Enter::Fresh { focus: crate::ui::screen::FocusTarget::Elem(self.key(elem)) }))));
                        }
                    }
                }
                InputKind::SystemKeyboard(up) => {
                    if !*up {
                        self.editing = None;
                    }
                    fx.invalidate(Provenance::Input);
                }
                InputKind::Text(edit) if self.editing.is_some() => self.edit(edit, fx),
                InputKind::Key { key, edge, sym, .. } if *edge != Edge::Up => {
                    if matches!(key, Key::Left | Key::Right) && cx.focus.current.is_some_and(|focus|
                        focus.entry == self.entry && Some(focus.elem) == self.subtitle_line_row()) {
                        let step = if *key == Key::Left { -1 } else { 1 };
                        self.set_subtitle_line(self.subtitle_line().step(step), fx);
                    } else if let Some(elem) = self.editing {
                        if *sym == crate::ui::consts::SDLK_BACKSPACE {
                            self.edit(&TextEdit::Backspace, fx);
                        } else if *key == Key::Back {
                            self.close_keyboard(fx);
                        } else if *key == Key::Ok {
                            if self.display_number_at(elem).is_some() {
                                self.finish_display_number(fx);
                            } else if self.preferences.page == Page::QuickConnect {
                                self.close_keyboard(fx);
                                self.submit(fx);
                            } else {
                                self.close_keyboard(fx);
                                let next = if elem < FIELD + 2 { elem + 1 } else { SUBMIT };
                                fx.push(Fx::Deliver(
                                    MachineId::Instance(self.instance),
                                    Delivery::Screen(ScreenEvent::Enter(
                                        crate::ui::screen::Enter::Fresh {
                                            focus: crate::ui::screen::FocusTarget::Elem(
                                                self.key(next),
                                            ),
                                        },
                                    )),
                                ));
                            }
                        } else if *key == Key::Left {
                            self.edit(&TextEdit::Left, fx);
                        } else if *key == Key::Right {
                            self.edit(&TextEdit::Right, fx);
                        } else if matches!(key, Key::Up | Key::Down) {
                            self.close_keyboard(fx);
                            return Handled::No;
                        } else {
                            return Handled::No;
                        }
                    } else if *key == Key::Back {
                        self.request(fx, ContentReq::Back);
                    } else {
                        return Handled::No;
                    }
                }
                _ => return Handled::No,
            },
            _ => return Handled::No,
        }
        Handled::Yes
    }
}

impl<H: SyncPlayLike> Focusable<H> for PreferencesScreen {
    fn groups(&self, cx: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        out.push(GroupSpec {
            id: HEADER,
            kind: GroupKind::Row { wrap: false },
            seat: Seat::Remembered,
            reachable: AxisMask::BOTH,
            edge: [EdgeRule::Geometric; 4],
            extent: HEADER_FRAME,
            len: self.header_keys(cx).len(),
            elem: ElemKind::Bare,
        });
        out.push(GroupSpec {
            id: BODY,
            kind: GroupKind::Column,
            seat: Seat::Remembered,
            reachable: AxisMask::BOTH,
            edge: [EdgeRule::Geometric; 4],
            extent: BODY_CLIP,
            len: self.keys().len(),
            elem: ElemKind::Bare,
        });
    }
    fn group_of(&self, elem: &u32, cx: &Cx<'_, H>) -> Option<GroupId> {
        if self.header_keys(cx).contains(elem) {
            Some(HEADER)
        } else {
            self.keys().contains(elem).then_some(BODY)
        }
    }
    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, cx: &Cx<'_, H>) -> Step<u32> {
        let Some(group) = self.group_of(&key.elem, cx) else {
            return Step::Edge;
        };
        let keys = if group == HEADER {
            self.header_keys(cx)
        } else {
            self.keys()
        };
        let Some(index) = keys.iter().position(|elem| *elem == key.elem) else {
            return Step::Edge;
        };
        if group == BODY && self.preferences.page == Page::Home {
            if let Some(Action::HomeOrder(row, down)) = self.rows().get(index).map(|row| row.action) {
                let first = HOME_FIXED_ROWS;
                let end = first + 2 * self.home_libraries().len();
                let next = match dir {
                    Dir::Left if down => index.checked_sub(1),
                    Dir::Right if !down => Some(index + 1),
                    Dir::Up if row > 0 => index.checked_sub(2),
                    Dir::Up => first.checked_sub(1),
                    Dir::Down if row + 1 < self.home_libraries().len() => Some(index + 2),
                    Dir::Down => Some(end),
                    _ => None,
                };
                return next.and_then(|index| keys.get(index)).map_or(Step::Edge, |elem| Step::Move(self.key(*elem)));
            }
        }
        let next = match (group == HEADER, dir) {
            (true, Dir::Left) | (false, Dir::Up) => index.checked_sub(1),
            (true, Dir::Right) | (false, Dir::Down) => Some(index + 1),
            _ => None,
        };
        next.and_then(|index| keys.get(index))
            .map_or(Step::Edge, |elem| Step::Move(self.key(*elem)))
    }
    fn place(&self, elem: &u32, cx: &Cx<'_, H>, _: At) -> Option<Placed> {
        let rect = self.rect(*elem, cx)?;
        Some(Placed {
            rect,
            rest_rect: rect,
            clip: if self.header_keys(cx).contains(elem) {
                HEADER_FRAME
            } else {
                BODY_CLIP
            },
            index: None,
        })
    }
    fn reconcile(&self, want: FocusKey<u32>, cx: &Cx<'_, H>) -> FocusKey<u32> {
        if self.rect(want.elem, cx).is_some() {
            self.key(want.elem)
        } else if want.elem == PLAYER {
            self.key(SEARCH)
        } else {
            self.key(self.keys().first().copied().unwrap_or(BACK))
        }
    }
    fn seat(&self, group: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(if group == HEADER {
            ACCOUNT
        } else {
            self.keys().first().copied().unwrap_or(BACK)
        })
    }
}

fn enabled(value: bool) -> String {
    if value {
        msg::settings_playback_instant_dpad_seeking_on()
    } else {
        msg::settings_playback_instant_dpad_seeking_off()
    }
    .into()
}

fn text(
    p: Painter,
    measure: &dyn nj_machine::machine::Measure,
    rect: Rect,
    value: &str,
    size: i32,
    ink: [f32; 4],
    center: bool,
) {
    let label = measure.fit_line(value, rect.w, size, false);
    Label::new(label.as_ptr(), size, ink)
        .h(if center { HAlign::Center } else { HAlign::Left })
        .draw(p, rect);
}

impl<H: MetadataLike + SyncPlayLike> Screen<H> for PreferencesScreen {
    fn name(&self) -> &'static str {
        "user_preferences"
    }
    fn state(&self) -> &dyn LogicalState {
        self
    }
    fn crumb(&self, _: &Cx<'_, H>) -> Option<std::borrow::Cow<'_, str>> {
        None
    }
    fn prepare(&mut self, _: &mut crate::ui::frame::Budget, _: &Cx<'_, H>) { self.preview_raster.prepare(); }
    fn render(&self) -> RenderStrategy {
        RenderStrategy::Page
    }
    fn strip_reachable(&self) -> bool {
        false
    }
    fn draw(&mut self, f: &mut DrawFrame<'_, '_, H>) {
        let p = f.painter.alpha(f.page_alpha);
        let focus = f
            .focus
            .current
            .filter(|key| key.entry == self.entry)
            .map(|key| key.elem);
        theme::draw_stock_page(p);
        widgets::draw_tv_page_header(
            p,
            f.measure,
            HEADER_FRAME,
            self.title(),
            Rect::new(219.0, 0.0, 850.0, 117.0),
            theme::size::HEADLINE,
        );
        for (elem, icon) in [
            (BACK, Icon::BackArrow),
            (HOME, Icon::Home),
            (GROUP, Icon::SyncPlayGroup),
        ] {
            if let Some(rect) = self.rect(elem, f.cx) {
                icons::draw(
                    p,
                    icon,
                    rect.inset(18.5),
                    if focus == Some(elem) || elem == GROUP && H::syncplay(f.cx).member.is_some() {
                        theme::stock_accent()
                    } else {
                        theme::stock_header_ink()
                    },
                );
            }
        }
        if let Some(rect) = self.rect(PLAYER, f.cx) {
            widgets::TvLibraryChrome::draw_audio_player(p, rect, focus == Some(PLAYER));
        }
        let account = self.rect(ACCOUNT, f.cx).unwrap();
        if self.preferences.page == Page::Root {
            p.rrect(
                account,
                account.w / 2.0,
                account.h / 2.0,
                theme::JELLYFIN_DIALOG_FOCUS,
            );
        }
        widgets::TvLibraryChrome::draw(
            H::detail_chrome(f.cx),
            p,
            [
                self.rect(SEARCH, f.cx).unwrap(),
                account,
                Rect::new(1758.0, 22.0, 119.0, 75.0),
            ],
            [
                focus == Some(SEARCH),
                self.preferences.page == Page::Root || focus == Some(ACCOUNT),
            ],
            38.0,
            theme::size::LABEL,
        );
        {
            let _clip = f.clip(p, BODY_CLIP);
            match self.preferences.page {
                Page::Root => {
                    let y = self.scroll as f32;
                    text(
                        p,
                        f.measure,
                        Rect::new(243.0, 256.0 - y, 1434.0, 66.0),
                        &self.preferences.name,
                        theme::size::DISPLAY,
                        theme::stock_text(),
                        false,
                    );
                    text(
                        p,
                        f.measure,
                        Rect::new(243.0, 968.0 - y, 1434.0, 66.0),
                        msg::jellyfin_user_heading(),
                        theme::size::DISPLAY,
                        theme::stock_text(),
                        false,
                    );
                    for (index, row) in self.rows().iter().enumerate() {
                        let elem = ROW + index as u32;
                        let rect = self.rect(elem, f.cx).unwrap();
                        if rect.intersect(BODY_CLIP).h <= 0.0 {
                            continue;
                        }
                        let selected = focus == Some(elem);
                        if selected {
                            p.rrect(rect, 5.0, 5.0, theme::stock_accent());
                        }
                        let ink = if selected {
                            theme::TINT_WHITE
                        } else {
                            theme::stock_text()
                        };
                        icons::draw(
                            p,
                            row.icon,
                            Rect::new(rect.x + 15.0, rect.cy() - 18.0, 36.0, 36.0),
                            ink,
                        );
                        text(
                            p,
                            f.measure,
                            Rect::new(rect.x + 82.0, rect.y, rect.w - 90.0, rect.h),
                            row.name,
                            theme::size::LABEL,
                            ink,
                            false,
                        );
                        p.rrect(
                            Rect::new(rect.x, rect.y + rect.h - 1.0, rect.w, 1.0),
                            0.0,
                            0.0,
                            theme::stock_panel(),
                        );
                    }
                }
                Page::QuickConnect | Page::Profile => {
                    let profile = self.preferences.page == Page::Profile;
                    if profile {
                        icons::draw(
                            p,
                            Icon::User,
                            Rect::new(253.0, 211.0, 156.0, 156.0),
                            theme::TINT_WHITE,
                        );
                        text(
                            p,
                            f.measure,
                            Rect::new(485.0, 229.0, 1150.0, 80.0),
                            &self.preferences.name,
                            theme::size::HEADLINE,
                            theme::stock_text(),
                            false,
                        );
                    } else {
                        text(
                            p,
                            f.measure,
                            Rect::new(63.0, 229.0, 1458.0, 66.0),
                            msg::jellyfin_user_quick_connect(),
                            theme::size::DISPLAY,
                            theme::stock_text(),
                            false,
                        );
                        TextView::new(
                            msg::jellyfin_user_quick_instruction(),
                            theme::size::LABEL,
                            theme::stock_text(),
                        )
                        .with_measure(f.measure)
                        .max_lines(3)
                        .draw(p, Rect::new(63.0, 330.0, 1458.0, 100.0));
                    }
                    let labels = if profile {
                        vec![
                            msg::jellyfin_user_current_password(),
                            msg::jellyfin_user_new_password(),
                            msg::jellyfin_user_confirm_password(),
                        ]
                    } else {
                        vec![msg::jellyfin_user_code()]
                    };
                    for (index, label) in labels.into_iter().enumerate() {
                        let elem = FIELD + index as u32;
                        let rect = self.rect(elem, f.cx).unwrap();
                        let selected = focus == Some(elem);
                        text(
                            p,
                            f.measure,
                            Rect::new(rect.x, rect.y - 47.0, rect.w, 44.0),
                            label,
                            theme::size::LABEL,
                            if selected {
                                theme::stock_accent()
                            } else {
                                theme::stock_text()
                            },
                            false,
                        );
                        p.rrect(rect, 5.0, 5.0, theme::stock_field());
                        if selected {
                            p.rring(rect, 5.0, 3.0, theme::stock_select_focus());
                        }
                        let value = if profile {
                            std::iter::repeat_n('•', self.fields[index].text().chars().count())
                                .collect::<String>()
                        } else {
                            self.fields[index].text().to_owned()
                        };
                        text(
                            p,
                            f.measure,
                            rect.inset(16.0),
                            &value,
                            theme::size::LABEL,
                            theme::stock_text(),
                            false,
                        );
                    }
                    let submit = self.rect(SUBMIT, f.cx).unwrap();
                    p.rrect(submit, 5.0, 5.0, theme::stock_accent());
                    text(
                        p,
                        f.measure,
                        submit,
                        if profile {
                            msg::jellyfin_user_save_password()
                        } else {
                            msg::jellyfin_user_authorize()
                        },
                        theme::size::LABEL,
                        theme::TINT_WHITE,
                        true,
                    );
                    if self.receipt.is_some() || self.result.is_some() {
                        let label = if self.receipt.is_some() {
                            msg::jellyfin_user_working()
                        } else if self.result == Some(true) {
                            msg::jellyfin_user_success()
                        } else {
                            msg::jellyfin_user_failed()
                        };
                        text(
                            p,
                            f.measure,
                            Rect::new(
                                submit.x,
                                if profile { 905.0 } else { 715.0 },
                                submit.w,
                                44.0,
                            ),
                            label,
                            theme::size::LABEL,
                            theme::stock_text(),
                            true,
                        );
                    }
                }
                Page::Display | Page::Controls | Page::Playback | Page::Subtitles | Page::Home => {
                    let page = self.preferences.page;
                    let scroll = self.scroll as f32;
                    let title = match page {
                        Page::Display => msg::jellyfin_user_localization(),
                        Page::Home => msg::browse_chrome_home(),
                        Page::Playback => msg::jellyfin_settings_audio_heading(),
                        Page::Subtitles => msg::jellyfin_user_subtitles(),
                        _ => msg::jellyfin_user_controls(),
                    };
                    text(
                        p,
                        f.measure,
                        Rect::new(231.0, 229.0 - scroll, 1458.0, 66.0),
                        title,
                        theme::size::DISPLAY,
                        theme::stock_text(),
                        false,
                    );
                    if page == Page::Display && nj_platform::i18n::saved_preference() != nj_platform::i18n::current().preference() {
                        text(p, f.measure, Rect::new(235.0, 480.0 - scroll, 1454.0, 44.0),
                            msg::settings_language_pending(), theme::size::LABEL, theme::stock_caption(), false);
                    }
                    if page == Page::Playback {
                        text(
                            p,
                            f.measure,
                            Rect::new(231.0, 951.0 - scroll, 1458.0, 66.0),
                            msg::jellyfin_settings_video_quality(),
                            theme::size::DISPLAY,
                            theme::stock_text(),
                            false,
                        );
                    }
                    if page == Page::Subtitles {
                        if let Some(prefs) = self.account_prefs() {
                            let help = match self.subtitle_draft.as_ref().map_or(prefs.subtitle_mode, |draft| draft.mode) {
                                SubtitleMode::Default => msg::jellyfin_settings_mode_default_help(),
                                SubtitleMode::Smart => msg::jellyfin_settings_mode_smart_help(),
                                SubtitleMode::OnlyForced => {
                                    msg::jellyfin_settings_mode_forced_help()
                                }
                                SubtitleMode::Always => msg::jellyfin_settings_mode_always_help(),
                                SubtitleMode::None => msg::jellyfin_settings_mode_none_help(),
                            };
                            TextView::new(help, theme::size::LABEL, theme::stock_caption())
                                .with_measure(f.measure)
                                .max_lines(2)
                                .draw(p, Rect::new(235.0, 606.0 - scroll, 1454.0, 82.0));
                        }
                    }
                    if self.account_failed || self.account_receipt.is_some() || matches!(self.preferences.page, Page::Playback | Page::Display | Page::Subtitles | Page::Home) && (self.receipt.is_some() || self.result == Some(false)) {
                        let message = if self.account_failed || self.result == Some(false) {
                            msg::jellyfin_user_failed()
                        } else {
                            msg::jellyfin_user_working()
                        };
                        text(
                            p,
                            f.measure,
                            Rect::new(231.0, 290.0 - scroll, 1458.0, 35.0),
                            message,
                            theme::size::CAPTION,
                            theme::stock_caption(),
                            false,
                        );
                    }
                    let rows = self.rows();
                    for (index, row) in rows.iter().enumerate() {
                        let elem = ROW + index as u32;
                        let rect = self.rect(elem, f.cx).unwrap();
                        if page == Page::Subtitles && matches!(row.action, Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleStyling))) {
                            let height = self.subtitle_sample_height();
                            let sample = Rect::new(231.0, rect.y - 268.6 - height, 1458.0, height);
                            text(p, f.measure, Rect::new(231.0, sample.y - 119.6, 1458.0, 65.6),
                                msg::jellyfin_user_subtitle_appearance(), theme::size::DISPLAY, theme::stock_text(), false);
                            let purple = [170.0/255.0, 92.0/255.0, 195.0/255.0, 1.0];
                            let cyan = [0.0, 164.0/255.0, 220.0/255.0, 1.0];
                            // CSS 140 degree gradient projected onto the measured TV sample panel.
                            let horizontal = 0.6428*sample.w / (0.6428*sample.w + 0.7660*sample.h);
                            let mix = |t: f32| std::array::from_fn(|i| purple[i] + (cyan[i]-purple[i])*t);
                            p.grad4(sample, [purple, mix(horizontal), cyan, mix(1.0-horizontal)]);
                            if let Some(style) = self.subtitle_preview_style() {
                                if !self.preview_raster.draw_inline(p, style, Rect::new(sample.x+73.0, sample.y+49.0, sample.w-146.0, sample.h-98.0)) {
                                    let message = self.preview_raster.error(style).map_or(msg::jellyfin_user_working(), crate::player::ass::Fault::message);
                                    text(p, f.measure, sample, message, theme::size::LABEL, theme::stock_text(), true);
                                }
                            }
                            TextView::new(msg::jellyfin_user_subtitle_appearance_disclaimer(), theme::size::LABEL, theme::stock_caption())
                                .with_measure(f.measure).max_lines(2).draw(p, Rect::new(231.0, rect.y - 208.0, 1458.0, 96.0));
                        }
                        if matches!(row.action, Action::VerticalSubtitleLine) {
                            widgets::draw_tv_form_slider(p, f.measure, rect, row.name, self.subtitle_line().fraction(), focus == Some(elem));
                            if let Some(help) = row.action.form_help() {
                                TextView::new(help, theme::size::LABEL, theme::stock_caption())
                                    .with_measure(f.measure).max_lines(2)
                                    .draw(p, Rect::new(rect.x + 4.0, rect.y + rect.h + 3.0, rect.w, 68.0));
                            }
                            continue;
                        }
                        if matches!(row.action, Action::PreviewSubtitles) {
                            widgets::draw_tv_form_checkbox(p, f.measure, rect, row.name, focus == Some(elem), self.preview_subtitles);
                            continue;
                        }
                        if matches!(row.action, Action::Settings(SettingsPage::NativePicker(PickerKind::DisplayTheme))) {
                            text(p, f.measure, Rect::new(231.0, rect.y - 126.0, 1458.0, 62.0),
                                msg::jellyfin_user_display(), theme::size::DISPLAY, theme::stock_text(), false);
                        }
                        if matches!(row.action, Action::LibraryPageSize) {
                            text(p, f.measure, Rect::new(231.0, rect.y - 126.0, 1458.0, 62.0),
                                msg::jellyfin_user_display_libraries(), theme::size::DISPLAY, theme::stock_text(), false);
                        }
                        if matches!(row.action, Action::NextUpDays) {
                            text(p, f.measure, Rect::new(231.0, rect.y - 126.0, 1458.0, 62.0),
                                msg::browse_home_hub_next_up(), theme::size::DISPLAY, theme::stock_text(), false);
                        }
                        if matches!(row.action, Action::AutoNextEpisode) {
                            text(p, f.measure, Rect::new(231.0, rect.y - 126.0, 1458.0, 62.0),
                                msg::jellyfin_user_playback_advanced(), theme::size::DISPLAY, theme::stock_text(), false);
                        }
                        if matches!(row.action, Action::DtsToggle) {
                            text(p, f.measure, Rect::new(231.0, rect.y - 126.0, 1458.0, 62.0),
                                msg::jellyfin_user_video_advanced(), theme::size::DISPLAY, theme::stock_text(), false);
                        }
                        if matches!(row.action, Action::Settings(SettingsPage::NativePicker(PickerKind::SegmentAction(target))) if target.kind == crate::jf::video_preferences::SegmentKind::Intro) {
                            text(p, f.measure, Rect::new(231.0, rect.y - 126.0, 1458.0, 62.0),
                                msg::jellyfin_user_segment_actions(), theme::size::DISPLAY, theme::stock_text(), false);
                        }
                        let selected = focus == Some(elem);
                        let heading_room = if matches!(row.action, Action::HomeGroup(_)) { 170.0 }
                            else if row.action.home_library_index().is_some() || matches!(row.action, Action::HomeOrder(_, _)) { 113.0 }
                            else { 40.0 };
                        if rect.y + rect.h < BODY_CLIP.y - 40.0
                            || rect.y > BODY_CLIP.y + BODY_CLIP.h + heading_room
                        {
                            continue;
                        }
                        let label_ink = if selected {
                            theme::stock_accent()
                        } else {
                            theme::stock_text()
                        };
                        if let Action::HomeOrder(view, down) = row.action {
                            if !down {
                                let y = rect.y - 7.8;
                                if view == 0 {
                                    text(p, f.measure, Rect::new(231.0, y - 110.0, 1458.0, 72.0),
                                        msg::jellyfin_user_home_library_order(), theme::size::DISPLAY,
                                        theme::stock_text(), false);
                                }
                                p.rrect(Rect::new(231.0, y, 1458.0, HOME_ORDER_ROW), 0.0, 0.0, theme::stock_panel());
                                let circle = Rect::new(260.0, y + 7.0, 77.0, 77.0);
                                p.rrect(circle, 38.5, 38.5, theme::stock_accent());
                                icons::draw(p, Icon::LibraryMixed, circle.inset(21.0), theme::TINT_WHITE);
                                if let Some(library) = self.home_libraries().get(view) {
                                    text(p, f.measure, Rect::new(365.0, y, 1080.0, HOME_ORDER_ROW),
                                        &library.name, theme::size::LABEL, theme::stock_text(), false);
                                }
                            }
                            if selected { p.rrect(rect.inset(4.0), 36.0, 36.0, theme::stock_accent()); }
                            icons::draw(p, row.icon, rect.inset(23.0), if selected { theme::TINT_WHITE } else { theme::stock_text() });
                            continue;
                        }
                        if matches!(row.action, Action::DefaultTrack | Action::RememberAudio | Action::RememberSubtitle | Action::AutoNextEpisode | Action::NextVideoOverlay | Action::EpisodeHomeImages | Action::DetailBackdrops | Action::NextUpRewatch | Action::ThemeSongs | Action::ThemeVideos | Action::FastImageFade | Action::BlurHash | Action::LimitSupportedResolution | Action::DtsToggle | Action::TruehdToggle | Action::HidePlayed | Action::HomeLibrary(_) | Action::HomeMedia(_) | Action::HomeGroup(_) | Action::RenderPgs | Action::AlwaysBurnSubtitles) {
                            let library_index = row.action.home_library_index();
                            let library = library_index.and_then(|index| self.home_libraries().get(index));
                            if let Some(library) = library {
                                let previous_library = index.checked_sub(1).and_then(|index| rows.get(index))
                                    .and_then(|row| row.action.home_library_index());
                                if previous_library != library_index {
                                    text(p, f.measure, Rect::new(rect.x, rect.y - 113.0, rect.w, 72.0),
                                        &library.name, theme::size::DISPLAY, theme::stock_text(), false);
                                }
                            }
                            let folder = match row.action {
                                Action::HomeGroup(index) => self.grouping_options().get(index),
                                _ => None,
                            };
                            if matches!(row.action, Action::HomeGroup(0)) {
                                text(p, f.measure, Rect::new(231.0, rect.y - 165.0, 1458.0, 72.0),
                                    msg::jellyfin_user_home_library_folders(), theme::size::DISPLAY, theme::stock_text(), false);
                                text(p, f.measure, Rect::new(231.0, rect.y - 83.0, 1458.0, 50.0),
                                    msg::jellyfin_user_home_group_description(), theme::size::LABEL, theme::stock_text(), false);
                            }
                            let checked = match row.action {
                                Action::LimitSupportedResolution => self.playback().install.limit_resolution,
                                Action::NextVideoOverlay => self.playback().overlay(),
                                Action::EpisodeHomeImages => self.display().choices.episode_home_images,
                                Action::ThemeSongs => self.display().choices.theme_media.songs,
                                Action::ThemeVideos => self.display().choices.theme_media.videos,
                                Action::FastImageFade => self.display().choices.artwork.fast_fade,
                                Action::BlurHash => self.display().choices.artwork.blurhash,
                                Action::DetailBackdrops => self.display().choices.detail_backdrops,
                                Action::NextUpRewatch => self.display().choices.next_up.rewatch,
                                Action::DtsToggle => self.playback().install.dts.is_on(),
                                Action::TruehdToggle => self.playback().install.truehd.is_on(),
                                Action::RenderPgs => self.subtitle_burn().render_pgs,
                                Action::AlwaysBurnSubtitles => self.subtitle_burn().always_transcoding,
                                _ => self.account_prefs().is_some_and(|prefs| match row.action {
                                Action::RememberAudio => prefs.remember_audio,
                                Action::RememberSubtitle => prefs.remember_subtitle,
                                Action::AutoNextEpisode => prefs.auto_next_episode,
                                Action::HidePlayed => prefs.hide_played_in_latest,
                                Action::HomeLibrary(_) => library.is_some_and(|library| prefs.library_in_home(&library.id)),
                                Action::HomeMedia(_) => library.is_some_and(|library| prefs.library_in_my_media(&library.id)),
                                Action::HomeGroup(_) => folder.is_some_and(|folder| prefs.folder_grouped(&folder.id)),
                                _ => prefs.play_default_audio_track,
                            }) };
                            let check = Rect::new(rect.x, rect.cy() - 24.5, 49.0, 49.0);
                            if checked {
                                p.rrect(check, 4.0, 4.0, theme::stock_accent());
                                icons::draw(p, Icon::Check, check.inset(8.0), theme::TINT_WHITE);
                            } else {
                                p.rring(check, 4.0, 3.0, theme::stock_text());
                            }
                            if selected {
                                p.rring(check, 4.0, 3.0, theme::TINT_WHITE);
                            }
                            text(
                                p,
                                f.measure,
                                Rect::new(rect.x + 65.0, rect.y, rect.w - 65.0, rect.h),
                                folder.map_or(row.name, |folder| folder.name.as_str()),
                                theme::size::LABEL,
                                theme::stock_text(),
                                false,
                            );
                            if let Some(help) = row.action.form_help() {
                                TextView::new(help, theme::size::LABEL, theme::stock_caption())
                                    .with_measure(f.measure).max_lines(2)
                                    .draw(p, Rect::new(rect.x + 4.0, rect.y + rect.h - 3.0, rect.w - 4.0, 68.0));
                            }
                            if matches!(row.action, Action::HomeGroup(index) if index + 1 == self.grouping_options().len()) {
                                text(p, f.measure, Rect::new(235.0, rect.y + rect.h + 10.0, 1458.0, 50.0),
                                    msg::jellyfin_user_home_group_help(), theme::size::LABEL, theme::stock_caption(), false);
                            }
                            continue;
                        }
                        if matches!(row.action, Action::SaveSubtitles | Action::SaveDisplay | Action::SaveHome | Action::SavePlayback) {
                            let button = if selected { rect.scaled(1.2) } else { rect };
                            p.rrect(button, 5.0, 5.0, theme::stock_accent());
                            let label = if self.saving_subtitles || self.saving_home || self.saving_playback || self.receipt.is_some() { msg::jellyfin_user_working() } else { row.name };
                            let size = if selected { 32 } else { theme::size::LABEL };
                            let label = f.measure.fit_line(label, button.w, size, true);
                            Label::new(label.as_ptr(), size, theme::TINT_WHITE).bold().h(HAlign::Center).draw(p, button);
                            if self.result == Some(true) {
                                text(p, f.measure, Rect::new(rect.x, button.y + button.h + 12.0, rect.w, 44.0),
                                    msg::jellyfin_user_settings_saved(), theme::size::LABEL, theme::stock_caption(), true);
                            }
                            continue;
                        }
                        let home_section;
                        let label = if let Action::Settings(SettingsPage::NativePicker(PickerKind::HomeSection(slot))) = row.action {
                            home_section = msg::jellyfin_user_home_section_number(i64::from(slot) + 1);
                            &home_section
                        } else { row.name };
                        text(
                            p,
                            f.measure,
                            Rect::new(rect.x, rect.y - 47.0, rect.w, 44.0),
                            label,
                            theme::size::LABEL,
                            label_ink,
                            false,
                        );
                        p.rrect(rect, 5.0, 5.0, theme::stock_field());
                        if selected {
                            p.rring(rect, 5.0, 2.0, theme::stock_select_focus());
                        }
                        if matches!(row.action, Action::Settings(SettingsPage::NativePicker(PickerKind::HomeOrientation))) {
                            text(p, f.measure, Rect::new(rect.x + 4.0, rect.y + rect.h + 4.0, rect.w, 44.0),
                                msg::jellyfin_user_home_orientation_help(), theme::size::LABEL,
                                theme::stock_caption(), false);
                        }
                        let value = self.form_value(row.action);
                        text(
                            p,
                            f.measure,
                            Rect::new(rect.x + 17.0, rect.y, rect.w - 90.0, rect.h),
                            &value,
                            theme::size::HEADLINE,
                            theme::stock_text(),
                            false,
                        );
                        if DisplayNumber::from_action(row.action).is_some() {
                            let help = if self.result == Some(false) && selected {
                                msg::jellyfin_user_failed()
                            } else { row.action.form_help().unwrap_or_default() };
                            {
                                TextView::new(help, theme::size::LABEL, theme::stock_caption())
                                    .with_measure(f.measure).max_lines(2)
                                    .draw(p, Rect::new(rect.x, rect.y + rect.h + 3.0, rect.w, 68.0));
                            }
                            continue;
                        }
                        icons::draw(
                            p,
                            Icon::ChevronDown,
                            Rect::new(rect.x + rect.w - 55.0, rect.cy() - 16.0, 32.0, 32.0),
                            theme::stock_text(),
                        );
                        let codec_help = match row.action {
                            Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleBurn)) => Some(msg::jellyfin_user_burn_subtitles_help()),
                            Action::Settings(SettingsPage::NativePicker(PickerKind::SubtitleStyling)) => Some(self.subtitle_text().styling.help()),
                            Action::Settings(SettingsPage::NativePicker(PickerKind::PreferredVideoCodec)) => Some(msg::jellyfin_user_preferred_video_codec_help()),
                            Action::Settings(SettingsPage::NativePicker(PickerKind::PreferredVideoAudioCodec)) => Some(msg::jellyfin_user_preferred_audio_codec_help()),
                            _ => None,
                        };
                        if let Some(help) = codec_help {
                            TextView::new(help, theme::size::LABEL, theme::stock_caption())
                                .with_measure(f.measure).max_lines(2)
                                .draw(p, Rect::new(rect.x, rect.y + rect.h + 3.0, rect.w, 68.0));
                        }
                    }
                }
            }
        }
        let mut keys = self.header_keys(f.cx);
        keys.extend(self.keys());
        for elem in keys {
            if let Some(placed) = <Self as Focusable<H>>::place(self, &elem, f.cx, At::Drawn) {
                f.stop(
                    p,
                    Stop {
                        key: self.key(elem),
                        rect: placed.rect,
                        rest_rect: placed.rest_rect,
                        clip: placed.clip,
                        hover: Hover::Focus,
                        activate: Activate::Direct,
                    },
                );
            }
        }
        // The stock preview is a non-modal overlay above the settings form. Focusing the line
        // slider shows it temporarily; the checkbox pins it while the user moves to other rows.
        if self.preview_subtitles || focus.is_some_and(|elem| Some(elem) == self.subtitle_line_row()) {
            if let Some(style) = self.subtitle_preview_style() {
                if !self.preview_raster.draw_full(p, style) {
                    let message = self.preview_raster.error(style).map_or(msg::jellyfin_user_working(), crate::player::ass::Fault::message);
                    text(p, f.measure, Rect::new(231.0, 500.0, 1458.0, 80.0), message, theme::size::LABEL, theme::stock_caption(), true);
                }
            }
        }
    }
}

#[cfg(test)]
mod subtitle_draft_tests {
    use super::*;
    use crate::catalog::session::{SubtitlePosition, SubtitleSize};

    #[test]
    fn display_picker_updates_only_the_display_draft() {
        let saved = DisplayDraft { language: Default::default(), choices: Default::default() };
        let mut draft = saved;
        let target = crate::jf::preferences::DateLocaleTarget { sid: crate::catalog::ServerId::from_raw(1), binding: (1, 1) };
        let locale = nj_platform::i18n::DateLocale::from_tag("de");
        draft.apply(PickerKind::DateTimeLocale(target), &PreferenceDraftChoice::DateLocale(locale));
        assert_eq!(draft.choices.date_locale, locale);
        assert_ne!(saved.choices.date_locale, draft.choices.date_locale);
        draft.apply(PickerKind::SubtitleMode, &PreferenceDraftChoice::DateLocale(Default::default()));
        assert_eq!(draft.choices.date_locale, locale);
    }

    #[test]
    fn playback_picker_stages_local_and_install_fields() {
        use crate::jf::video_preferences::{AudioChannels, SkipDirection, SkipLength, SkipTarget};
        use crate::catalog::session::{DirectPlayMode, VideoResolutionLimit};
        let saved = PlaybackDraft { local: Default::default(), install: crate::route::InstallPlaybackDraft {
            direct_play: DirectPlayMode::Auto, resolution: VideoResolutionLimit::Auto, limit_resolution: false,
            codecs: Default::default(), dts: crate::catalog::session::DtsPassthrough::Off,
            truehd: crate::catalog::session::DtsPassthrough::Off,
        }};
        let mut draft = saved;
        draft.apply(PickerKind::VideoAudioChannels, &PreferenceDraftChoice::VideoAudioChannels(AudioChannels::Stereo));
        let target = SkipTarget { sid: crate::catalog::ServerId::from_raw(1), binding: (1,1), direction: SkipDirection::Back };
        draft.apply(PickerKind::PlaybackSkip(target), &PreferenceDraftChoice::PlaybackSkip(SkipLength::Seconds25));
        draft.apply(PickerKind::DirectPlay, &PreferenceDraftChoice::DirectPlay(DirectPlayMode::Disabled));
        assert_eq!(draft.local.channels, AudioChannels::Stereo);
        assert_eq!(draft.local.skips.back, SkipLength::Seconds25);
        assert_eq!(draft.install.direct_play, DirectPlayMode::Disabled);
        assert_eq!(saved.local.channels, AudioChannels::Auto);
        assert_eq!(saved.local.skips.back, SkipLength::Seconds10);
        assert_eq!(saved.install.direct_play, DirectPlayMode::Auto);
    }

    #[test]
    fn theme_picker_stages_the_display_choice_only() {
        use crate::jf::preferences::DisplayTheme;
        let saved = DisplayDraft { language: Default::default(), choices: Default::default() };
        let mut draft = saved;
        for theme in DisplayTheme::ALL {
            draft.apply(PickerKind::DisplayTheme, &PreferenceDraftChoice::DisplayTheme(theme));
            assert_eq!(draft.choices.theme, theme);
        }
        assert_eq!(saved.choices.theme, DisplayTheme::Dark);
    }

    #[test]
    fn subtitle_choices_update_only_the_form_draft() {
        let mut draft = SubtitleDraft { language: String::new(), mode: SubtitleMode::Default,
            size: SubtitleSize::Medium, position: SubtitlePosition::Low, burn: SubtitleBurnOptions::DEFAULT, text: SubtitleTextAppearance::DEFAULT };
        draft.apply(PickerKind::SubtitleLanguage, &PreferenceDraftChoice::Language("ger".into()));
        draft.apply(PickerKind::SubtitleMode, &PreferenceDraftChoice::Mode(SubtitleMode::Always));
        draft.apply(PickerKind::SubtitleSize, &PreferenceDraftChoice::Size(SubtitleSize::Large));
        draft.apply(PickerKind::SubtitlePosition, &PreferenceDraftChoice::Position(SubtitlePosition::High));
        draft.apply(PickerKind::SubtitleMode, &PreferenceDraftChoice::Language("eng".into()));
        assert_eq!(draft.language, "ger");
        assert_eq!(draft.mode, SubtitleMode::Always);
        assert_eq!(draft.size, SubtitleSize::Large);
        assert_eq!(draft.position, SubtitlePosition::High);
    }
}
