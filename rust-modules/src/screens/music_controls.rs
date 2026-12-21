//! The fullscreen music player's native remote controls.

use super::{AudioPhase, EntryId, FocusKey, GroupId, Icon, Infallible, AppLike, PlayerLike, Rect,
    Repeat, RowKey, Snapshot, BACK, HOME, NEXT, PREVIOUS, REPEAT, SHUFFLE, STOP, TRANSPORT, SONG_FAVORITE, SEEK_BACK, SEEK_FORWARD, SAVE_QUEUE, LYRICS, QUEUE_MORE};
use super::queue_panel::QueuePanel;
use super::library_tabs::{ACCOUNT, PLAYER, SEARCH, SYNCPLAY};
use crate::ui::form::FormTable;
use crate::ui::screen::{Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable,
    GroupKind, GroupSpec, Hover, Link, Placed, Seat, Step, Stop};
use crate::ui::{icons, theme, widgets, Painter};
use nj_machine::machine::Cx;

const GROUP_TRANSPORT: GroupId = GroupId(0);
const GROUP_HEADER: GroupId = GroupId(1);
const GROUP_QUEUE: GroupId = GroupId(2);
const GROUP_QUEUE_TOOLS: GroupId = GroupId(3);
const BUTTON: f32 = 75.0;
const TRANSPORT_Y: f32 = 484.0;
const ROW: [(u32, f32); 10] = [
    (SEEK_BACK, 378.4), (PREVIOUS, 469.1), (TRANSPORT, 575.2), (STOP, 681.2), (NEXT, 772.0), (SEEK_FORWARD, 862.7),
    (SONG_FAVORITE, 1501.6), (LYRICS, 1592.3), (SHUFFLE, 1683.0), (REPEAT, 1773.8),
];
const BACK_BUTTON: Rect = Rect::new(29.4, 21.6, BUTTON, BUTTON);
const HOME_BUTTON: Rect = Rect::new(120.1, 21.6, BUTTON, BUTTON);
const GROUP_BUTTON: Rect = Rect::new(1401.1, 21.6, BUTTON, BUTTON);
const PLAYER_BUTTON: Rect = Rect::new(1491.8, 21.6, BUTTON, BUTTON);
const SEARCH_BUTTON: Rect = Rect::new(1582.5, 21.6, BUTTON, BUTTON);
const ACCOUNT_BUTTON: Rect = Rect::new(1673.3, 21.6, BUTTON, BUTTON);
const CLOCK: Rect = Rect::new(1760.0, 21.6, 140.0, BUTTON);
const SAVE_BUTTON: Rect = Rect::new(1683.0, 646.4, BUTTON, BUTTON);
const MORE_BUTTON: Rect = Rect::new(1773.8, 646.4, BUTTON, BUTTON);
const TOOLS: [u32; 2] = [SAVE_QUEUE, QUEUE_MORE];
const HEADER: [u32; 6] = [BACK, HOME, SYNCPLAY, PLAYER, SEARCH, ACCOUNT];

pub(super) struct MusicControls<'a> {
    form: &'a FormTable<super::Action, (), Infallible>,
    entry: EntryId,
    state: Option<Snapshot>,
    queue: &'a QueuePanel,
    favorite: Option<bool>,
    favorite_pending: bool,
    group_member: bool,
}

impl<'a> MusicControls<'a> {
    pub(super) fn new(form: &'a FormTable<super::Action, (), Infallible>, entry: EntryId,
        state: Option<Snapshot>, queue: &'a QueuePanel, favorite: Option<bool>, favorite_pending: bool, group_member: bool) -> Self {
        Self { form, entry, state, queue, favorite, favorite_pending, group_member }
    }

    fn key(&self, elem: u32) -> FocusKey<u32> { FocusKey { entry: self.entry, elem } }

    fn enabled(&self, elem: u32) -> bool {
        self.form.index_of_key(RowKey(elem)).and_then(|index| self.form.activate(index)).is_some()
    }

    fn rect(elem: u32) -> Option<Rect> {
        match elem {
            BACK => return Some(BACK_BUTTON),
            HOME => return Some(HOME_BUTTON),
            SYNCPLAY => return Some(GROUP_BUTTON),
            PLAYER => return Some(PLAYER_BUTTON),
            TRANSPORT => return Some(Rect::new(567.6, 476.5, 90.2, 90.2)),
            SEARCH => return Some(SEARCH_BUTTON),
            ACCOUNT => return Some(ACCOUNT_BUTTON),
            SAVE_QUEUE => return Some(SAVE_BUTTON),
            QUEUE_MORE => return Some(MORE_BUTTON),
            _ => {}
        }
        ROW.iter().find(|&&(key, _)| key == elem)
            .map(|&(_, x)| Rect::new(x, TRANSPORT_Y, BUTTON, BUTTON))
    }

    fn presentation(&self, elem: u32) -> (Icon, bool) {
        let queue = self.state.map(|state| state.queue).unwrap_or_default();
        match elem {
            SEEK_BACK => (Icon::StockMusicRewind, false),
            SEEK_FORWARD => (Icon::StockMusicForward, false),
            PREVIOUS => (Icon::StockPreviousTrack, false),
            TRANSPORT if self.state.is_some_and(|state| !state.paused
                && matches!(state.phase, AudioPhase::Opening | AudioPhase::Active(_))) => (Icon::StockMusicPause, false),
            TRANSPORT => (Icon::StockMusicPlay, false),
            STOP => (Icon::StockStop, false),
            NEXT => (Icon::StockNextTrack, false),
            SONG_FAVORITE => (Icon::StockFavorite, self.favorite == Some(true)),
            SAVE_QUEUE => (Icon::StockSave, false),
            QUEUE_MORE => (Icon::StockMoreVertical, false),
            LYRICS => (Icon::StockLyrics, false),
            SHUFFLE => (Icon::Shuffle, queue.shuffle),
            REPEAT => (if queue.repeat == Repeat::One { Icon::StockRepeatOne } else { Icon::StockRepeat }, queue.repeat != Repeat::Off),
            HOME => (Icon::StockHome, false),
            SYNCPLAY => (Icon::StockGroups, self.group_member),
            PLAYER => (Icon::LibraryMusic, false),
            _ => (Icon::StockBack, false),
        }
    }

    pub(super) fn links(&self, out: &mut Vec<Link>) {
        out.push(Link { from: GROUP_TRANSPORT, dir: Dir::Up, to: GROUP_HEADER });
        out.push(Link { from: GROUP_HEADER, dir: Dir::Down, to: GROUP_TRANSPORT });
        out.push(Link { from: GROUP_TRANSPORT, dir: Dir::Down, to: GROUP_QUEUE });
        out.push(Link { from: GROUP_QUEUE, dir: Dir::Up, to: GROUP_TRANSPORT });
        if TOOLS.iter().any(|key| self.enabled(*key)) {
            out.extend([
                Link { from: GROUP_TRANSPORT, dir: Dir::Right, to: GROUP_QUEUE_TOOLS },
                Link { from: GROUP_QUEUE, dir: Dir::Right, to: GROUP_QUEUE_TOOLS },
                Link { from: GROUP_QUEUE_TOOLS, dir: Dir::Up, to: GROUP_TRANSPORT },
                Link { from: GROUP_QUEUE_TOOLS, dir: Dir::Left, to: GROUP_QUEUE },
                Link { from: GROUP_QUEUE_TOOLS, dir: Dir::Down, to: GROUP_QUEUE },
            ]);
        }
    }

    pub(super) fn draw<H: PlayerLike>(&self, f: &mut DrawFrame<'_, '_, H>, p: Painter) {
        let focus = f.focus.current.filter(|focus| focus.entry == self.entry).map(|key| key.elem);
        for elem in ROW.iter().map(|(key, _)| *key).chain([BACK, HOME, SYNCPLAY, PLAYER, SAVE_QUEUE, QUEUE_MORE]) {
            let Some(frame) = Self::rect(elem) else { continue; };
            let (icon, active) = self.presentation(elem);
            let enabled = self.enabled(elem);
            if (TOOLS.contains(&elem) || matches!(elem, SYNCPLAY | PLAYER)) && !enabled { continue; }
            let focused = enabled && focus == Some(elem);
            let ink = if focused { theme::stock_accent() }
                else if elem == SONG_FAVORITE && active { theme::JELLYFIN_FAVORITE }
                else if active { theme::stock_accent() }
                else { theme::JELLYFIN_TRANSPORT_INK };
            let icon_size = if elem == TRANSPORT { 90.1565 } else { 45.0783 };
            let size = icon_size * if focused { 1.3 } else { 1.0 };
            icons::draw(p.alpha(if enabled && !(elem == SONG_FAVORITE && self.favorite_pending) { 1.0 } else { 0.35 }), icon,
                Rect::new(frame.cx() - size * 0.5, frame.cy() - size * 0.5, size, size), ink);
            if enabled {
                f.stop(p, Stop { key: self.key(elem), rect: frame, rest_rect: frame, clip: Rect::FULL,
                    hover: Hover::Focus, activate: Activate::Direct });
            }
        }
        let chrome = H::music_chrome(f.cx);
        widgets::TvLibraryChrome::draw_with_ink(chrome, p, [SEARCH_BUTTON, ACCOUNT_BUTTON, CLOCK],
            [focus == Some(SEARCH), focus == Some(ACCOUNT)], 45.0, super::PLAYER_TYPE, theme::JELLYFIN_TRANSPORT_INK);
        for elem in [SEARCH, ACCOUNT] {
            if self.enabled(elem) {
                let frame = Self::rect(elem).expect("player header control");
                f.stop(p, Stop { key: self.key(elem), rect: frame, rest_rect: frame, clip: Rect::FULL,
                    hover: Hover::Focus, activate: Activate::Direct });
            }
        }
    }
}

impl<H: AppLike> Focusable<H> for MusicControls<'_> {
    fn groups(&self, _: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        let left = ROW[0].1;
        let right = ROW[ROW.len() - 1].1 + BUTTON;
        out.push(GroupSpec { id: GROUP_TRANSPORT, kind: GroupKind::Row { wrap: false },
            seat: Seat::Remembered, reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4],
            extent: Rect::new(left, TRANSPORT_Y, right - left, BUTTON),
            len: ROW.iter().filter(|(elem, _)| self.enabled(*elem)).count(), elem: ElemKind::Bare });
        if self.enabled(BACK) {
            out.push(GroupSpec { id: GROUP_HEADER, kind: GroupKind::Row { wrap: false },
                seat: Seat::Remembered, reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4],
                extent: BACK_BUTTON.union(ACCOUNT_BUTTON), len: HEADER.iter().filter(|&&key| self.enabled(key)).count(), elem: ElemKind::Bare });
        }
        if TOOLS.iter().any(|key| self.enabled(*key)) {
            out.push(GroupSpec { id: GROUP_QUEUE_TOOLS, kind: GroupKind::Row { wrap: false },
                seat: Seat::First, reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4],
                extent: SAVE_BUTTON.union(MORE_BUTTON), len: TOOLS.iter().filter(|key| self.enabled(**key)).count(), elem: ElemKind::Bare });
        }
        if self.queue.len() > 0 {
            out.push(GroupSpec { id: GROUP_QUEUE, kind: GroupKind::Column, seat: Seat::Remembered,
                reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4], extent: QueuePanel::FRAME,
                len: self.queue.len(), elem: ElemKind::Bare });
        }
    }

    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        if self.queue.contains(*elem) { return Some(GROUP_QUEUE); }
        if TOOLS.contains(elem) && self.enabled(*elem) { return Some(GROUP_QUEUE_TOOLS); }
        (self.enabled(*elem) && Self::rect(*elem).is_some())
            .then_some(if HEADER.contains(elem) { GROUP_HEADER } else { GROUP_TRANSPORT })
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        if let Some(at) = HEADER.iter().position(|&elem| elem == key.elem) {
            let next = match dir {
                Dir::Left => HEADER[..at].iter().rfind(|&&elem| self.enabled(elem)),
                Dir::Right => HEADER[at + 1..].iter().find(|&&elem| self.enabled(elem)),
                _ => None,
            };
            return next.map_or(Step::Edge, |&elem| Step::Move(self.key(elem)));
        }
        if let Some(at) = TOOLS.iter().position(|&elem| elem == key.elem) {
            let next = match dir {
                Dir::Left => TOOLS[..at].iter().rfind(|&&elem| self.enabled(elem)),
                Dir::Right => TOOLS[at+1..].iter().find(|&&elem| self.enabled(elem)),
                _ => None,
            };
            return next.map_or(Step::Edge, |&elem| Step::Move(self.key(elem)));
        }
        if self.queue.contains(key.elem) {
            return self.queue.neighbour(key.elem, dir).map_or(Step::Edge, |elem| Step::Move(self.key(elem)));
        }
        let Some(at) = ROW.iter().position(|&(elem, _)| elem == key.elem) else { return Step::Edge; };
        let next = match dir {
            Dir::Left => ROW[..at].iter().rfind(|&&(elem, _)| self.enabled(elem)),
            Dir::Right => ROW[at + 1..].iter().find(|&&(elem, _)| self.enabled(elem)),
            _ => None,
        };
        next.map_or(Step::Edge, |&(elem, _)| Step::Move(self.key(elem)))
    }

    fn place(&self, elem: &u32, _: &Cx<'_, H>, _: At) -> Option<Placed> {
        if let Some(rect) = self.queue.place(*elem) {
            return Some(Placed { rect, rest_rect: rect, clip: QueuePanel::FRAME,
                index: QueuePanel::index(*elem).map(|index| index as u32) });
        }
        if !self.enabled(*elem) { return None; }
        let rect = Self::rect(*elem)?;
        Some(Placed { rect, rest_rect: rect, clip: Rect::FULL, index: None })
    }

    fn reconcile(&self, want: FocusKey<u32>, _: &Cx<'_, H>) -> FocusKey<u32> {
        if self.queue.contains(want.elem) || (self.enabled(want.elem) && Self::rect(want.elem).is_some()) { want }
        else { self.key(TRANSPORT) }
    }

    fn seat(&self, group: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(match group {
            GROUP_HEADER => BACK,
            GROUP_QUEUE => self.queue.seat(),
            GROUP_QUEUE_TOOLS => if self.enabled(SAVE_QUEUE) { SAVE_QUEUE } else { QUEUE_MORE },
            _ => TRANSPORT,
        })
    }
}
