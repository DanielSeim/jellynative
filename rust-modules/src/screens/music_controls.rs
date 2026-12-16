//! The fullscreen music player's native remote controls.

use super::{AudioPhase, EntryId, FocusKey, GroupId, Icon, Infallible, AppLike, Rect,
    Repeat, RowKey, Snapshot, BACK, HOME, NEXT, PREVIOUS, REPEAT, SHUFFLE, STOP, TRANSPORT};
use super::queue_panel::QueuePanel;
use crate::ui::form::FormTable;
use crate::ui::label::HAlign;
use crate::ui::screen::{Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable,
    GroupKind, GroupSpec, Hover, Link, Placed, Seat, Step, Stop};
use crate::ui::text_view::TextView;
use crate::ui::{icons, theme, widgets, Env, Painter, View};
use nj_machine::machine::Cx;
use nj_platform::i18n::msg;

const GROUP_TRANSPORT: GroupId = GroupId(0);
const GROUP_HEADER: GroupId = GroupId(1);
const GROUP_QUEUE: GroupId = GroupId(2);
const BUTTON: f32 = 56.0;
const TRANSPORT_Y: f32 = 414.0;
const ROW: [(u32, f32); 6] = [
    (PREVIOUS, 438.0), (TRANSPORT, 516.0), (STOP, 595.0), (NEXT, 662.0),
    (SHUFFLE, 1481.0), (REPEAT, 1548.0),
];
const BACK_BUTTON: Rect = Rect::new(23.0, 15.0, BUTTON, BUTTON);
const HOME_BUTTON: Rect = Rect::new(88.0, 15.0, BUTTON, BUTTON);

pub(super) struct MusicControls<'a> {
    form: &'a FormTable<super::Action, (), Infallible>,
    entry: EntryId,
    state: Option<Snapshot>,
    queue: &'a QueuePanel,
}

impl<'a> MusicControls<'a> {
    pub(super) fn new(form: &'a FormTable<super::Action, (), Infallible>, entry: EntryId,
        state: Option<Snapshot>, queue: &'a QueuePanel) -> Self {
        Self { form, entry, state, queue }
    }

    fn key(&self, elem: u32) -> FocusKey<u32> { FocusKey { entry: self.entry, elem } }

    fn enabled(&self, elem: u32) -> bool {
        self.form.index_of_key(RowKey(elem)).and_then(|index| self.form.activate(index)).is_some()
    }

    fn rect(elem: u32) -> Option<Rect> {
        match elem {
            BACK => return Some(BACK_BUTTON),
            HOME => return Some(HOME_BUTTON),
            _ => {}
        }
        ROW.iter().find(|&&(key, _)| key == elem)
            .map(|&(_, x)| Rect::new(x, TRANSPORT_Y, BUTTON, BUTTON))
    }

    fn presentation(&self, elem: u32) -> (Icon, &'static str, bool) {
        let queue = self.state.map(|state| state.queue).unwrap_or_default();
        match elem {
            PREVIOUS => (Icon::Previous, msg::music_previous_song(), false),
            TRANSPORT if self.state.is_some_and(|state| !state.paused
                && matches!(state.phase, AudioPhase::Opening | AudioPhase::Active(_))) =>
                (Icon::Pause, msg::music_pause(), false),
            TRANSPORT => (Icon::Play, msg::music_play(), false),
            STOP => (Icon::Stop, msg::music_stop(), false),
            NEXT => (Icon::Next, msg::music_next_song(), false),
            SHUFFLE => (Icon::Shuffle, if queue.shuffle { msg::music_shuffle_on() } else { msg::music_shuffle_off() }, queue.shuffle),
            REPEAT => (Icon::Repeat, match queue.repeat {
                Repeat::Off => msg::music_repeat_off(), Repeat::All => msg::music_repeat_all(),
                Repeat::One => msg::music_repeat_one(),
            }, queue.repeat != Repeat::Off),
            HOME => (Icon::Home, msg::browse_chrome_home(), false),
            _ => (Icon::ChevronLeft, msg::music_back(), false),
        }
    }

    pub(super) fn links(&self, out: &mut Vec<Link>) {
        out.push(Link { from: GROUP_TRANSPORT, dir: Dir::Up, to: GROUP_HEADER });
        out.push(Link { from: GROUP_HEADER, dir: Dir::Down, to: GROUP_TRANSPORT });
        out.push(Link { from: GROUP_TRANSPORT, dir: Dir::Down, to: GROUP_QUEUE });
        out.push(Link { from: GROUP_QUEUE, dir: Dir::Up, to: GROUP_TRANSPORT });
    }

    pub(super) fn draw<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, p: Painter) {
        let focus = f.focus.current.filter(|focus| focus.entry == self.entry).map(|key| key.elem);
        for elem in ROW.iter().map(|(key, _)| *key).chain([BACK, HOME]) {
            let Some(frame) = Self::rect(elem) else { continue; };
            let (icon, label, active) = self.presentation(elem);
            let enabled = self.enabled(elem);
            let focused = enabled && focus == Some(elem);
            let ink = if active { theme::JELLYFIN_HEADER_ACTIVE } else { theme::JELLYFIN_CARD_TITLE };
            if focused {
                widgets::CircleButton::new(c"".as_ptr()).frame(frame).icon(icon)
                    .style(widgets::ControlStyle::Custom { fill: theme::JELLYFIN_CARD_TITLE, ink: theme::SURFACE_APP })
                    .focused(true).draw(&Env::inert(), p);
                TextView::new(label, super::PLAYER_TYPE, theme::JELLYFIN_CARD_TITLE)
                    .with_measure(f.measure).h(HAlign::Center).max_lines(1)
                    .draw(p, Rect::new((frame.cx() - 115.0).max(0.0), frame.y + frame.h + 4.0, 230.0, 24.0));
            } else {
                icons::draw(p.alpha(if enabled { 1.0 } else { 0.35 }), icon,
                    Rect::new(frame.cx() - 16.0, frame.cy() - 16.0, 32.0, 32.0), ink);
            }
            if enabled {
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
                extent: BACK_BUTTON.union(HOME_BUTTON), len: 2, elem: ElemKind::Bare });
        }
        if self.queue.len() > 0 {
            out.push(GroupSpec { id: GROUP_QUEUE, kind: GroupKind::Column, seat: Seat::Remembered,
                reachable: AxisMask::VERTICAL, edge: [EdgeRule::Stop; 4], extent: QueuePanel::FRAME,
                len: self.queue.len(), elem: ElemKind::Bare });
        }
    }

    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        if self.queue.contains(*elem) { return Some(GROUP_QUEUE); }
        (self.enabled(*elem) && Self::rect(*elem).is_some())
            .then_some(if matches!(*elem, BACK | HOME) { GROUP_HEADER } else { GROUP_TRANSPORT })
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        match (key.elem, dir) {
            (BACK, Dir::Right) if self.enabled(HOME) => return Step::Move(self.key(HOME)),
            (HOME, Dir::Left) if self.enabled(BACK) => return Step::Move(self.key(BACK)),
            _ => {}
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
            _ => TRANSPORT,
        })
    }
}
