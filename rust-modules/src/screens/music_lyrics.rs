//! Native Jellyfin TV lyrics page. Timed lyrics follow the active audio
//! session and a selected line seeks that same song without replacing its queue.

use super::{AppFx, AppLike, Budget, Canon, ContentReq, Cow, Cx, Delivery, Dir, DrawFrame,
    Edge, Effects, Enter, EntryId, FocusKey, FocusTarget, Focusable, Fx, GroupId, GroupSpec,
    Handled, HomeTab, InputKind, InstanceId, Key, LogicalState, Machine, MachineId, Placed,
    PlayerLike, Provenance, Rect, RenderStrategy, Screen, ScreenEvent, ServerId, Step, TextView};
use super::library_tabs::{ACCOUNT, BACK, HEADER_KEYS, HOME, MusicHeader, SEARCH};
use crate::jf::music::{self, Binding, LyricLine};
use crate::ui::screen::{Activate, At, AxisMask, EdgeRule, ElemKind, GroupKind, Hover, Link, Seat, Stop};
use crate::ui::theme;
use nj_machine::machine::By;
use nj_platform::i18n::msg;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(crate) const SHAPE: &str = "MusicLyrics{song:opt<u64>,busy:bool,lines:[{text:str,start:opt<u64>}],current:opt<u64>,selected:u32,manual:bool,scroll:f32}";
const HEADER_GROUP: GroupId = GroupId(0);
const LINE_GROUP: GroupId = GroupId(1);
const HEADER_FRAME: Rect = Rect::new(0.0, 0.0, 1920.0, 118.45);
const VIEWPORT: Rect = Rect::new(0.0, 118.45, 1920.0, 961.55);
const CONTROLS: [Rect; 4] = [
    Rect::new(29.4, 21.6, 75.0, 75.0), Rect::new(120.1, 21.6, 75.0, 75.0),
    Rect::new(1582.5, 21.6, 75.0, 75.0), Rect::new(1673.3, 21.6, 75.0, 75.0),
];
const NOW_PLAYING: u32 = super::BAND - 24;
const NOW_PLAYING_RECT: Rect = Rect::new(1491.8, 21.6, 75.0, 75.0);
const FOCUS_HEADER: [u32; 5] = [BACK, HOME, NOW_PLAYING, SEARCH, ACCOUNT];
const FIRST_LINE: u32 = 3;
const TYPE: i32 = 51;

pub(crate) struct LyricsScreen {
    entry: EntryId,
    instance: InstanceId,
    sid: ServerId,
    binding: Binding,
    song: Option<i64>,
    receipt: Option<Receiver<Option<Vec<LyricLine>>>>,
    lines: Vec<LyricLine>,
    frames: Vec<Rect>,
    current: Option<usize>,
    selected: u32,
    manual: bool,
    scroll: f32,
}

impl LyricsScreen {
    pub(crate) fn new(entry: EntryId, instance: InstanceId, sid: ServerId, binding: Binding) -> Self {
        Self { entry, instance, sid, binding, song: None, receipt: None, lines: Vec::new(),
            frames: Vec::new(), current: None, selected: BACK, manual: false, scroll: 0.0 }
    }

    fn key(&self, elem: u32) -> FocusKey<u32> { FocusKey { entry: self.entry, elem } }

    fn index(&self, elem: u32) -> Option<usize> {
        let index = elem.checked_sub(FIRST_LINE)? as usize;
        (index < self.lines.len()).then_some(index)
    }

    fn element(index: usize) -> u32 { FIRST_LINE + index as u32 }

    fn line_rect(&self, index: usize) -> Option<Rect> {
        self.frames.get(index).map(|rect| Rect::new(rect.x, rect.y - self.scroll, rect.w, rect.h))
    }

    fn max_scroll(&self) -> f32 {
        self.frames.last().map_or(0.0, |rect| (rect.y + rect.h - VIEWPORT.y - VIEWPORT.h).max(0.0))
    }

    fn layout(&mut self, measure: &dyn nj_machine::machine::Measure) {
        let max_width = self.lines.iter().map(|line| measure.width_str(&line.text, TYPE, false))
            .fold(0.0f32, f32::max).clamp(1.0, 1540.0).ceil() + 51.625;
        let left = (Rect::FULL.w - max_width) / 2.0;
        let mut y = VIEWPORT.y;
        self.frames = self.lines.iter().map(|line| {
            let width = (measure.width_str(&line.text, TYPE, false).ceil() + 51.625).clamp(50.625, max_width);
            let text = TextView::new(&line.text, TYPE, theme::JELLYFIN_CARD_TITLE)
                .with_measure(measure).break_long_words();
            let height = (text.measure_h((width - 50.625).max(1.0)) + 31.0).max(101.25);
            let rect = Rect::new(left, y, width, height);
            y += height + 10.125;
            rect
        }).collect();
    }

    fn center(&mut self, index: usize) {
        if let Some(rect) = self.frames.get(index) {
            self.scroll = (rect.cy() - VIEWPORT.cy()).clamp(0.0, self.max_scroll());
        }
    }

    fn reveal(&mut self, index: usize) {
        if let Some(rect) = self.line_rect(index) {
            if rect.y < VIEWPORT.y { self.scroll += rect.y - VIEWPORT.y; }
            else if rect.y + rect.h > VIEWPORT.y + VIEWPORT.h {
                self.scroll += rect.y + rect.h - VIEWPORT.y - VIEWPORT.h;
            }
            self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        }
    }

    fn focus<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        self.selected = elem;
        fx.push(Fx::Deliver(MachineId::Instance(self.instance), Delivery::Screen(
            ScreenEvent::Enter(Enter::Fresh { focus: FocusTarget::Elem(self.key(elem)) }))));
        fx.invalidate(Provenance::Input);
    }

    fn tick<H: PlayerLike>(&mut self, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) {
        let view = H::music(cx).filter(|_| music::binding(self.sid) == Some(self.binding));
        let song = view.map(|view| view.row.id);
        if song != self.song {
            self.song = song;
            self.receipt = None;
            self.lines.clear();
            self.frames.clear();
            self.current = None;
            self.manual = false;
            self.scroll = 0.0;
            self.focus(BACK, fx);
            if let Some(song) = song {
                let (reply, receipt) = mpsc::channel();
                self.receipt = Some(receipt);
                fx.push(Fx::App(AppFx::MusicLyrics { sid: self.sid, binding: self.binding, song, reply }));
            }
        }
        if let Some(receipt) = &self.receipt {
            let result = match receipt.try_recv() {
                Ok(lines) => Some(lines),
                Err(TryRecvError::Disconnected) => Some(None),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.receipt = None;
                self.lines = result.unwrap_or_default();
                self.layout(cx.measure);
                if !self.lines.is_empty() { self.focus(FIRST_LINE, fx); }
                fx.invalidate(Provenance::Input);
            }
        }
        let position = view.map_or(0, |view| view.snapshot.position_ms);
        let current = self.lines.iter().rposition(|line| line.start_ms.is_some_and(|start| start <= position));
        if self.current != current {
            self.current = current;
            if !self.manual {
                if let Some(index) = current {
                    self.center(index);
                    self.focus(Self::element(index), fx);
                }
            }
            fx.invalidate(Provenance::Input);
        }
    }
}

impl<H: PlayerLike> Machine<H> for LyricsScreen {
    type Ev = ScreenEvent<H>;
    fn step(&mut self, event: &Self::Ev, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) -> Handled {
        match event {
            ScreenEvent::Mount | ScreenEvent::Tick(_) => self.tick(cx, fx),
            ScreenEvent::FocusMoved { to, by, .. } => {
                self.selected = to.elem;
                if matches!(by, By::Dir | By::Pointer) {
                    self.manual = true;
                    if let Some(index) = self.index(to.elem) { self.reveal(index); }
                }
                fx.invalidate(Provenance::Input);
            }
            ScreenEvent::Activate(elem) => {
                let request = match *elem {
                    BACK | NOW_PLAYING => ContentReq::Back,
                    HOME => ContentReq::MainTab(HomeTab::Home),
                    SEARCH => ContentReq::MainTab(HomeTab::Search),
                    ACCOUNT => ContentReq::Account,
                    _ => {
                        let (Some(song), Some(index)) = (self.song, self.index(*elem)) else { return Handled::Yes; };
                        let Some(position_ms) = self.lines[index].start_ms else { return Handled::Yes; };
                        self.manual = false;
                        ContentReq::MusicSeekLyric { song, position_ms }
                    }
                };
                fx.push(Fx::App(AppFx::Content(request)));
            }
            ScreenEvent::Input(input) => match &input.kind {
                InputKind::Key { key: Key::Back, edge: Edge::Down, .. } => fx.push(Fx::App(AppFx::Content(ContentReq::Back))),
                InputKind::Wheel { dy } => {
                    self.manual = true;
                    self.scroll = (self.scroll + dy * 80.0).clamp(0.0, self.max_scroll());
                    fx.invalidate(Provenance::Input);
                }
                InputKind::Key { key, sym, wcode, edge: Edge::Down, .. } => {
                    use crate::ui::consts::{classify_input, Key as RemoteKey};
                    let request = match classify_input(*key, *sym, *wcode) {
                        RemoteKey::Pause => ContentReq::MusicPause(Some(true)),
                        RemoteKey::Play => ContentReq::MusicPause(Some(false)),
                        RemoteKey::PlayPause => ContentReq::MusicPause(None),
                        RemoteKey::Stop => ContentReq::MusicStop,
                        RemoteKey::Left { alt: true } => ContentReq::MusicSeekRelative(-10_000),
                        RemoteKey::Right { alt: true } => ContentReq::MusicSeekRelative(30_000),
                        _ => return Handled::No,
                    };
                    fx.push(Fx::App(AppFx::Content(request)));
                }
                _ => return Handled::No,
            },
            _ => return Handled::No,
        }
        Handled::Yes
    }
}

impl<H: AppLike> Focusable<H> for LyricsScreen {
    fn groups(&self, _: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        let group = |id, kind, len, extent| GroupSpec { id, kind, len, extent, seat: Seat::Remembered,
            reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4], elem: ElemKind::Bare };
        out.push(group(HEADER_GROUP, GroupKind::Row { wrap: false }, FOCUS_HEADER.len(), HEADER_FRAME));
        if !self.lines.is_empty() { out.push(group(LINE_GROUP, GroupKind::Column, self.lines.len(), VIEWPORT)); }
    }

    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        if FOCUS_HEADER.contains(elem) { Some(HEADER_GROUP) }
        else { self.index(*elem).map(|_| LINE_GROUP) }
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        let next = if let Some(index) = FOCUS_HEADER.iter().position(|&elem| elem == key.elem) {
            match dir {
                Dir::Left => index.checked_sub(1).and_then(|index| FOCUS_HEADER.get(index)).copied(),
                Dir::Right => FOCUS_HEADER.get(index + 1).copied(),
                _ => None,
            }
        } else if let Some(index) = self.index(key.elem) {
            match dir {
                Dir::Up => index.checked_sub(1).map(Self::element),
                Dir::Down if index + 1 < self.lines.len() => Some(Self::element(index + 1)),
                _ => None,
            }
        } else { None };
        next.map_or(Step::Edge, |elem| Step::Move(self.key(elem)))
    }

    fn place(&self, elem: &u32, _: &Cx<'_, H>, _: At) -> Option<Placed> {
        if *elem == NOW_PLAYING { return Some(Placed { rect: NOW_PLAYING_RECT, rest_rect: NOW_PLAYING_RECT, clip: HEADER_FRAME, index: Some(2) }); }
        if let Some(index) = HEADER_KEYS.iter().position(|key| key == elem) {
            let rect = CONTROLS[index];
            let position = FOCUS_HEADER.iter().position(|key| key == elem)?;
            return Some(Placed { rect, rest_rect: rect, clip: HEADER_FRAME, index: Some(position as u32) });
        }
        let index = self.index(*elem)?;
        let rect = self.line_rect(index)?;
        Some(Placed { rect, rest_rect: rect, clip: VIEWPORT, index: Some(index as u32) })
    }

    fn reconcile(&self, want: FocusKey<u32>, _: &Cx<'_, H>) -> FocusKey<u32> {
        if FOCUS_HEADER.contains(&want.elem) || self.index(want.elem).is_some() { want }
        else { self.key(BACK) }
    }

    fn seat(&self, group: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(if group == LINE_GROUP {
            self.index(self.selected).or(self.current).map_or(FIRST_LINE, Self::element)
        } else { BACK })
    }
}

impl<H: PlayerLike> Screen<H> for LyricsScreen {
    fn name(&self) -> &'static str { super::NAME }
    fn state(&self) -> &dyn LogicalState { self }
    fn crumb(&self, _: &Cx<'_, H>) -> Option<Cow<'_, str>> { None }
    fn prepare(&mut self, _: &mut Budget, _: &Cx<'_, H>) {}
    fn render(&self) -> RenderStrategy { RenderStrategy::Page }
    fn strip_reachable(&self) -> bool { false }
    fn glides(&self) -> bool { true }

    fn links(&self, out: &mut Vec<Link>) {
        if !self.lines.is_empty() {
            out.push(Link { from: HEADER_GROUP, dir: Dir::Down, to: LINE_GROUP });
            out.push(Link { from: LINE_GROUP, dir: Dir::Up, to: HEADER_GROUP });
        }
    }

    fn draw(&mut self, f: &mut DrawFrame<'_, '_, H>) {
        let p = f.painter.alpha(f.page_alpha);
        p.rrect(Rect::FULL, 0.0, 0.0, theme::SURFACE_APP);
        p.rrect(HEADER_FRAME, 0.0, 0.0, theme::JELLYFIN_HEADER);
        let focus = f.focus.current.filter(|focus| focus.entry == self.entry).map(|focus| focus.elem);
        MusicHeader { frame: HEADER_FRAME, controls: CONTROLS, clock: Rect::new(1760.0, 21.6, 140.0, 75.0),
            icon_size: 38.0, clock_size: super::PLAYER_TYPE }.draw(f, p, self.entry, focus, H::music_chrome(f.cx));
        TextView::new(msg::music_lyrics(), theme::size::HEADLINE, theme::JELLYFIN_CARD_TITLE)
            .with_measure(f.measure).max_lines(1).draw(p, Rect::new(219.0, 40.5, 700.0, 58.0));
        let ink = if focus == Some(NOW_PLAYING) { theme::JELLYFIN_HEADER_ACTIVE } else { theme::JELLYFIN_CARD_TITLE };
        crate::ui::icons::draw(p, crate::ui::icons::Icon::LibraryMusic,
            Rect::new(NOW_PLAYING_RECT.cx() - 19.0, NOW_PLAYING_RECT.cy() - 19.0, 38.0, 38.0), ink);
        f.stop(p, Stop { key: self.key(NOW_PLAYING), rect: NOW_PLAYING_RECT, rest_rect: NOW_PLAYING_RECT,
            clip: HEADER_FRAME, hover: Hover::Focus, activate: Activate::Direct });
        if self.lines.is_empty() {
            let status = if self.receipt.is_some() { msg::music_loading() } else { msg::music_no_lyrics() };
            TextView::new(status, TYPE, theme::JELLYFIN_CARD_TITLE)
                .with_measure(f.measure).h(crate::ui::label::HAlign::Center)
                .draw(p, Rect::new(0.0, VIEWPORT.y, Rect::FULL.w, 100.0));
            return;
        }
        let _clip = f.clip(p, VIEWPORT);
        let clipped = p.clipped(VIEWPORT);
        for (index, line) in self.lines.iter().enumerate() {
            let Some(rect) = self.line_rect(index) else { continue; };
            if rect.y + rect.h <= VIEWPORT.y { continue; }
            if rect.y >= VIEWPORT.y + VIEWPORT.h { break; }
            let elem = Self::element(index);
            let focused = focus == Some(elem);
            let opacity = match self.current {
                Some(current) if index < current => 0.7,
                Some(current) if index > current => 0.3,
                _ => 1.0,
            };
            if focused { clipped.rrect(rect, 12.0, 12.0, theme::JELLYFIN_LYRICS_FOCUS); }
            TextView::new(&line.text, TYPE, theme::JELLYFIN_CARD_TITLE)
                .with_measure(f.measure).break_long_words().draw(clipped.alpha(if focused { 1.0 } else { opacity }), Rect::new(rect.x + 25.3125, rect.y + 32.4, (rect.w - 50.625).max(1.0), rect.h - 32.4));
            f.stop(p, Stop { key: self.key(elem), rect, rest_rect: rect, clip: VIEWPORT,
                hover: Hover::Focus, activate: Activate::Direct });
        }
    }
}

impl LogicalState for LyricsScreen {
    fn write(&self, c: &mut Canon) {
        c.option(self.song, |c, song| { c.u64(song as u64); }).bool(self.receipt.is_some()).seq(self.lines.len());
        for line in &self.lines {
            c.str(&line.text).option(line.start_ms, |c, start| { c.u64(start); });
        }
        c.option(self.current, |c, index| { c.u64(index as u64); })
            .u32(self.selected).bool(self.manual).f32(self.scroll);
    }

    fn probe(&self, out: &mut String) {
        use std::fmt::Write as _;
        let _ = write!(out, "page=lyrics lines={} busy={} current={}", self.lines.len(), self.receipt.is_some(),
            self.current.map_or(0, |index| index + 1));
    }
}
