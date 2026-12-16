//! The three account-scoped Suggestions shelves in a music library.

use super::{AppLike, EntryId, FocusKey, GroupId, Rect, ServerId, write_row};
use crate::jf::music::{Suggestion, SuggestionShelf};
use crate::ui::screen::{Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable,
    GroupKind, GroupSpec, Hover, Link, Placed, Seat, Step, Stop};
use crate::ui::text_view::TextView;
use crate::ui::{theme, Painter, View};
use nj_machine::machine::{Canon, Cx};
use nj_platform::i18n::msg;
use std::sync::mpsc::{Receiver, TryRecvError};

const BASE: u32 = super::BAND - 512;
const STRIDE: u32 = 32;
const GROUP_BASE: u32 = 8;
const VISIBLE: usize = 6;
const SIZE: f32 = 276.0;
const PITCH: f32 = 299.5;
const ROW_HEIGHT: f32 = 443.0;
const CLIP: Rect = Rect::new(0.0, 87.0, 1920.0, 993.0);
const HEADING: Rect = Rect::new(63.0, 142.0, 1100.0, 48.0);
const CARD_Y: f32 = 208.0;

pub(super) type Reply = Receiver<Option<Vec<Suggestion>>>;

#[derive(Default)]
enum Load {
    #[default]
    Idle,
    Loading(Reply),
    Ready(Vec<Suggestion>),
    Failed,
}

#[derive(Default)]
pub(super) struct Shelves {
    loads: [Load; 3],
    left: [usize; 3],
    scroll: usize,
}

pub(super) enum Action<'a> { Open(SuggestionShelf, &'a Suggestion), Retry(SuggestionShelf) }

impl Shelves {
    pub fn needs_request(&self, shelf: SuggestionShelf) -> bool {
        matches!(self.loads[shelf as usize], Load::Idle | Load::Failed)
    }

    pub fn requesting(&mut self, shelf: SuggestionShelf, receipt: Reply) {
        self.loads[shelf as usize] = Load::Loading(receipt);
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        for load in &mut self.loads {
            let Load::Loading(receipt) = load else { continue; };
            *load = match receipt.try_recv() {
                Ok(Some(items)) => Load::Ready(items),
                Ok(None) | Err(TryRecvError::Disconnected) => Load::Failed,
                Err(TryRecvError::Empty) => continue,
            };
            changed = true;
        }
        changed
    }

    fn identify(elem: u32) -> Option<(usize, usize)> {
        let key = elem.checked_sub(BASE)?;
        let shelf = (key / STRIDE) as usize;
        (shelf < SuggestionShelf::ALL.len()).then_some((shelf, (key % STRIDE) as usize))
    }

    pub fn action(&self, elem: u32) -> Option<Action<'_>> {
        let (shelf, index) = Self::identify(elem)?;
        match &self.loads[shelf] {
            Load::Ready(items) => Some(Action::Open(SuggestionShelf::ALL[shelf], items.get(index)?)),
            Load::Failed if index == 0 => Some(Action::Retry(SuggestionShelf::ALL[shelf])),
            _ => None,
        }
    }

    fn shown(&self, shelf: usize) -> bool {
        !matches!(&self.loads[shelf], Load::Ready(items) if items.is_empty())
    }

    fn position(&self, shelf: usize) -> usize {
        (0..shelf).filter(|&previous| self.shown(previous)).count()
    }

    pub fn follow(&mut self, elem: u32) {
        if self.action(elem).is_none() { return; }
        let Some((shelf, index)) = Self::identify(elem) else { return; };
        let left = self.left[shelf];
        self.left[shelf] = left.clamp(index.saturating_sub(VISIBLE - 1), index);
        let position = self.position(shelf);
        self.scroll = self.scroll.clamp(position.saturating_sub(1), position);
    }

    pub fn write(&self, c: &mut Canon) {
        for (index, load) in self.loads.iter().enumerate() {
            c.u64(self.left[index] as u64);
            match load {
                Load::Idle => { c.u8(0); }
                Load::Loading(_) => { c.u8(1); }
                Load::Failed => { c.u8(2); }
                Load::Ready(items) => {
                    c.u8(3).seq(items.len());
                    for item in items { c.bool(item.album); write_row(c, &item.row); }
                }
            }
        }
        c.u64(self.scroll as u64);
    }
}

pub(super) struct Suggestions<'a> {
    pub entry: EntryId,
    pub shelves: &'a Shelves,
}

impl Suggestions<'_> {
    fn group(row: usize) -> GroupId { GroupId(GROUP_BASE + row as u32) }

    fn key(&self, row: usize, col: usize) -> FocusKey<u32> {
        FocusKey { entry: self.entry, elem: BASE + row as u32 * STRIDE + col as u32 }
    }

    fn count(&self, row: usize) -> usize {
        match &self.shelves.loads[row] {
            Load::Ready(items) => items.len(),
            Load::Failed => 1,
            _ => 0,
        }
    }

    pub fn links(&self, out: &mut Vec<Link>, tabs: GroupId, navigation: GroupId) {
        let mut visible = (0..3).filter(|&row| self.count(row) > 0).map(Self::group);
        let Some(mut previous) = visible.next() else { return; };
        out.push(Link { from: tabs, dir: Dir::Down, to: previous });
        out.push(Link { from: navigation, dir: Dir::Down, to: previous });
        out.push(Link { from: previous, dir: Dir::Up, to: tabs });
        for group in visible {
            out.push(Link { from: previous, dir: Dir::Down, to: group });
            out.push(Link { from: group, dir: Dir::Up, to: previous });
            previous = group;
        }
    }

    fn row_offset(&self, row: usize) -> f32 {
        let shown = (0..3).filter(|&index| self.shelves.shown(index)).count();
        let top = self.shelves.scroll.min(shown.saturating_sub(2));
        (self.shelves.position(row) as f32 - top as f32) * ROW_HEIGHT
    }

    fn card_rect(&self, row: usize, col: usize) -> Rect {
        Rect::new(HEADING.x + (col as f32 - self.shelves.left[row] as f32) * PITCH,
            CARD_Y + self.row_offset(row), SIZE, SIZE)
    }

    fn hit_rect(&self, row: usize, col: usize) -> Rect {
        let card = self.card_rect(row, col);
        if matches!(self.shelves.loads[row], Load::Failed) {
            return Rect::new(card.x, card.y, 240.0, 58.0);
        }
        Rect::new(card.x, card.y, card.w, card.h + 63.0)
    }

    pub fn draw<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, painter: Painter, sid: ServerId) {
        let _scope = f.clip(painter, CLIP);
        let p = painter.clipped(CLIP);
        let labels = [msg::music_suggestion_added(), msg::music_suggestion_recent(), msg::music_suggestion_frequent()];
        let heading = |offset| Rect::new(HEADING.x, HEADING.y + offset, HEADING.w, HEADING.h);
        if (0..3).all(|row| !self.shelves.shown(row)) {
            TextView::new(msg::music_empty(), theme::size::JELLYFIN_CARD_TITLE, theme::JELLYFIN_CARD_TITLE)
                .with_measure(f.measure).max_lines(1).draw(p, heading(0.0));
        }
        for (row, label) in labels.into_iter().enumerate() {
            if !self.shelves.shown(row) { continue; }
            let offset = self.row_offset(row);
            let frame = heading(offset);
            if frame.y + ROW_HEIGHT <= CLIP.y || frame.y >= CLIP.y + CLIP.h { continue; }
            TextView::new(label, theme::JELLYFIN_SHELF_HEADING_SIZE, theme::JELLYFIN_CARD_TITLE)
                .with_measure(f.measure).max_lines(1).draw(p, frame);
            match &self.shelves.loads[row] {
                Load::Ready(items) => {
                    let first = self.shelves.left[row];
                    for (col, item) in items.iter().enumerate().skip(first).take(VISIBLE) {
                        let card = self.card_rect(row, col);
                        let key = self.key(row, col);
                        super::album_grid::draw_music_tile(f, p, card, sid, &item.row, true, f.focus.current == Some(key));
                        self.stop(f, p, row, col);
                    }
                }
                Load::Failed => {
                    let key = self.key(row, 0);
                    let rect = self.hit_rect(row, 0);
                    if let Ok(label) = std::ffi::CString::new(msg::music_retry()) {
                        crate::ui::widgets::Button::new(label.as_ptr(), theme::size::JELLYFIN_CARD_TITLE, rect)
                            .style(crate::ui::widgets::ControlStyle::Keyline).focused(f.focus.current == Some(key))
                            .draw(&crate::ui::Env::inert(), p);
                    }
                    self.stop(f, p, row, 0);
                }
                Load::Idle | Load::Loading(_) => {
                    TextView::new(msg::music_loading(), theme::size::JELLYFIN_CARD_TITLE, theme::JELLYFIN_CARD_TITLE)
                        .with_measure(f.measure).max_lines(1).draw(p, Rect::new(HEADING.x, CARD_Y + offset, HEADING.w, HEADING.h));
                }
            }
        }
    }

    fn stop<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, p: Painter, row: usize, col: usize) {
        let rect = self.hit_rect(row, col);
        f.stop(p, Stop { key: self.key(row, col), rect, rest_rect: rect, clip: CLIP,
            hover: Hover::Focus, activate: Activate::Direct });
    }
}

impl<H: AppLike> Focusable<H> for Suggestions<'_> {
    fn groups(&self, _: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        for row in 0..3 {
            let len = self.count(row);
            if len == 0 { continue; }
            out.push(GroupSpec { id: Self::group(row), kind: GroupKind::Row { wrap: false },
                seat: Seat::RememberedFirst, reachable: AxisMask::VERTICAL, edge: [EdgeRule::Stop; 4],
                extent: self.hit_rect(row, self.shelves.left[row]), len, elem: ElemKind::Bare });
        }
    }

    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        let (row, _) = Shelves::identify(*elem)?;
        self.shelves.action(*elem).map(|_| Self::group(row))
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        let Some((row, col)) = Shelves::identify(key.elem) else { return Step::Edge; };
        match dir {
            Dir::Left if col != 0 => Step::Move(self.key(row, col - 1)),
            Dir::Right if col + 1 < self.count(row) => Step::Move(self.key(row, col + 1)),
            _ => Step::Edge,
        }
    }

    fn place(&self, elem: &u32, cx: &Cx<'_, H>, _: At) -> Option<Placed> {
        self.group_of(elem, cx)?;
        let (row, col) = Shelves::identify(*elem)?;
        let rect = self.hit_rect(row, col);
        Some(Placed { rect, rest_rect: rect, clip: CLIP, index: Some(col as u32) })
    }

    fn reconcile(&self, want: FocusKey<u32>, cx: &Cx<'_, H>) -> FocusKey<u32> {
        if self.group_of(&want.elem, cx).is_some() { want }
        else { self.key((0..3).find(|&row| self.count(row) > 0).unwrap_or(0), 0) }
    }

    fn seat(&self, group: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        let row = (group.0.saturating_sub(GROUP_BASE) as usize).min(2);
        self.key(row, self.shelves.left[row].min(self.count(row).saturating_sub(1)))
    }
}
