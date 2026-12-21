//! **A preference's choice list, as a page of the Settings stack** (`SettingsPage::Picker`). It
//! renders exactly what the field list's in-page submenu used to: crumb = the parent page's title,
//! title = the field's, the field's own explanation (see [`copy_text`]), one checked `Choice` row per option, opened on
//! the checked one.
//!
//! **Keys and ids.** A row's id is its option's [`Value`]; its focus key is the option's POSITION in
//! [`field_options`]' order (deterministic from the inputs, so a replay addresses the same row). The
//! Retry row of a failed account write takes [`RETRY_KEY`], a number no option list reaches.
//!
//! **The transaction.** The page owns it end to end: it adopts the parent's confirmed snapshot (or
//! loads one when there is none), asks the Direct Play *Forced* question before persisting it, and
//! asks for permission before *Download and install* fetches and loads the HBR kernel module,
//! submits through the same `AppFx::Preferences` paths, and pops on a DURABLE receipt. Choosing the
//! checked option pops without a write — except Size and Position,
//! which publish their live value before the write lands: there the checked row must also match the
//! STORED value, so OK on it after a failed write retries instead of popping over an unsaved pick. A failed write keeps the
//! page, shows the status and — for the account fields — a Retry row. BACK is held while an account
//! write is in flight, so the receipt always lands on a page that can publish it to its parent.
use super::*;
use crate::ui::decision_prompt::{DecisionPrompt, PromptStep};
use crate::ui::screen::{At, Dir, Focusable, GroupSpec, Placed, Step};
use super::super::family::{ALERT_GROUP, PreferenceDraftTarget};
use super::super::registry::PreferenceDraftChoice;
use super::super::registry::ALERT;

/// The Retry row's focus key: above any option position (the language list is a few hundred rows).
const RETRY_KEY: u32 = 1 << 20;
const NATIVE_BACK: u32 = RETRY_KEY + 1;
const NATIVE_BACK_GROUP: GroupId = GroupId(8);
const NATIVE_BACK_FRAME: crate::ui::Rect = crate::ui::Rect::new(22.0,22.0,75.0,75.0);
const TV_ROW_HEIGHT: f32 = 77.0;

#[derive(Clone, Debug, PartialEq, Eq)]
enum OptionId { Choice(Value), Retry }
#[derive(Clone, Debug)]
enum PickAction { Pick(Value), Retry }

struct PickerState {
    field: PickerKind, selected: u32, io: Io, quality: Quality, direct_play: DirectPlayMode,
    /// Position of the checked option (`u32::MAX` while none is).
    checked: u32, confirming: bool, affirmative: bool, alert_scroll: u32, native: bool,
    draft: Option<PreferenceDraftTarget>,
}
impl LogicalState for PickerState {
    fn write(&self, c: &mut Canon) {
        c.u8(self.field.code()).u32(self.selected).bool(self.io.busy).str(&self.io.status)
            .u8(self.quality.code()).u8(self.direct_play as u8).u32(self.checked)
            .bool(self.confirming).bool(self.affirmative).u32(self.alert_scroll).bool(self.native);
        c.option(self.draft, |c, target| target.write(c));
        if let PickerKind::LibraryLanding(target) = self.field { target.write(c); }
        if let PickerKind::PlaybackSkip(target) = self.field { target.write(c); }
        if let PickerKind::DateTimeLocale(target) = self.field { target.write(c); }
        if let PickerKind::NetworkBitrate(target) = self.field { target.write(c); }
        if let PickerKind::SegmentAction(target) = self.field { target.write(c); }
    }
    fn probe(&self, out: &mut String) {
        out.push_str(&format!("picker {:?} sel={} busy={} confirm={}", self.field, self.selected, self.io.busy, self.confirming));
    }
}

pub(crate) const SHAPE: &str = "PickerV1{field:u8,selection:u32,busy:bool,status:str,quality:u8,direct_play:u8,checked:u32,confirm:bool,affirm:bool,alert_scroll:u32,native:bool,preference_draft:opt<{owner:u32,sid:u32,binding:(u32,u32),field:u8,selected:u32}>,library_landing:if_selected<{sid:u32,instance:u32,token:u32,library:u64,kind:u8}>,playback_skip:if_selected<{sid:u32,instance:u32,token:u32,direction:u8}>,date_locale:if_selected<{sid:u32,instance:u32,token:u32}>,network_bitrate:if_selected<{sid:u32,instance:u32,token:u32,network:u8}>,segment_action:if_selected<{sid:u32,instance:u32,token:u32,kind:u8}>}";

pub(crate) struct PickerPage {
    entry: EntryId,
    form: FormTable<OptionId, PickAction, SettingsPage>,
    state: PickerState,
    copy: String,
    txn: Txn,
    alert: DecisionPrompt,
    /// The pick the open alert is asking about; committed only on its affirmative answer.
    awaiting: Option<Value>,
}

/// The picker's rows as a [`Form`], from plain inputs: one `Choice` per option (checked when it is
/// `current`), then — only after a failed account write — the Retry button in its own section.
fn option_form(options: Vec<(String, Value)>, current: &Value, busy: bool, retry: bool) -> Form<OptionId, PickAction, SettingsPage> {
    let mut choices = FormSection::new("");
    for (i, (label, value)) in options.into_iter().enumerate() {
        let mut row = Row::new(&label).checked(value == *current).dim(busy);
        // A language's name is the server's text, not the app's.
        if matches!(&value, Value::Language(code) if !code.is_empty()) { row = row.server_label(); }
        choices = choices.item_keyed(OptionId::Choice(value.clone()), RowKey(i as u32), RowKind::Choice, PickAction::Pick(value), row);
    }
    let retry = FormSection::new("").visible(retry).item_keyed(OptionId::Retry, RowKey(RETRY_KEY), RowKind::Button, PickAction::Retry,
        Row::new(nj_platform::i18n::msg::settings_audio_retry()).detail(nj_platform::i18n::msg::settings_audio_retry_detail()));
    Form::new().section(choices).section(retry)
}

impl PickerPage {
    pub(crate) fn new(entry: EntryId, field: PickerKind) -> Self {
        Self::with_layout(entry,field,false)
    }
    pub(crate) fn native(entry: EntryId, field: PickerKind) -> Self {
        Self::with_layout(entry,field,true)
    }
    pub(crate) fn draft(entry: EntryId, target: PreferenceDraftTarget) -> Self {
        let mut picker = Self::native(entry, target.field);
        picker.state.draft = Some(target);
        picker.rebuild(true);
        picker
    }
    fn with_layout(entry: EntryId, field: PickerKind, native:bool) -> Self {
        let mut s = Self { entry, form: FormTable::new(BAND),
            state: PickerState { field, selected: 0, io: Io { busy: false, status: String::new() },
                quality: crate::route::quality(), direct_play: crate::route::direct_play_mode(),
                checked: u32::MAX, confirming: false, affirmative: false, alert_scroll: 0, native, draft: None },
            copy: String::new(), txn: Txn::new(true),
            alert: DecisionPrompt::new(ALERT_GROUP, ALERT, ALERT + 1, nj_platform::i18n::msg::settings_cancel_c(), nj_platform::i18n::msg::settings_playback_enable_force_c()), awaiting: None };
        if native { s.form.table.set_plain_row_height(TV_ROW_HEIGHT); }
        s.rebuild(true);
        s
    }
    fn current(&self) -> Value {
        if let Some(target) = self.state.draft {
            if let Some((_, value)) = self.options().get(target.selected as usize) { return value.clone(); }
        }
        resolve_value(self.state.field, self.state.quality, self.state.direct_play, self.txn.prefs())
    }
    /// Whether the STORED setting already is `value`. Only Size and Position can differ from
    /// [`Self::current`]: they publish the live value before the write lands, so after a failed
    /// write the checked row is live but not on disk, and OK on it must retry rather than pop.
    fn durable(&self, value: &Value) -> bool {
        match value {
            Value::NetworkBitrate(target, value) => target.configured() == Some(*value),
            Value::SegmentAction(target, value) => target.current() == *value,
            Value::VideoResolution(value) => crate::catalog::session::current_video_resolution() == *value,
            Value::PreferredVideoCodec(value) => crate::catalog::session::current_transcode_codecs().video == *value,
            Value::PreferredVideoAudioCodec(value) => crate::catalog::session::current_transcode_codecs().audio == *value,
            Value::SubtitleSize(v) => crate::catalog::session::peek().subtitle_size() == *v,
            Value::SubtitlePosition(v) => crate::catalog::session::peek().subtitle_position() == *v
                && crate::catalog::session::current_subtitle_text().line_position.is_none(),
            _ => true,
        }
    }
    /// Position of the checked option right now. Size and Position publish their live value the
    /// moment a pick is made (before the write lands), so this can move without a receipt.
    fn checked_position(&self) -> u32 {
        let current = self.current();
        self.options().iter().position(|(_, v)| *v == current).map_or(u32::MAX, |i| i as u32)
    }
    fn options(&self)->Vec<(String,Value)> {
        if self.state.native { return native_options(self.state.field, self.state.quality, self.state.direct_play, self.txn.prefs()); }
        field_options(self.state.field,self.state.quality,self.state.direct_play,self.txn.prefs())
    }

    fn layout(&self)->RouteLayout {
        use crate::ui::{Rect,table::{FIRST_HEADER_CAP_OFFSET, TOP_PAD, PAD_V,SIDE}};
        if !self.state.native{return RouteLayout::screen();}
        let count=self.form.table.n_rows().clamp(1,9) as f32;
        let y=(412.0-(count-5.0)*38.5_f32).max(266.0);
        let width=match self.state.field {
            PickerKind::SubtitleMode=>294.0,
            PickerKind::SubtitleSize => match nj_platform::i18n::current().language() {
                nj_platform::i18n::Language::En => 287.45,
                _ => 330.0,
            },
            PickerKind::SubtitleWeight=>222.0,
            PickerKind::SubtitleStyling=>240.91,
            PickerKind::SubtitleFont => match nj_platform::i18n::current().language() {
                nj_platform::i18n::Language::En => 285.92,
                _ => 370.0,
            },
            PickerKind::SubtitleShadow => match nj_platform::i18n::current().language() {
                nj_platform::i18n::Language::En => 311.48,
                _ => 390.0,
            },
            PickerKind::SubtitleColor => match nj_platform::i18n::current().language() {
                nj_platform::i18n::Language::En => 272.44,
                _ => 330.0,
            },
            PickerKind::SubtitleBurn => match nj_platform::i18n::current().language() {
                nj_platform::i18n::Language::En => 901.125,
                nj_platform::i18n::Language::De => 1060.0,
                _ => 1100.0,
            },
            PickerKind::PlaybackSkip(_)=>286.0,
            PickerKind::DisplayLanguage=>310.0,
            PickerKind::Screensaver | PickerKind::DisplayTheme=>440.0,
            PickerKind::DateTimeLocale(_)=>550.0,
            PickerKind::NetworkBitrate(_)=>310.0,
            PickerKind::PreferredVideoCodec=>222.9,
            PickerKind::PreferredVideoAudioCodec=>218.4,
            PickerKind::VideoResolution => match nj_platform::i18n::current().language() {
                nj_platform::i18n::Language::En => 368.5,
                nj_platform::i18n::Language::De => 389.5,
                _ => 420.0,
            },
            PickerKind::SegmentAction(_) => match nj_platform::i18n::current().language() {
                nj_platform::i18n::Language::En => 288.5,
                nj_platform::i18n::Language::De => 560.6,
                nj_platform::i18n::Language::Es => 360.0,
                nj_platform::i18n::Language::Be => 460.0,
                nj_platform::i18n::Language::Ru | nj_platform::i18n::Language::Pseudo => 610.0,
            },
            PickerKind::AudioLanguage|PickerKind::SubtitleLanguage=>550.0,
            _=>480.0,
        };
        RouteLayout {narrative:Rect::new(63.0,y-105.0,1794.0,66.0),
            content:Rect::new((1920.0-width)/2.0-SIDE,y+FIRST_HEADER_CAP_OFFSET-TOP_PAD,
                width+SIDE*2.0,count*TV_ROW_HEIGHT+PAD_V-FIRST_HEADER_CAP_OFFSET),
            action:Rect::new(0.0,0.0,0.0,0.0)}
    }

    fn native_title(&self)->&str {
        match self.state.field {
            PickerKind::AudioLanguage=>nj_platform::i18n::msg::jellyfin_settings_audio_language(),
            PickerKind::SubtitleLanguage=>nj_platform::i18n::msg::jellyfin_settings_subtitle_language(),
            PickerKind::SubtitleSize=>nj_platform::i18n::msg::jellyfin_user_subtitle_text_size(),
            PickerKind::SubtitleMode=>nj_platform::i18n::msg::jellyfin_settings_subtitle_mode(),
            PickerKind::Quality=>nj_platform::i18n::msg::jellyfin_settings_home_quality(),
            field=>field.title(),
        }
    }

    fn view(&self) -> TableScreen<'_> {
        TableScreen::new(Header::new(self.layout(), Some(self.state.field.kind().title()),
            self.state.field.title(), &self.copy), &self.form.table, GroupId(0), self.entry).keyed(&self.form)
    }
    fn focus(&self, fx: &mut Effects<'_, InnerHost>, group: GroupId) {
        fx.push(Fx::Deliver(MachineId::Instance(InstanceId(0)),
            Delivery::Screen(ScreenEvent::Enter(Enter::Fresh { focus: if group == GroupId(0) {
                FocusTarget::Elem(FocusKey { entry: self.entry, elem: self.state.selected })
            } else { FocusTarget::ContainerGroup(group) } }))));
    }
    fn account(&self) -> bool { self.state.field.kind() == Kind::AudioSubtitles }
    fn start_initial_load(&mut self, fx: &mut Effects<'_, InnerHost>) -> bool {
        if self.account() && self.txn.request.is_none() && self.txn.snapshot.is_none()
            && self.txn.pending.is_none() && self.state.io.status.is_empty() {
            self.txn.load(&mut self.state.io, fx);
            true
        } else { false }
    }
    /// Rebuild the list. `seat_current` opens it on the checked option (construction, a snapshot
    /// landing); otherwise the cursor stays on its row by identity.
    fn rebuild(&mut self, seat_current: bool) {
        self.state.quality = crate::route::quality();
        self.state.direct_play = crate::route::direct_play_mode();
        self.copy = copy_text(Subject::Picker(self.state.field), &self.state.io.status, self.state.direct_play).into_owned();
        self.state.confirming = self.alert.is_open(); self.state.affirmative = self.alert.choice();
        self.state.alert_scroll = self.alert.scroll_target_bits();
        let current = self.current();
        let options = self.options();
        self.state.checked = options.iter().position(|(_, v)| *v == current).map_or(u32::MAX, |i| i as u32);
        let keep = if seat_current { OptionId::Choice(current.clone()) } else {
            self.form.selected_id().cloned().unwrap_or_else(|| OptionId::Choice(current.clone())) };
        let show_retry = self.account() && !self.state.io.busy && !self.state.io.status.is_empty();
        self.form.table.compact = false; self.form.table.header_ink = theme::TEXT_READING; self.form.table.list_focused = true;
        self.form.set(option_form(options, &current, self.state.io.busy, show_retry), Some(&keep));
        self.state.selected = self.form.key_at(self.form.table.sel.max(0) as usize).map_or(0, |k| k.0);
    }
    fn pop(&self, fx: &mut Effects<'_, InnerHost>) {
        fx.push(Fx::Nav(nj_machine::machine::NavOp::Pop));
        fx.invalidate(nj_machine::present::Provenance::Input);
    }
    fn activate(&mut self, key: u32, fx: &mut Effects<'_, InnerHost>) {
        if self.state.io.busy { return; }
        match form_activate(&self.form, key, fx) {
            Some(PickAction::Pick(value)) => self.pick(value, fx),
            Some(PickAction::Retry) => {
                if let Some(update) = self.txn.retry.clone() { self.txn.start_account(&mut self.state.io, Some(update), fx); }
                else { self.txn.load(&mut self.state.io, fx); }
                self.rebuild(false);
                fx.invalidate(nj_machine::present::Provenance::Input);
            }
            None => {}
        }
    }
    fn stage_draft(&mut self, value: Value, fx: &mut Effects<'_, InnerHost>) -> bool {
        if let Some(target) = self.state.draft {
            if crate::jf::favorites::binding(target.sid) != Some(target.binding) { self.pop(fx); return true; }
            let choice = match (target.field, value) {
                (PickerKind::DisplayLanguage, Value::DisplayLanguage(value)) => PreferenceDraftChoice::DisplayLanguage(value),
                (PickerKind::Screensaver, Value::Screensaver(value)) => PreferenceDraftChoice::Screensaver(value),
                (PickerKind::DisplayTheme, Value::DisplayTheme(value)) => PreferenceDraftChoice::DisplayTheme(value),
                (PickerKind::AudioLanguage, Value::Language(value)) => PreferenceDraftChoice::Language(value),
                (PickerKind::VideoAudioChannels, Value::VideoAudioChannels(value)) => PreferenceDraftChoice::VideoAudioChannels(value),
                (PickerKind::NetworkBitrate(expected), Value::NetworkBitrate(actual, value)) if expected == actual => PreferenceDraftChoice::NetworkBitrate(value),
                (PickerKind::PlaybackSkip(expected), Value::PlaybackSkip(actual, value)) if expected == actual => PreferenceDraftChoice::PlaybackSkip(value),
                (PickerKind::SegmentAction(expected), Value::SegmentAction(actual, value)) if expected == actual => PreferenceDraftChoice::SegmentAction(value),
                (PickerKind::DirectPlay, Value::DirectPlay(value)) => PreferenceDraftChoice::DirectPlay(value),
                (PickerKind::VideoResolution, Value::VideoResolution(value)) => PreferenceDraftChoice::VideoResolution(value),
                (PickerKind::PreferredVideoCodec, Value::PreferredVideoCodec(value)) => PreferenceDraftChoice::PreferredVideoCodec(value),
                (PickerKind::PreferredVideoAudioCodec, Value::PreferredVideoAudioCodec(value)) => PreferenceDraftChoice::PreferredVideoAudioCodec(value),
                (PickerKind::HomeOrientation, Value::HomeOrientation(Some(value))) => PreferenceDraftChoice::HomeOrientation(value),
                (PickerKind::HomeSection(expected), Value::HomeSection(actual, value)) if expected == actual => PreferenceDraftChoice::HomeSection(value),
                (PickerKind::LibraryLanding(expected), Value::LibraryLanding(actual, value)) if expected == actual => PreferenceDraftChoice::LibraryLanding(value),
                (PickerKind::DateTimeLocale(expected), Value::DateTimeLocale(actual, value)) if expected == actual => PreferenceDraftChoice::DateLocale(value),
                (PickerKind::SubtitleLanguage, Value::Language(value)) => PreferenceDraftChoice::Language(value),
                (PickerKind::SubtitleMode, Value::Mode(value)) => PreferenceDraftChoice::Mode(value),
                (PickerKind::SubtitleWeight, Value::SubtitleWeight(value)) => PreferenceDraftChoice::Weight(value),
                (PickerKind::SubtitleColor, Value::SubtitleColor(value)) => PreferenceDraftChoice::Color(value),
                (PickerKind::SubtitleStyling, Value::SubtitleStyling(value)) => PreferenceDraftChoice::Styling(value),
                (PickerKind::SubtitleShadow, Value::SubtitleShadow(value)) => PreferenceDraftChoice::Shadow(value),
                (PickerKind::SubtitleFont, Value::SubtitleFont(value)) => PreferenceDraftChoice::Font(value),
                (PickerKind::SubtitleBurn, Value::SubtitleBurn(value)) => PreferenceDraftChoice::Burn(value),
                (PickerKind::SubtitleSize, Value::SubtitleSize(value)) => PreferenceDraftChoice::Size(value),
                (PickerKind::SubtitlePosition, Value::SubtitlePosition(value)) => PreferenceDraftChoice::Position(value),
                _ => return true,
            };
            fx.push(Fx::App(AppFx::PreferenceDraftPick { target, choice }));
            self.pop(fx);
            return true;
        }
        false
    }
    fn pick(&mut self, value: Value, fx: &mut Effects<'_, InnerHost>) {
        if value == Value::DirectPlay(DirectPlayMode::Forced) && self.current() != value {
            self.alert.open_affirming(nj_platform::i18n::msg::settings_playback_force_question_c(), nj_platform::i18n::msg::settings_playback_force_body(),
                nj_platform::i18n::msg::settings_playback_enable_force_c());
            self.awaiting = Some(value);
            self.state.confirming = true; self.state.affirmative = false;
            self.state.alert_scroll = self.alert.scroll_target_bits(); self.focus(fx, ALERT_GROUP);
            fx.invalidate(nj_machine::present::Provenance::Input);
            return;
        }
        if self.stage_draft(value.clone(), fx) { return; }
        // OK on the checked row is not a change, and writes nothing to the server.
        if self.current() == value && self.durable(&value) { self.pop(fx); return; }
        // Installing HBR downloads a kernel module and loads it as root: never without a yes.
        if value == Value::HbrSupport(true) {
            self.alert.open_affirming(nj_platform::i18n::msg::settings_playback_hbr_support_question_c(),
                nj_platform::i18n::msg::settings_playback_hbr_support_body(), nj_platform::i18n::msg::settings_playback_hbr_support_confirm_c());
            self.awaiting = Some(value);
            self.state.confirming = true; self.state.affirmative = false;
            self.state.alert_scroll = self.alert.scroll_target_bits(); self.focus(fx, ALERT_GROUP);
            fx.invalidate(nj_machine::present::Provenance::Input);
            return;
        }
        self.commit(value, fx);
        self.rebuild(false);
        fx.invalidate(nj_machine::present::Provenance::Input);
    }
    fn commit(&mut self, value: Value, fx: &mut Effects<'_, InnerHost>) {
        match value {
            Value::PreferredVideoCodec(_) | Value::PreferredVideoAudioCodec(_) | Value::VideoResolution(_) | Value::SegmentAction(_, _) | Value::NetworkBitrate(_, _) | Value::DateTimeLocale(_, _) | Value::DisplayLanguage(_) | Value::PlaybackSkip(_, _) | Value::VideoAudioChannels(_) | Value::LibraryLanding(_, _) | Value::HomeOrientation(_) | Value::HomeSection(_, _) | Value::Quality(_) | Value::DirectPlay(_) | Value::NextEpisode(_) | Value::SkipInterval(_) | Value::InstantDpadSeeking(_) | Value::EpisodeNavigation(_) | Value::DtsPassthrough(_) | Value::TruehdPassthrough(_) | Value::HbrSupport(_) | Value::SubtitleSize(_) | Value::SubtitlePosition(_) => self.txn.save_local(&mut self.state.io, value, fx),
            value => {
                let mut update = PreferenceUpdate::default();
                match (self.state.field, value) {
                    (PickerKind::AudioLanguage, Value::Language(v)) => update.audio_language = Some(v),
                    (PickerKind::SubtitleLanguage, Value::Language(v)) => update.subtitle_language = Some(v),
                    (_, Value::Mode(v)) => update.subtitle_mode = Some(v),
                    (_, Value::DefaultTrack(v)) => update.play_default_audio_track = Some(v),
                    _ => return,
                }
                self.txn.start_account(&mut self.state.io, Some(update), fx);
            }
        }
    }
    /// An account write, or an HBR install/removal, is in flight: leaving now would orphan its
    /// receipt (and, for HBR, the reason a failure gives).
    fn writing_account(&self) -> bool {
        self.txn.saving && matches!(self.txn.pending, Some(Pending::Account(_) | Pending::Hbr(_)))
    }
}

pub(in crate::screens) fn native_options(field: PickerKind, quality: Quality, direct_play: DirectPlayMode, prefs: Option<&AudioPreferences>) -> Vec<(String, Value)> {
    if field == PickerKind::SubtitleMode {
        return [SubtitleMode::Default, SubtitleMode::Smart, SubtitleMode::OnlyForced, SubtitleMode::Always, SubtitleMode::None]
            .into_iter().map(|mode| (tv_subtitle_mode_label(mode).into(), Value::Mode(mode))).collect();
    }
    let mut options = field_options(field, quality, direct_play, prefs);
    if matches!(field, PickerKind::AudioLanguage | PickerKind::SubtitleLanguage) {
        if let Some((label, _)) = options.first_mut() { *label = nj_platform::i18n::msg::jellyfin_settings_any_language().into(); }
    }
    options
}

fn tv_subtitle_mode_label(mode:SubtitleMode)->&'static str {
    use nj_platform::i18n::msg;
    match mode {
        SubtitleMode::Default=>msg::jellyfin_settings_mode_default(),
        SubtitleMode::Smart=>msg::jellyfin_settings_mode_smart(),
        SubtitleMode::OnlyForced=>msg::jellyfin_settings_mode_forced(),
        SubtitleMode::Always=>msg::jellyfin_settings_mode_always(),
        SubtitleMode::None=>msg::jellyfin_settings_mode_none(),
    }
}

impl PickerPage {
    fn draw_native(&self,f:&mut DrawFrame<'_,'_,InnerHost>) {
        use crate::ui::{Rect,icons::{self,Icon},label::{HAlign,Label},screen::{Activate,Hover,Stop}};
        let p=f.painter.alpha(f.page_alpha);
        let focus=f.focus.current.filter(|key|key.entry==self.entry).map(|key|key.elem);
        theme::draw_stock_page(p);
        icons::draw(p,Icon::BackArrow,NATIVE_BACK_FRAME.inset(18.5),if focus==Some(NATIVE_BACK){
            theme::stock_accent()}else{theme::stock_text()});
        let layout=self.layout();
        let title=f.measure.fit_line(self.native_title(),layout.narrative.w,theme::size::DISPLAY,false);
        Label::new(title.as_ptr(),theme::size::DISPLAY,theme::stock_text()).h(HAlign::Center).draw(p,layout.narrative);
        let frame=layout.sectioned_table();
        let mut stops=Vec::new();
        {
            let _clip=f.clip(p,frame);
            self.form.table.visible_row_frames(frame,|index,rect|{
                let Some(row)=self.form.table.sections.iter().flat_map(|section|&section.rows).nth(index) else{return};
                let Some(key)=self.form.key_at(index) else{return};
                let active=focus==Some(key.0);
                if active{p.rrect(rect,5.0,5.0,theme::stock_select_focus());}
                let ink=if active{theme::TINT_WHITE}else{theme::stock_text()};
                if row.checked{icons::draw(p,Icon::Check,Rect::new(rect.x+30.0,rect.cy()-16.0,32.0,32.0),ink);}
                let label_rect=Rect::new(rect.x+115.0,rect.y,rect.w-132.0,rect.h);
                let label=f.measure.fit_line(&row.label,label_rect.w,theme::size::LABEL,false);
                Label::new(label.as_ptr(),theme::size::LABEL,ink).draw(p,label_rect);
                stops.push((key.0,rect));
            });
        }
        if !self.state.io.status.is_empty(){
            let status=f.measure.fit_line(&self.state.io.status,1794.0,theme::size::CAPTION,false);
            Label::new(status.as_ptr(),theme::size::CAPTION,theme::stock_caption())
                .h(HAlign::Center).draw(p,Rect::new(63.0,layout.narrative.y-45.0,1794.0,38.0));
        }
        stops.push((NATIVE_BACK,NATIVE_BACK_FRAME));
        for (elem,rect) in stops{
            f.stop(p,Stop{key:FocusKey{entry:self.entry,elem},rect,rest_rect:rect,
                clip:if elem==NATIVE_BACK{Rect::FULL}else{frame},hover:Hover::Focus,activate:Activate::Direct});
        }
    }
}

impl Machine<InnerHost> for PickerPage {
    type Ev = ScreenEvent<InnerHost>;
    fn step(&mut self, ev: &Self::Ev, cx: &Cx<'_, InnerHost>, fx: &mut Effects<'_, InnerHost>) -> Handled {
        match self.alert.step(ev, cx) {
            PromptStep::Pass => (),
            PromptStep::Done(handled) => {
                self.state.affirmative = self.alert.choice();
                self.state.alert_scroll = self.alert.scroll_target_bits();
                return handled;
            }
            PromptStep::Answer(yes) => {
                self.state.confirming = false;
                let awaiting = self.awaiting.take();
                if let (true, Some(value)) = (yes, awaiting) {
                    if self.stage_draft(value.clone(), fx) { return Handled::Yes; }
                    self.txn.save_local(&mut self.state.io, value, fx);
                    self.rebuild(false);
                }
                self.focus(fx, GroupId(0));
                fx.invalidate(nj_machine::present::Provenance::Input); return Handled::Yes;
            }
        }
        match ev {
            ScreenEvent::Enter(_) => {
                if self.start_initial_load(fx) { self.rebuild(true); fx.invalidate(nj_machine::present::Provenance::Input); }
                Handled::No
            }
            ScreenEvent::Tick(t) => {
                self.alert.update(t.dt());
                let started = self.start_initial_load(fx);
                if self.txn.stale() {
                    // The profile changed under the list: nothing here can be saved any more. Leave;
                    // the field list beneath sees the same staleness and reloads.
                    self.txn.snapshot = None; self.txn.pending = None; self.state.io.busy = false;
                    self.pop(fx);
                    return Handled::Yes;
                }
                let had_rows = self.form.table.n_rows() > 0;
                let landed = self.txn.poll(&mut self.state.io, fx);
                match landed {
                    Landed::Saved => { self.pop(fx); }
                    Landed::Changed => {
                        let failed = !self.state.io.status.is_empty();
                        self.rebuild(self.txn.snapshot.is_some() && !failed);
                        // A failed account write offers Retry: put the cursor on it.
                        if failed && self.form.index_of_key(RowKey(RETRY_KEY)).is_some() {
                            self.form.table.sel = self.form.index_of_key(RowKey(RETRY_KEY)).unwrap_or(0) as i32;
                            self.state.selected = RETRY_KEY;
                            self.focus(fx, GroupId(0));
                        } else if (self.state.draft.is_some() && self.txn.snapshot.is_some())
                            || (!had_rows && cx.focus.current.is_none()) {
                            self.focus(fx, GroupId(0));
                        }
                        fx.invalidate(nj_machine::present::Provenance::Landing(MachineId::Session));
                    }
                    // an optimistic Size/Position pick published its value: move the checkmark now
                    Landed::Nothing if !started && self.checked_position() != self.state.checked => {
                        self.rebuild(false);
                        fx.invalidate(nj_machine::present::Provenance::Landing(MachineId::Session));
                    }
                    Landed::Nothing if started => { self.rebuild(true); fx.invalidate(nj_machine::present::Provenance::Landing(MachineId::Session)); }
                    Landed::Nothing => {}
                }
                let frame_height = self.layout().sectioned_table().h;
                self.form.table.update(t.dt(), frame_height);
                Handled::Yes
            }
            ScreenEvent::FocusMoved { to, .. } => {
                form_focus(&mut self.form, to.elem);
                self.state.selected = self.form.key_at(self.form.table.sel.max(0) as usize).map_or(0, |k| k.0);
                Handled::Yes
            }
            ScreenEvent::Activate(key) if self.state.native && *key==NATIVE_BACK => {
                if !self.writing_account(){self.pop(fx);} Handled::Yes
            }
            ScreenEvent::Activate(key) => { self.activate(*key, fx); Handled::Yes }
            ScreenEvent::Input(InputEvent { kind: InputKind::Key { key: Key::Back, edge: Edge::Down, .. }, .. }) if self.writing_account() => Handled::Yes,
            _ => Handled::No,
        }
    }
}

impl Focusable<InnerHost> for PickerPage {
    fn groups(&self, cx: &Cx<'_, InnerHost>, out: &mut Vec<GroupSpec>) {
        if !self.alert.groups(out, cx.measure) {
            Focusable::<InnerHost>::groups(&self.view(), cx, out);
            if self.state.native {
                use crate::ui::screen::{AxisMask,EdgeRule,ElemKind,GroupKind,Seat};
                out.push(GroupSpec{id:NATIVE_BACK_GROUP,kind:GroupKind::Free,extent:NATIVE_BACK_FRAME,len:1,
                    seat:Seat::First,reachable:AxisMask::BOTH,edge:[EdgeRule::Geometric;4],elem:ElemKind::Bare});
            }
        }
    }
    fn group_of(&self, key: &u32, cx: &Cx<'_, InnerHost>) -> Option<GroupId> {
        if self.state.native && *key==NATIVE_BACK{return Some(NATIVE_BACK_GROUP);}
        match self.alert.group_of(*key) {
            Some(answer) => answer,
            None => Focusable::<InnerHost>::group_of(&self.view(), key, cx),
        }
    }
    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, cx: &Cx<'_, InnerHost>) -> Step<u32> {
        match self.alert.neighbour(key, dir) {
            Some(step) => step,
            None => Focusable::<InnerHost>::neighbour(&self.view(), key, dir, cx),
        }
    }
    fn place(&self, key: &u32, cx: &Cx<'_, InnerHost>, at: At) -> Option<Placed> {
        if self.state.native && *key==NATIVE_BACK{return Some(Placed{rect:NATIVE_BACK_FRAME,rest_rect:NATIVE_BACK_FRAME,
            clip:crate::ui::Rect::FULL,index:None});}
        match self.alert.place(*key, cx.measure) {
            Some(placed) => placed,
            None => Focusable::<InnerHost>::place(&self.view(), key, cx, at),
        }
    }
    fn reconcile(&self, want: FocusKey<u32>, cx: &Cx<'_, InnerHost>) -> FocusKey<u32> {
        if let Some(key) = self.alert.reconcile(want) {
            return key;
        }
        if self.state.native && want.elem==NATIVE_BACK{return want;}
        if self.alert.owns(want.elem) {
            return FocusKey { entry: self.entry, elem: self.state.selected };
        }
        Focusable::<InnerHost>::reconcile(&self.view(), want, cx)
    }
    fn seat(&self, g: GroupId, from: Placed, cx: &Cx<'_, InnerHost>) -> FocusKey<u32> {
        if self.state.native && g==NATIVE_BACK_GROUP{return FocusKey{entry:self.entry,elem:NATIVE_BACK};}
        match self.alert.seat(g, self.entry) {
            Some(key) => key,
            // A list is entered on its CHECKED option (the cursor the page opened on), wherever the
            // entry comes from — the push's `FirstInGroup` included, which a page-emitted Enter
            // cannot outrun (the surface queues its own after the page's mount effects).
            None if g == GroupId(0) && self.form.table.n_rows() > 0 =>
                FocusKey { entry: self.entry, elem: self.state.selected },
            None => Focusable::<InnerHost>::seat(&self.view(), g, from, cx),
        }
    }
}

impl Screen<InnerHost> for PickerPage {
    fn name(&self) -> &'static str { word::PICKER }
    fn state(&self) -> &dyn LogicalState { &self.state }
    fn crumb(&self, _cx: &Cx<'_, InnerHost>) -> Option<Cow<'_, str>> {
        Some(Cow::Borrowed(nj_platform::i18n::msg::settings_title()))
    }
    fn prepare(&mut self, _b: &mut Budget, _cx: &Cx<'_, InnerHost>) {}
    fn draw(&mut self, f: &mut DrawFrame<'_, '_, InnerHost>) {
        if self.state.native { self.draw_native(f); }
        else { crate::ui::screen::Part::<InnerHost>::draw(&mut self.view(), f, Rect::FULL); }
        self.alert.draw(f, self.entry);
    }
    fn render(&self) -> RenderStrategy { RenderStrategy::Page }
    fn focus_source(&self) -> FocusSource { FocusSource::Engine }
    fn hit_source(&self) -> HitSource { HitSource::Engine }
}

#[cfg(test)]
#[path = "picker_tests.rs"]
mod tests;
