//! The native television's full-screen group picker and member actions.
use crate::jf::syncplay::{Access, Status};
use crate::screens::registry::{AppFx, AppLike, ContentReq, SyncPlayLike};
use crate::ui::{icons::{self, Icon}, label::HAlign, theme, Rect};
use crate::ui::text_view::TextView;
use crate::ui::frame::Budget;
use crate::ui::screen::{Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable,
    GroupKind, GroupSpec, Hover, Placed, RenderStrategy, Screen, ScreenEvent, Seat, Step, Stop};
use nj_machine::machine::{Canon, Cx, Delivery, Edge, Effects, EntryId, FocusKey, Fx, GroupId,
    Handled, InputKind, InstanceId, Key, LogicalState, Machine, MachineId, Measure};
use crate::ui::screen::{Enter, FocusTarget};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;

pub(crate) const SHAPE: &str = "SyncPlayMenu{selected:u32,settings:bool,initialized:bool,next:u32,keys:[(str,u32)],rows:[u32]}";
const BACK: u32 = 1;
const CREATE: u32 = 2;
const LEAVE: u32 = 3;
const REFRESH: u32 = 4;
const HALT: u32 = 5;
const RESUME: u32 = 6;
const SETTINGS: u32 = 7;
const THRESHOLD: u32 = 10;
const BACK_GROUP: GroupId = GroupId(0);
const MENU_GROUP: GroupId = GroupId(1);
const BACK_FRAME: Rect = Rect::new(22.0, 20.0, 75.0, 75.0);
const ROW_H: f32 = 120.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action { Create, Join(String), Leave, Refresh, Halt, Resume, Correction(u32) }

#[derive(Clone, PartialEq, Eq)]
struct Row { key: u32, title: String, subtitle: String, icon: Icon, action: Option<Action> }

impl Row {
    fn new(key: u32, title: &str, subtitle: &str, icon: Icon, action: Action) -> Self {
        Self { key, title: title.into(), subtitle: subtitle.into(), icon, action: Some(action) }
    }
}

pub(crate) struct SyncPlayMenu {
    entry: EntryId,
    instance: InstanceId,
    selected: u32,
    initialized: bool,
    settings: bool,
    next: u32,
    keys: Vec<(String, u32)>,
    rows: Vec<Row>,
    title: String,
    subtitle: String,
}

impl SyncPlayMenu {
    pub(crate) fn new(entry: EntryId, instance: InstanceId) -> Self {
        Self { entry, instance, selected: BACK, initialized: false, settings: false,
            next: 100, keys: Vec::new(), rows: Vec::new(), title: String::new(), subtitle: String::new() }
    }
    fn key(&self, elem: u32) -> FocusKey<u32> { FocusKey { entry: self.entry, elem } }
    fn focus<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        self.selected = elem;
        fx.push(Fx::Deliver(MachineId::Instance(self.instance), Delivery::Screen(
            ScreenEvent::Enter(Enter::Fresh { focus: FocusTarget::Elem(self.key(elem)) }))));
        fx.invalidate(Provenance::Input);
    }
    fn sync<H: SyncPlayLike>(&mut self, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) {
        let view = H::syncplay(cx);
        let mut rows = Vec::new();
        let (title, subtitle, preferred) = if self.settings {
            for (index, millis) in [150, 250, 500, 1000].into_iter().enumerate() {
                let selected = millis == view.correction_ms;
                rows.push(Row::new(THRESHOLD + index as u32, &msg::jellyfin_syncplay_correction(i64::from(millis)),
                    if selected { msg::jellyfin_syncplay_selected() } else { "" }, if selected { Icon::Check } else { Icon::SettingsGear }, Action::Correction(millis)));
            }
            (msg::jellyfin_syncplay_settings().to_owned(), view.round_trip_ms.map_or_else(String::new, msg::jellyfin_syncplay_latency),
                THRESHOLD + [150, 250, 500, 1000].iter().position(|&n| n == view.correction_ms).unwrap_or(1) as u32)
        } else if let Some(group) = view.member {
            if view.active { rows.push(Row::new(HALT, msg::jellyfin_syncplay_halt(), msg::jellyfin_syncplay_halt_desc(), Icon::Pause, Action::Halt)); }
            else if view.has_queue { rows.push(Row::new(RESUME, msg::jellyfin_syncplay_resume(), msg::jellyfin_syncplay_resume_desc(), Icon::Play, Action::Resume)); }
            rows.push(Row { key: SETTINGS, title: msg::jellyfin_syncplay_settings().into(), subtitle: msg::jellyfin_syncplay_settings_desc().into(), icon: Icon::SettingsGear, action: None });
            rows.push(Row::new(LEAVE, msg::jellyfin_syncplay_leave(), msg::jellyfin_syncplay_leave_desc(), Icon::BackArrow, Action::Leave));
            (group.group_name.clone(), group.participants.join(", "), LEAVE)
        } else {
            for group in view.groups {
                let key = if let Some((_, key)) = self.keys.iter().find(|(id, _)| id == &group.group_id) { *key } else {
                    let key = self.next; self.next = self.next.saturating_add(1); self.keys.push((group.group_id.clone(), key)); key
                };
                rows.push(Row::new(key, &group.group_name, &group.participants.join(", "), Icon::User, Action::Join(group.group_id.clone())));
            }
            if view.access == Access::Create { rows.push(Row::new(CREATE, msg::jellyfin_syncplay_new(), msg::jellyfin_syncplay_new_desc(), Icon::Plus, Action::Create)); }
            if view.status == Status::Failed {
                rows.push(Row::new(REFRESH, msg::jellyfin_syncplay_retry(), "", Icon::Restart, Action::Refresh));
            }
            let note = match (view.status, view.access, rows.is_empty()) {
                (Status::Loading, _, _) => msg::jellyfin_syncplay_loading(),
                (Status::Failed, Access::Denied, _) => msg::jellyfin_syncplay_unavailable(),
                (Status::Failed, _, _) => msg::jellyfin_syncplay_failed(),
                (_, _, true) => msg::jellyfin_syncplay_no_groups(),
                _ => "",
            };
            (msg::jellyfin_syncplay_join().to_owned(), note.to_owned(), if view.access == Access::Create { CREATE } else { rows.first().map_or(BACK, |row| row.key) })
        };
        if self.rows != rows || self.title != title || self.subtitle != subtitle {
            self.rows = rows; self.title = title; self.subtitle = subtitle;
            if !self.initialized && !self.rows.is_empty() {
                self.initialized = true; self.focus(preferred, fx);
            } else if self.selected != BACK && !self.rows.iter().any(|row| row.key == self.selected) { self.focus(preferred, fx); }
            fx.invalidate(Provenance::Input);
        }
    }
    fn back<H: SyncPlayLike>(&mut self, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) {
        if self.settings { self.settings = false; self.initialized = false; self.sync(cx, fx); }
        else { fx.push(Fx::App(AppFx::Content(ContentReq::Back))); }
    }
    fn activate<H: SyncPlayLike>(&mut self, elem: u32, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) {
        if elem == BACK { self.back(cx, fx); return; }
        if elem == SETTINGS && self.rows.iter().any(|row| row.key == SETTINGS) {
            self.settings = true; self.initialized = false; self.sync(cx, fx); return;
        }
        if let Some(action) = self.rows.iter().find(|row| row.key == elem).and_then(|row| row.action.clone()) {
            fx.push(Fx::App(AppFx::Content(ContentReq::SyncPlayAction(action))));
        }
    }
    fn frame(&self, measure: &dyn Measure) -> Rect {
        let count = self.rows.len().min(7).max(1);
        let width = self.rows.iter().map(|row| measure.width_str(&row.title, 27, false).max(measure.width_str(&row.subtitle, 27, false)) + 148.0)
            .fold(385.0f32, f32::max).min(1050.0);
        let top = 544.0 - (count as f32 - 1.0) * ROW_H / 2.0;
        Rect::new((1920.0 - width) / 2.0, top, width, count as f32 * ROW_H)
    }
    fn first_index(&self) -> usize {
        let index = self.rows.iter().position(|row| row.key == self.selected).unwrap_or(0);
        index.saturating_sub(6)
    }
    fn row_rect(&self, index: usize, measure: &dyn Measure) -> Option<Rect> {
        let shown = index.checked_sub(self.first_index())?;
        if shown >= 7 { return None; }
        let frame = self.frame(measure);
        Some(Rect::new(frame.x, frame.y + shown as f32 * ROW_H, frame.w, ROW_H))
    }
}

impl<H: SyncPlayLike> Machine<H> for SyncPlayMenu {
    type Ev = ScreenEvent<H>;
    fn step(&mut self, event: &Self::Ev, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) -> Handled {
        match event {
            ScreenEvent::Mount | ScreenEvent::Tick(_) => self.sync(cx, fx),
            ScreenEvent::FocusMoved { to, .. } => { self.selected = to.elem; fx.invalidate(Provenance::Input); }
            ScreenEvent::Activate(elem) => self.activate(*elem, cx, fx),
            ScreenEvent::Input(input) if matches!(input.kind, InputKind::Key { key: Key::Back, edge: Edge::Down, .. }) => self.back(cx, fx),
            _ => return Handled::No,
        }
        Handled::Yes
    }
}

impl<H: AppLike> Focusable<H> for SyncPlayMenu {
    fn groups(&self, cx: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        let group = |id, kind, len, extent| GroupSpec { id, kind, len, extent, seat: Seat::Remembered, reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4], elem: ElemKind::Bare };
        out.push(group(BACK_GROUP, GroupKind::Free, 1, BACK_FRAME));
        if !self.rows.is_empty() { out.push(group(MENU_GROUP, GroupKind::Column, self.rows.len(), self.frame(cx.measure))); }
    }
    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        if *elem == BACK { Some(BACK_GROUP) } else { self.rows.iter().any(|row| row.key == *elem).then_some(MENU_GROUP) }
    }
    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        let elem = if key.elem == BACK && dir == Dir::Down { self.rows.first().map(|row| row.key) }
        else { self.rows.iter().position(|row| row.key == key.elem).and_then(|index| match dir {
            Dir::Up if index == 0 => Some(BACK), Dir::Up => Some(self.rows[index - 1].key), Dir::Down => self.rows.get(index+1).map(|row| row.key), _ => None,
        }) };
        elem.map_or(Step::Edge, |elem| Step::Move(self.key(elem)))
    }
    fn place(&self, elem: &u32, cx: &Cx<'_, H>, _: At) -> Option<Placed> {
        if *elem == BACK { return Some(Placed { rect: BACK_FRAME, rest_rect: BACK_FRAME, clip: Rect::FULL, index: Some(0) }); }
        let index = self.rows.iter().position(|row| row.key == *elem)?;
        let rect = self.row_rect(index, cx.measure).unwrap_or_else(|| {
            let frame = self.frame(cx.measure);
            let shown = if index < self.first_index() { 0.0 } else { 6.0 };
            Rect::new(frame.x, frame.y + shown * ROW_H, frame.w, ROW_H)
        });
        Some(Placed { rect, rest_rect: rect, clip: Rect::FULL, index: Some(index as u32) })
    }
    fn reconcile(&self, want: FocusKey<u32>, _: &Cx<'_, H>) -> FocusKey<u32> {
        if want.elem == BACK || self.rows.iter().any(|row| row.key == want.elem) { want }
        else { self.key(self.rows.last().map_or(BACK, |row| row.key)) }
    }
    fn seat(&self, group: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(if group == BACK_GROUP { BACK } else if self.rows.iter().any(|row| row.key == self.selected) { self.selected } else { self.rows.last().map_or(BACK, |row| row.key) })
    }
}

impl<H: SyncPlayLike> Screen<H> for SyncPlayMenu {
    fn name(&self) -> &'static str { "syncplay" }
    fn state(&self) -> &dyn LogicalState { self }
    fn crumb(&self, _: &Cx<'_, H>) -> Option<std::borrow::Cow<'_, str>> { None }
    fn prepare(&mut self, _: &mut Budget, _: &Cx<'_, H>) {}
    fn render(&self) -> RenderStrategy { RenderStrategy::Page }
    fn strip_reachable(&self) -> bool { false }
    fn draw(&mut self, f: &mut DrawFrame<'_, '_, H>) {
        let p = f.painter.alpha(f.page_alpha);
        let focus = f.focus.current.filter(|focus| focus.entry == self.entry).map(|key| key.elem);
        p.rrect(Rect::FULL, 0.0, 0.0, theme::JELLYFIN_MOVIE_BACKGROUND);
        icons::draw(p, Icon::BackArrow, BACK_FRAME.inset(18.0), if focus == Some(BACK) { theme::JELLYFIN_HEADER_ACTIVE } else { theme::JELLYFIN_CARD_TITLE });
        f.stop(p, Stop { key: self.key(BACK), rect: BACK_FRAME, rest_rect: BACK_FRAME, clip: Rect::FULL, hover: Hover::Focus, activate: Activate::Direct });
        let frame = self.frame(f.measure);
        let title_y = frame.y - if self.subtitle.is_empty() { 85.0 } else { 124.0 };
        TextView::new(&self.title, 46, theme::JELLYFIN_CARD_TITLE).with_measure(f.measure).h(HAlign::Center).max_lines(1)
            .draw(p, Rect::new(360.0, title_y, 1200.0, 65.0));
        if !self.subtitle.is_empty() { TextView::new(&self.subtitle, 27, theme::JELLYFIN_CARD_CAPTION).with_measure(f.measure).h(HAlign::Center).max_lines(1)
            .draw(p, Rect::new(360.0, title_y + 62.0, 1200.0, 44.0)); }
        for (index, row) in self.rows.iter().enumerate() {
            let Some(rect) = self.row_rect(index, f.measure) else { continue };
            let selected = focus == Some(row.key);
            let ink = if selected { theme::TINT_WHITE } else { theme::JELLYFIN_CARD_TITLE };
            if selected { p.rrect(rect, 5.0, 5.0, theme::JELLYFIN_HEADER_ACTIVE); }
            icons::draw(p, row.icon, Rect::new(rect.x + 30.0, rect.cy() - 20.0, 40.0, 40.0), ink);
            TextView::new(&row.title, 27, ink).with_measure(f.measure).max_lines(1)
                .draw(p, Rect::new(rect.x + 114.0, rect.y + if row.subtitle.is_empty() { 42.0 } else { 24.0 }, rect.w - 118.0, 42.0));
            if !row.subtitle.is_empty() { TextView::new(&row.subtitle, 27, if selected { ink } else { theme::JELLYFIN_CARD_CAPTION })
                .with_measure(f.measure).max_lines(1).draw(p, Rect::new(rect.x + 114.0, rect.y + 66.0, rect.w - 118.0, 42.0)); }
            f.stop(p, Stop { key: self.key(row.key), rect, rest_rect: rect, clip: Rect::FULL, hover: Hover::Focus, activate: Activate::Direct });
        }
    }
}

impl LogicalState for SyncPlayMenu {
    fn write(&self, c: &mut Canon) {
        c.u32(self.selected).bool(self.settings).bool(self.initialized).u32(self.next).seq(self.keys.len());
        for (id, key) in &self.keys { c.str(id).u32(*key); }
        c.seq(self.rows.len()); for row in &self.rows { c.u32(row.key); }
    }
    fn probe(&self, out: &mut String) { out.push_str("syncplay_menu"); }
}
