//! Native Jellyfin television search: one field, suggestions and horizontally browsable,
//! account-scoped result shelves. The shared native keyboard supplies committed text.
use crate::jf::global_search::{Hit, Kind, Results, Scope};
use crate::screens::registry::{AppFx, ContentReq, HomeTab, MetadataLike, SyncPlayLike};
use crate::ui::screen::{
    Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable, GroupKind, GroupSpec,
    Hover, Placed, RenderStrategy, Screen, ScreenEvent, Seat, Step, Stop,
};
use crate::ui::{
    Painter, Rect, card_row,
    icons::{self, Icon},
    label::{HAlign, Label},
    text_buffer::TextBuffer,
    theme, widgets,
};
use nj_machine::machine::{
    Canon, Cx, Delivery, Edge, Effects, EntryId, FocusKey, Fx, GroupId, Handled, InputKind,
    InstanceId, Key, LogicalState, Machine, MachineId, TextEdit,
};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;
use std::sync::mpsc::{Receiver, TryRecvError};

pub(crate) const SHAPE: &str = "NativeGlobalSearch{entry:u32,instance:u32,scope:Scope,term:str,editing:bool,scroll:u32,left:[u64],results:[Hit],suggestions:[Hit],pending:bool,failed:bool}";
const HEADER: GroupId = GroupId(1);
const INPUT: GroupId = GroupId(2);
const SUGGESTIONS: GroupId = GroupId(3);
const FIRST_SHELF: u32 = 4;
const BACK: u32 = 1;
const HOME: u32 = 2;
const GROUP: u32 = 3;
const SEARCH: u32 = 4;
const ACCOUNT: u32 = 5;
const PLAYER: u32 = 7;
const FIELD: u32 = 6;
const SUGGESTION: u32 = 16;
const RESULT: u32 = 1024;
const SHELF_KEYS: u32 = 1024;
const HEADER_RECT: Rect = Rect::new(0.0, 0.0, 1920.0, 117.0);
const BODY: Rect = Rect::new(0.0, 117.0, 1920.0, 963.0);
const FIELD_RECT: Rect = Rect::new(218.0, 225.0, 1552.0, 66.0);

pub(crate) struct SearchScreen {
    entry: EntryId,
    instance: InstanceId,
    scope: Scope,
    term: TextBuffer,
    editing: bool,
    scroll: u32,
    left: Vec<usize>,
    results: Option<Results>,
    loaded: Option<String>,
    receipt: Option<(String, Receiver<Option<Results>>)>,
    debounce_ms: u32,
    failed: bool,
}

impl SearchScreen {
    pub(crate) fn new(entry: EntryId, instance: InstanceId, scope: Scope) -> Self {
        Self {
            entry,
            instance,
            scope,
            term: TextBuffer::new(String::new(), 0),
            editing: false,
            scroll: 0,
            left: Vec::new(),
            results: None,
            loaded: None,
            receipt: None,
            debounce_ms: 0,
            failed: false,
        }
    }

    fn key(&self, elem: u32) -> FocusKey<u32> {
        FocusKey {
            entry: self.entry,
            elem,
        }
    }

    fn header_keys<H: SyncPlayLike>(&self, cx: &Cx<'_, H>) -> Vec<u32> {
        let mut keys = vec![BACK, HOME];
        if H::syncplay(cx).access != crate::jf::syncplay::Access::Denied { keys.push(GROUP); }
        if H::music_player_available(cx) { keys.push(PLAYER); }
        keys.extend([SEARCH, ACCOUNT]);
        keys
    }

    fn suggestions(&self) -> &[Hit] {
        self.results
            .as_ref()
            .map_or(&[], |results| &results.suggestions)
    }

    fn shelves(&self) -> &[(Kind, Vec<Hit>)] {
        self.results
            .as_ref()
            .map_or(&[], |results| &results.shelves)
    }

    fn result_key(row: usize, col: usize) -> u32 {
        RESULT + row as u32 * SHELF_KEYS + col as u32
    }

    fn result_position(&self, elem: u32) -> Option<(usize, usize)> {
        let index = elem.checked_sub(RESULT)?;
        let row = (index / SHELF_KEYS) as usize;
        let col = (index % SHELF_KEYS) as usize;
        (col < self.shelves().get(row)?.1.len()).then_some((row, col))
    }

    fn dimensions(kind: Kind) -> (f32, f32, f32, usize) {
        if kind.landscape() {
            (398.0, 224.0, 451.0, 4)
        } else if kind.square() {
            (241.0, 241.0, 300.0, 6)
        } else {
            (241.0, 362.0, 300.0, 6)
        }
    }

    fn shelf_y(&self, row: usize) -> f32 {
        350.0
            + self
                .shelves()
                .iter()
                .take(row)
                .map(|(kind, _)| Self::dimensions(*kind).1 + 255.0)
                .sum::<f32>()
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
                _ => account,
            });
        }
        let scroll = self.scroll as f32;
        if elem == FIELD {
            return Some(Rect::new(
                FIELD_RECT.x,
                FIELD_RECT.y - scroll,
                FIELD_RECT.w,
                FIELD_RECT.h,
            ));
        }
        if elem >= SUGGESTION && elem < SUGGESTION + self.suggestions().len() as u32 {
            return Some(Rect::new(
                660.0,
                437.0 + (elem - SUGGESTION) as f32 * 64.0 - scroll,
                600.0,
                64.0,
            ));
        }
        let (row, col) = self.result_position(elem)?;
        let (width, height, pitch, _) = Self::dimensions(self.shelves()[row].0);
        Some(Rect::new(
            76.0 + (col as f32 - self.left[row] as f32) * pitch,
            self.shelf_y(row) + 92.0 - scroll,
            width,
            height,
        ))
    }

    fn request<H: SyncPlayLike>(&self, fx: &mut Effects<'_, H>, request: ContentReq) {
        fx.push(Fx::App(AppFx::Content(request)));
    }

    fn open_keyboard<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>, up: bool) {
        if self.editing == up {
            return;
        }
        self.editing = up;
        fx.push(Fx::Deliver(
            MachineId::Instance(self.instance),
            Delivery::Keyboard { up },
        ));
        fx.invalidate(Provenance::Input);
    }

    fn edit<H: SyncPlayLike>(&mut self, edit: &TextEdit, fx: &mut Effects<'_, H>) {
        if let TextEdit::Commit(value) = edit {
            if self.term.text().chars().count() + value.chars().count() > 40 {
                return;
            }
        }
        let old = self.term.text().to_owned();
        self.term.edit(edit);
        if self.term.text() != old {
            self.results = None;
            self.loaded = None;
            self.left.clear();
            self.scroll = 0;
            self.failed = false;
            self.debounce_ms = 250;
        }
        fx.invalidate(Provenance::Input);
    }

    fn activate<H: SyncPlayLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if elem == FIELD {
            if self.failed {
                self.loaded = None;
                self.failed = false;
            }
            self.open_keyboard(fx, true);
            return;
        }
        self.open_keyboard(fx, false);
        match elem {
            BACK => self.request(fx, ContentReq::Back),
            HOME => self.request(fx, ContentReq::MainTab(HomeTab::Home)),
            GROUP => self.request(fx, ContentReq::SyncPlayOpen),
            PLAYER => self.request(fx, ContentReq::MusicShow),
            SEARCH => fx.push(Fx::Deliver(
                MachineId::Instance(self.instance),
                Delivery::Screen(ScreenEvent::Enter(crate::ui::screen::Enter::Fresh {
                    focus: crate::ui::screen::FocusTarget::Elem(self.key(FIELD)),
                })),
            )),
            ACCOUNT => self.request(fx, ContentReq::Account),
            elem => {
                let hit = if let Some((r, c)) = self.result_position(elem) {
                    self.shelves()[r].1.get(c)
                } else {
                    elem.checked_sub(SUGGESTION)
                        .and_then(|i| self.suggestions().get(i as usize))
                };
                if let Some(hit) = hit {
                    self.request(
                        fx,
                        ContentReq::GlobalSearchOpen {
                            scope: self.scope.clone(),
                            hit: Box::new(hit.clone()),
                        },
                    );
                }
            }
        }
    }

    fn load<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>, dt: u32) {
        self.debounce_ms = self.debounce_ms.saturating_sub(dt);
        if let Some((query, receiver)) = &self.receipt {
            let result = match receiver.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Disconnected) => None,
                Err(TryRecvError::Empty) => return,
            };
            if query == self.term.text() {
                self.loaded = Some(query.clone());
                self.failed = result.is_none();
                self.left = vec![0; result.as_ref().map_or(0, |r| r.shelves.len())];
                self.results = result;
                fx.invalidate(Provenance::Input);
            }
            self.receipt = None;
        }
        if self.debounce_ms == 0 && self.loaded.as_deref() != Some(self.term.text()) {
            let query = self.term.text().to_owned();
            let (send, recv) = std::sync::mpsc::channel();
            self.receipt = Some((query.clone(), recv));
            fx.push(Fx::App(AppFx::GlobalSearch {
                scope: self.scope.clone(),
                query,
                reply: send,
            }));
            fx.invalidate(Provenance::Input);
        }
    }
}

impl LogicalState for SearchScreen {
    fn write(&self, c: &mut Canon) {
        c.u32(self.entry.0).u32(self.instance.0);
        self.scope.write(c);
        c.str(self.term.text())
            .bool(self.editing)
            .u32(self.scroll)
            .bool(self.failed)
            .bool(self.receipt.is_some());
        c.u64(self.left.len() as u64);
        for left in &self.left {
            c.u64(*left as u64);
        }
        c.u64(self.shelves().len() as u64);
        for (kind, rows) in self.shelves() {
            c.u32(*kind as u32).u64(rows.len() as u64);
            for hit in rows {
                c.str(&hit.key).str(&hit.title).str(&hit.image);
            }
        }
        c.u64(self.suggestions().len() as u64);
        for hit in self.suggestions() {
            c.str(&hit.key).str(&hit.title);
        }
    }
    fn probe(&self, out: &mut String) {
        use std::fmt::Write;
        let _ = write!(
            out,
            "editing={} busy={} suggestions={} shelves={} rows={}",
            self.editing,
            self.receipt.is_some(),
            self.suggestions().len(),
            self.shelves().len(),
            self.shelves()
                .iter()
                .map(|(_, rows)| rows.len())
                .sum::<usize>()
        );
    }
}

impl<H: SyncPlayLike> Machine<H> for SearchScreen {
    type Ev = ScreenEvent<H>;
    fn step(&mut self, event: &Self::Ev, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) -> Handled {
        match event {
            ScreenEvent::Mount => fx.push(Fx::Deliver(
                MachineId::Instance(self.instance),
                Delivery::Screen(ScreenEvent::Enter(crate::ui::screen::Enter::Fresh {
                    focus: crate::ui::screen::FocusTarget::Elem(self.key(FIELD)),
                })),
            )),
            ScreenEvent::App(crate::screens::registry::AppMsg::MediaDeleted { sid, binding, .. }) if *sid == self.scope.sid && *binding == self.scope.binding => {
                self.loaded=None; self.receipt=None; self.results=None; self.debounce_ms=0;
                self.load(fx,0);
            }
            ScreenEvent::Tick(tick) => {
                if crate::jf::favorites::binding(self.scope.sid) != Some(self.scope.binding) {
                    self.open_keyboard(fx, false);
                    self.request(fx, ContentReq::Back);
                } else {
                    self.load(fx, tick.dt_us / 1000);
                }
            }
            ScreenEvent::WillLeave(_)
            | ScreenEvent::Unmount
            | ScreenEvent::Cover
            | ScreenEvent::Suspend => self.open_keyboard(fx, false),
            ScreenEvent::Activate(elem) => self.activate(*elem, fx),
            ScreenEvent::FocusMoved { to, .. } => {
                if to.elem != FIELD {
                    self.open_keyboard(fx, false);
                }
                if let Some((row, col)) = self.result_position(to.elem) {
                    let visible = Self::dimensions(self.shelves()[row].0).3;
                    if col < self.left[row] {
                        self.left[row] = col;
                    } else if col >= self.left[row] + visible {
                        self.left[row] = col + 1 - visible;
                    }
                    if let Some(rect) = self.rect(to.elem, cx) {
                        if rect.y < BODY.y || rect.y + rect.h + 85.0 > BODY.y + BODY.h {
                            self.scroll = (self.shelf_y(row) - 145.0).max(0.0) as u32;
                        }
                    }
                } else if to.elem == FIELD || self.header_keys(cx).contains(&to.elem) {
                    self.scroll = 0;
                } else if let Some(rect) = self.rect(to.elem, cx) {
                    if rect.y < BODY.y {
                        self.scroll = self.scroll.saturating_sub((BODY.y - rect.y + 20.0) as u32);
                    }
                    if rect.y + rect.h > 1040.0 {
                        self.scroll = self
                            .scroll
                            .saturating_add((rect.y + rect.h - 1040.0) as u32);
                    }
                }
                fx.invalidate(Provenance::Input);
            }
            ScreenEvent::Input(input) => match &input.kind {
                InputKind::SystemKeyboard(up) => {
                    if !*up {
                        self.editing = false;
                    }
                    fx.invalidate(Provenance::Input);
                }
                InputKind::Text(edit) if self.editing => self.edit(edit, fx),
                InputKind::Key { key, edge, sym, .. } if *edge != Edge::Up => {
                    if self.editing {
                        if *sym == crate::ui::consts::SDLK_BACKSPACE {
                            self.edit(&TextEdit::Backspace, fx);
                        } else if matches!(key, Key::Back | Key::Ok) {
                            self.open_keyboard(fx, false);
                        } else if *key == Key::Left {
                            self.edit(&TextEdit::Left, fx);
                        } else if *key == Key::Right {
                            self.edit(&TextEdit::Right, fx);
                        } else if matches!(key, Key::Up | Key::Down) {
                            self.open_keyboard(fx, false);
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

impl<H: SyncPlayLike> Focusable<H> for SearchScreen {
    fn groups(&self, cx: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        let group = |id, kind, extent, len| GroupSpec {
            id,
            kind,
            extent,
            len,
            seat: Seat::Remembered,
            reachable: AxisMask::BOTH,
            edge: [EdgeRule::Stop; 4],
            elem: ElemKind::Bare,
        };
        out.push(group(
            HEADER,
            GroupKind::Row { wrap: false },
            HEADER_RECT,
            self.header_keys(cx).len(),
        ));
        out.push(group(INPUT, GroupKind::Free, FIELD_RECT, 1));
        if !self.suggestions().is_empty() {
            out.push(group(
                SUGGESTIONS,
                GroupKind::Column,
                BODY,
                self.suggestions().len(),
            ));
        }
        for (row, (_, hits)) in self.shelves().iter().enumerate() {
            out.push(group(
                GroupId(FIRST_SHELF + row as u32),
                GroupKind::Row { wrap: false },
                BODY,
                hits.len(),
            ));
        }
    }
    fn group_of(&self, elem: &u32, cx: &Cx<'_, H>) -> Option<GroupId> {
        if self.header_keys(cx).contains(elem) {
            return Some(HEADER);
        }
        if *elem == FIELD {
            return Some(INPUT);
        }
        if *elem >= SUGGESTION && *elem < SUGGESTION + self.suggestions().len() as u32 {
            return Some(SUGGESTIONS);
        }
        self.result_position(*elem)
            .map(|(row, _)| GroupId(FIRST_SHELF + row as u32))
    }
    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, cx: &Cx<'_, H>) -> Step<u32> {
        let elem = key.elem;
        let target =
            if self.header_keys(cx).contains(&elem) {
                let keys = self.header_keys(cx);
                let index = keys.iter().position(|key| *key == elem).unwrap();
                match dir {
                    Dir::Left => index.checked_sub(1).and_then(|i| keys.get(i).copied()),
                    Dir::Right => keys.get(index + 1).copied(),
                    Dir::Down => Some(FIELD),
                    _ => None,
                }
            } else if elem == FIELD {
                match dir {
                    Dir::Up => Some(SEARCH),
                    Dir::Down => {
                        if !self.suggestions().is_empty() {
                            Some(SUGGESTION)
                        } else if !self.shelves().is_empty() {
                            Some(RESULT)
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            } else if let Some((row, col)) = self.result_position(elem) {
                match dir {
                    Dir::Left => col.checked_sub(1).map(|c| Self::result_key(row, c)),
                    Dir::Right => (col + 1 < self.shelves()[row].1.len())
                        .then(|| Self::result_key(row, col + 1)),
                    Dir::Up if row == 0 => Some(FIELD),
                    Dir::Up | Dir::Down => {
                        let next = if dir == Dir::Up {
                            row.checked_sub(1)
                        } else {
                            Some(row + 1)
                        };
                        next.and_then(|r| {
                            self.shelves().get(r).map(|(_, hits)| {
                                let position = col.saturating_sub(self.left[row]) + self.left[r];
                                Self::result_key(r, position.min(hits.len() - 1))
                            })
                        })
                    }
                }
            } else if elem >= SUGGESTION && elem < SUGGESTION + self.suggestions().len() as u32 {
                match dir {
                    Dir::Up => Some(if elem == SUGGESTION { FIELD } else { elem - 1 }),
                    Dir::Down => (elem + 1 < SUGGESTION + self.suggestions().len() as u32)
                        .then_some(elem + 1),
                    _ => None,
                }
            } else {
                None
            };
        target.map_or(Step::Edge, |elem| Step::Move(self.key(elem)))
    }
    fn place(&self, elem: &u32, cx: &Cx<'_, H>, _: At) -> Option<Placed> {
        let rect = self.rect(*elem, cx)?;
        Some(Placed {
            rect,
            rest_rect: rect,
            clip: if self.header_keys(cx).contains(elem) {
                HEADER_RECT
            } else {
                BODY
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
            self.key(FIELD)
        }
    }
    fn seat(&self, group: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(if group == HEADER {
            SEARCH
        } else if group == INPUT {
            FIELD
        } else if group == SUGGESTIONS {
            SUGGESTION
        } else {
            Self::result_key(group.0.saturating_sub(FIRST_SHELF) as usize, 0)
        })
    }
}

fn heading(kind: Kind) -> &'static str {
    match kind {
        Kind::Movie => msg::browse_kind_movies(),
        Kind::Series => msg::browse_kind_shows(),
        Kind::Episode => msg::browse_kind_episodes(),
        Kind::Person => msg::jellyfin_search_people(),
        Kind::Playlist => msg::music_playlists(),
        Kind::Artist => msg::music_artists(),
        Kind::Album => msg::music_albums(),
        Kind::Song => msg::music_tracks(),
        Kind::Video => msg::jellyfin_search_videos(),
        Kind::Collection => msg::browse_kind_collections(),
    }
}

fn label(
    p: Painter,
    measure: &dyn nj_machine::machine::Measure,
    rect: Rect,
    value: &str,
    size: i32,
    color: [f32; 4],
    center: bool,
) {
    let line = measure.fit_line(value, rect.w, size, false);
    Label::new(line.as_ptr(), size, color)
        .h(if center { HAlign::Center } else { HAlign::Left })
        .draw(p, rect);
}

impl<H: MetadataLike + SyncPlayLike> Screen<H> for SearchScreen {
    fn name(&self) -> &'static str {
        "global_search"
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
            HEADER_RECT,
            msg::browse_chrome_search(),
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
        if let Some(rect) = self.rect(PLAYER, f.cx) {
            widgets::TvLibraryChrome::draw_audio_player(p, rect, focus == Some(PLAYER));
        }
        let search = self.rect(SEARCH, f.cx).unwrap();
        p.rrect(
            search,
            search.w / 2.0,
            search.h / 2.0,
            theme::JELLYFIN_DIALOG_FOCUS,
        );
        widgets::TvLibraryChrome::draw(
            H::detail_chrome(f.cx),
            p,
            [
                self.rect(SEARCH, f.cx).unwrap(),
                self.rect(ACCOUNT, f.cx).unwrap(),
                Rect::new(1758.0, 22.0, 119.0, 75.0),
            ],
            [true, focus == Some(ACCOUNT)],
            38.0,
            theme::size::LABEL,
        );
        let mut stops = self.header_keys(f.cx);
        {
            let _clip = f.clip(p, BODY);
            let field = self.rect(FIELD, f.cx).unwrap();
            if field.intersect(BODY).h > 0.0 {
                icons::draw(
                    p,
                    Icon::Search,
                    Rect::new(151.0, field.y + 11.0, 50.0, 44.0),
                    theme::JELLYFIN_CARD_CAPTION,
                );
                p.rrect(field, 5.0, 5.0, theme::JELLYFIN_SEARCH_FIELD);
                if focus == Some(FIELD) || self.editing {
                    p.rring(field, 5.0, 4.0, theme::JELLYFIN_HEADER_ACTIVE);
                }
                let empty = self.term.text().is_empty();
                label(
                    p,
                    f.measure,
                    field.inset(11.0),
                    if empty {
                        msg::browse_chrome_search()
                    } else {
                        self.term.text()
                    },
                    theme::size::HEADLINE,
                    if empty {
                        theme::JELLYFIN_CARD_CAPTION
                    } else {
                        theme::JELLYFIN_CARD_TITLE
                    },
                    false,
                );
                stops.push(FIELD);
            }
            if self.term.text().is_empty() && self.results.is_some() {
                label(
                    p,
                    f.measure,
                    Rect::new(63.0, 325.0 - self.scroll as f32, 1794.0, 80.0),
                    msg::music_suggestions(),
                    theme::size::DISPLAY,
                    theme::JELLYFIN_CARD_TITLE,
                    true,
                );
                for (index, hit) in self.suggestions().iter().enumerate() {
                    let elem = SUGGESTION + index as u32;
                    let rect = self.rect(elem, f.cx).unwrap();
                    if rect.intersect(BODY).h <= 0.0 {
                        continue;
                    }
                    if focus == Some(elem) {
                        p.rrect(rect, 5.0, 5.0, theme::JELLYFIN_HEADER_ACTIVE);
                    }
                    label(
                        p,
                        f.measure,
                        rect,
                        &hit.title,
                        theme::size::LABEL,
                        if focus == Some(elem) {
                            theme::TINT_WHITE
                        } else {
                            theme::JELLYFIN_HEADER_ACTIVE
                        },
                        true,
                    );
                    stops.push(elem);
                }
            }
            for (row, (kind, hits)) in self.shelves().iter().enumerate() {
                let y = self.shelf_y(row) - self.scroll as f32;
                let (width, height, _, visible) = Self::dimensions(*kind);
                if y + height + 180.0 < BODY.y || y > BODY.y + BODY.h {
                    continue;
                }
                label(
                    p,
                    f.measure,
                    Rect::new(63.0, y, 1794.0, 60.0),
                    heading(*kind),
                    theme::size::DISPLAY,
                    theme::JELLYFIN_CARD_TITLE,
                    false,
                );
                let first = self.left[row];
                for (col, hit) in hits.iter().enumerate().skip(first).take(visible) {
                    let elem = Self::result_key(row, col);
                    let rect = self.rect(elem, f.cx).unwrap();
                    let icon = match kind {
                        Kind::Person | Kind::Artist => Icon::User,
                        Kind::Album | Kind::Song | Kind::Playlist => Icon::LibraryMusic,
                        Kind::Series | Kind::Episode => Icon::LibraryTv,
                        _ => Icon::LibraryMovie,
                    };
                    let art = widgets::Art::Jellyfin {
                        sid: self.scope.sid.raw(),
                        key: &hit.image,
                        res: (width as i32, height as i32),
                        title: &hit.title,
                        fallback: widgets::JellyfinCard::Media {
                            icon: Some(icon),
                            watched: false,
                        },
                    };
                    card_row::draw_webos_tile(p, art, rect, focus == Some(elem), None);
                    card_row::draw_webos_tile_labels(p, rect, &hit.title, &hit.subtitle, f.measure);
                    stops.push(elem);
                }
            }
            if self.results.as_ref().is_some_and(|result| result.partial) {
                label(
                    p,
                    f.measure,
                    Rect::new(63.0, field.y - 42.0, 1794.0, 32.0),
                    msg::jellyfin_search_partial(),
                    theme::size::CAPTION,
                    theme::JELLYFIN_CARD_CAPTION,
                    true,
                );
            }
            if self.receipt.is_some() && self.results.is_none() {
                label(
                    p,
                    f.measure,
                    Rect::new(63.0, 340.0, 1794.0, 80.0),
                    msg::jellyfin_search_loading(),
                    theme::size::LABEL,
                    theme::JELLYFIN_CARD_TITLE,
                    true,
                );
            }
            if self.failed
                || self
                    .results
                    .as_ref()
                    .is_some_and(|r| !self.term.text().is_empty() && r.shelves.is_empty())
            {
                let message = if self.failed {
                    msg::jellyfin_search_failed().to_owned()
                } else {
                    msg::browse_search_no_results(self.term.text())
                };
                label(
                    p,
                    f.measure,
                    Rect::new(63.0, 340.0, 1794.0, 80.0),
                    &message,
                    theme::size::LABEL,
                    theme::JELLYFIN_CARD_TITLE,
                    true,
                );
            }
        }
        for elem in stops {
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
