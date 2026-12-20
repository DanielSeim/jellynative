//! The account page follows the stock LG NativeShell's settings navigation. Account mutations
//! use captured identity work requests; neither a password nor a Quick Connect code is recorded.
use crate::jf::user_preferences::{Page, Preferences, Request};
use crate::screens::{
    family::SettingsPage,
    registry::{AppFx, ContentArg, ContentReq, HomeTab, LoopReq, MetadataLike, SyncPlayLike},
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

pub(crate) const SHAPE: &str = "NativePreferences{entry:u32,instance:u32,preferences:Preferences,scroll:u32,editing:opt<u32>,field_lengths:[u64;3],pending:bool,result:opt<bool>}";
const HEADER: GroupId = GroupId(1);
const BODY: GroupId = GroupId(2);
const BACK: u32 = 1;
const HOME: u32 = 2;
const GROUP: u32 = 3;
const SEARCH: u32 = 4;
const ACCOUNT: u32 = 5;
const ROW: u32 = 16;
const FIELD: u32 = 64;
const SUBMIT: u32 = 68;
const HEADER_FRAME: Rect = Rect::new(0.0, 0.0, 1920.0, 117.0);
const BODY_CLIP: Rect = Rect::new(0.0, 117.0, 1920.0, 963.0);

#[derive(Clone, Copy)]
enum Action {
    Page(Page),
    Settings(SettingsPage),
    SignOut,
    SwitchUser,
    AddUser,
}

struct MenuRow {
    name: &'static str,
    icon: Icon,
    action: Action,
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
}

impl PreferencesScreen {
    pub(crate) fn new(entry: EntryId, instance: InstanceId, preferences: Preferences) -> Self {
        Self {
            entry,
            instance,
            preferences,
            scroll: 0,
            editing: None,
            fields: std::array::from_fn(|_| TextBuffer::new(String::new(), 0)),
            receipt: None,
            result: None,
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
                    Action::Settings(SettingsPage::Favourites),
                ),
                row(
                    msg::jellyfin_user_playback(),
                    Icon::Play,
                    Action::Settings(SettingsPage::Playback),
                ),
                row(
                    msg::jellyfin_user_subtitles(),
                    Icon::Cc,
                    Action::Settings(SettingsPage::AudioSubtitles),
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
            Page::Display => vec![row(
                msg::jellyfin_user_display_language(),
                Icon::SettingsGear,
                Action::Settings(SettingsPage::Language),
            )],
            Page::Controls => vec![row(
                msg::jellyfin_user_root_back(),
                Icon::BackArrow,
                Action::Settings(SettingsPage::RootBack),
            )],
            _ => Vec::new(),
        }
    }
    fn header_keys<H: SyncPlayLike>(&self, cx: &Cx<'_, H>) -> Vec<u32> {
        if H::syncplay(cx).access != crate::jf::syncplay::Access::Denied {
            vec![BACK, HOME, GROUP, SEARCH, ACCOUNT]
        } else {
            vec![BACK, HOME, SEARCH, ACCOUNT]
        }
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
            let root = self.preferences.page == Page::Root;
            if root && elem == ACCOUNT {
                return Some(Rect::new(1670.0, 11.0, 98.0, 98.0));
            }
            let x = match elem {
                BACK => 30.0,
                HOME => 120.0,
                GROUP => {
                    if root {
                        1499.0
                    } else {
                        1477.0
                    }
                }
                SEARCH => {
                    if root {
                        1590.0
                    } else {
                        1568.0
                    }
                }
                _ => 1658.0,
            };
            return Some(Rect::new(x, 22.0, 75.0, 75.0));
        }
        if !self.keys().contains(&elem) {
            return None;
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
                377.0 + (elem - ROW) as f32 * 158.0,
                1458.0,
                68.0,
            )),
        }
    }
    fn request<H: SyncPlayLike>(&self, fx: &mut Effects<'_, H>, req: ContentReq) {
        fx.push(Fx::App(AppFx::Content(req)));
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
    fn activate<H: SyncPlayLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if self.editing.is_some() && self.editing != Some(elem) {
            self.close_keyboard(fx);
        }
        match elem {
            BACK => self.request(fx, ContentReq::Back),
            HOME => self.request(fx, ContentReq::MainTab(HomeTab::Home)),
            GROUP => self.request(fx, ContentReq::SyncPlayOpen),
            SEARCH => self.request(fx, ContentReq::MainTab(HomeTab::Search)),
            ACCOUNT => self.request(fx, ContentReq::Account),
            SUBMIT => self.submit(fx),
            elem if (FIELD..FIELD + 3).contains(&elem) => self.open_keyboard(elem, fx),
            elem if elem >= ROW => {
                if let Some(row) = self.rows().get((elem - ROW) as usize) {
                    match row.action {
                        Action::Page(page) => {
                            let mut target = self.preferences.clone();
                            target.page = page;
                            self.request(fx, ContentReq::Push(ContentArg::UserPreferences(target)));
                        }
                        Action::Settings(page) => {
                            self.request(fx, ContentReq::NativeSettings(page))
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
        c.bool(self.receipt.is_some())
            .option(self.result, |c, result| {
                c.bool(result);
            });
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
                    Page::Display | Page::Controls => ROW,
                };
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
                    self.request(fx, ContentReq::Back);
                    return Handled::Yes;
                }
                if let Some(receipt) = &self.receipt {
                    let result = match receipt.try_recv() {
                        Ok(result) => result,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
                        Err(std::sync::mpsc::TryRecvError::Empty) => return Handled::Yes,
                    };
                    self.receipt = None;
                    self.result = Some(result);
                    fx.invalidate(Provenance::Input);
                }
            }
            ScreenEvent::WillLeave(_)
            | ScreenEvent::Unmount
            | ScreenEvent::Cover
            | ScreenEvent::Suspend => {
                self.close_keyboard(fx);
                self.clear_fields();
            }
            ScreenEvent::Activate(elem) => self.activate(*elem, fx),
            ScreenEvent::FocusMoved { to, .. } => {
                if self.editing.is_some_and(|elem| elem != to.elem) {
                    self.close_keyboard(fx);
                }
                if self.preferences.page == Page::Root && to.elem >= ROW {
                    if let Some(rect) = self.rect(to.elem, cx) {
                        if rect.y < 230.0 {
                            self.scroll = self.scroll.saturating_sub((230.0 - rect.y) as u32);
                        }
                        if rect.y + rect.h > 990.0 {
                            self.scroll =
                                self.scroll.saturating_add((rect.y + rect.h - 990.0) as u32);
                        }
                    }
                } else if self.header_keys(cx).contains(&to.elem) {
                    self.scroll = 0;
                }
                fx.invalidate(Provenance::Input);
            }
            ScreenEvent::Input(input) => match &input.kind {
                InputKind::SystemKeyboard(up) => {
                    if !*up {
                        self.editing = None;
                    }
                    fx.invalidate(Provenance::Input);
                }
                InputKind::Text(edit) if self.editing.is_some() => self.edit(edit, fx),
                InputKind::Key { key, edge, sym, .. } if *edge != Edge::Up => {
                    if let Some(elem) = self.editing {
                        if *sym == crate::ui::consts::SDLK_BACKSPACE {
                            self.edit(&TextEdit::Backspace, fx);
                        } else if *key == Key::Back {
                            self.close_keyboard(fx);
                        } else if *key == Key::Ok {
                            self.close_keyboard(fx);
                            if self.preferences.page == Page::QuickConnect {
                                self.submit(fx);
                            } else {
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
    fn prepare(&mut self, _: &mut crate::ui::frame::Budget, _: &Cx<'_, H>) {}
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
        p.rrect(Rect::FULL, 0.0, 0.0, theme::JELLYFIN_MOVIE_BACKGROUND);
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
                        theme::JELLYFIN_HEADER_ACTIVE
                    } else {
                        theme::JELLYFIN_CARD_TITLE
                    },
                );
            }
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
                        theme::JELLYFIN_CARD_TITLE,
                        false,
                    );
                    text(
                        p,
                        f.measure,
                        Rect::new(243.0, 968.0 - y, 1434.0, 66.0),
                        msg::jellyfin_user_heading(),
                        theme::size::DISPLAY,
                        theme::JELLYFIN_CARD_TITLE,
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
                            p.rrect(rect, 5.0, 5.0, theme::JELLYFIN_HEADER_ACTIVE);
                        }
                        let ink = if selected {
                            theme::TINT_WHITE
                        } else {
                            theme::JELLYFIN_CARD_TITLE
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
                            theme::JELLYFIN_HEADER,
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
                            theme::JELLYFIN_CARD_TITLE,
                            false,
                        );
                    } else {
                        text(
                            p,
                            f.measure,
                            Rect::new(63.0, 229.0, 1458.0, 66.0),
                            msg::jellyfin_user_quick_connect(),
                            theme::size::DISPLAY,
                            theme::JELLYFIN_CARD_TITLE,
                            false,
                        );
                        TextView::new(
                            msg::jellyfin_user_quick_instruction(),
                            theme::size::LABEL,
                            theme::JELLYFIN_CARD_TITLE,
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
                                theme::JELLYFIN_HEADER_ACTIVE
                            } else {
                                theme::JELLYFIN_CARD_TITLE
                            },
                            false,
                        );
                        p.rrect(rect, 5.0, 5.0, theme::JELLYFIN_SEARCH_FIELD);
                        if selected {
                            p.rring(rect, 5.0, 3.0, theme::JELLYFIN_HEADER_ACTIVE);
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
                            theme::JELLYFIN_CARD_TITLE,
                            false,
                        );
                    }
                    let submit = self.rect(SUBMIT, f.cx).unwrap();
                    p.rrect(submit, 5.0, 5.0, theme::JELLYFIN_HEADER_ACTIVE);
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
                            theme::JELLYFIN_CARD_TITLE,
                            true,
                        );
                    }
                }
                Page::Display | Page::Controls => {
                    text(
                        p,
                        f.measure,
                        Rect::new(231.0, 229.0, 1458.0, 66.0),
                        if self.preferences.page == Page::Display {
                            msg::jellyfin_user_localization()
                        } else {
                            msg::jellyfin_user_controls()
                        },
                        theme::size::DISPLAY,
                        theme::JELLYFIN_CARD_TITLE,
                        false,
                    );
                    for (index, row) in self.rows().iter().enumerate() {
                        let elem = ROW + index as u32;
                        let rect = self.rect(elem, f.cx).unwrap();
                        text(
                            p,
                            f.measure,
                            Rect::new(rect.x, rect.y - 47.0, rect.w, 44.0),
                            row.name,
                            theme::size::LABEL,
                            theme::JELLYFIN_CARD_TITLE,
                            false,
                        );
                        p.rrect(rect, 5.0, 5.0, theme::JELLYFIN_SEARCH_FIELD);
                        if focus == Some(elem) {
                            p.rring(rect, 5.0, 2.0, theme::JELLYFIN_HEADER_ACTIVE);
                        }
                        icons::draw(
                            p,
                            Icon::ChevronDown,
                            Rect::new(rect.x + rect.w - 55.0, rect.cy() - 16.0, 32.0, 32.0),
                            theme::JELLYFIN_CARD_TITLE,
                        );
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
    }
}
