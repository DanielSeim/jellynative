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

const BASE: u32 = super::BAND - 0x0100_0000;
const STRIDE: u32 = 1 << 20;
const RETRY: u32 = STRIDE - 1;
const GROUP_BASE: u32 = 8;
const VISIBLE: usize = 6;
const SIZE: f32 = 276.0;
const PITCH: f32 = 299.5;
const ROW_HEIGHT: f32 = 443.0;
const CLIP: Rect = Rect::new(0.0, 87.0, 1920.0, 993.0);
const HEADING: Rect = Rect::new(63.0, 142.0, 1100.0, 48.0);
const CARD_Y: f32 = 208.0;

pub(super) type Reply = Receiver<Option<Vec<Suggestion>>>;

struct Card {
    key: u32,
    item: Suggestion,
}

#[derive(Default)]
struct Shelf {
    cards: Vec<Card>,
    next_key: u32,
    attempted: Option<u64>,
    receipt: Option<Reply>,
    published: bool,
    failed: bool,
}

impl Shelf {
    fn count(&self) -> usize { self.cards.len() + usize::from(self.failed) }

    fn replace(&mut self, items: Vec<Suggestion>) {
        let mut cards: Vec<Card> = Vec::with_capacity(items.len());
        for item in items {
            let same_item = |card: &Card| card.item.row.id == item.row.id && card.item.album == item.album;
            if cards.iter().any(same_item) { continue; }
            let key = if let Some(old) = self.cards.iter().find(|card| same_item(card)) {
                old.key
            } else if self.next_key < RETRY {
                let key = self.next_key;
                self.next_key += 1;
                key
            } else { continue; };
            cards.push(Card { key, item });
        }
        self.cards = cards;
        self.published = true;
    }
}

#[derive(Default)]
pub(super) struct Shelves {
    rows: [Shelf; 3],
    left: [usize; 3],
    scroll: usize,
    revision: u64,
}

pub(super) enum Action<'a> { Open(SuggestionShelf, &'a Suggestion), Retry(SuggestionShelf) }

impl Shelves {
    fn revision_for(&self, shelf: SuggestionShelf) -> u64 {
        if shelf == SuggestionShelf::Added { 0 } else { self.revision }
    }

    pub fn needs_request(&self, shelf: SuggestionShelf) -> bool {
        let row = &self.rows[shelf as usize];
        row.receipt.is_none() && row.attempted != Some(self.revision_for(shelf))
    }

    pub fn retry(&mut self, shelf: SuggestionShelf) { self.rows[shelf as usize].attempted = None; }

    pub fn requesting(&mut self, shelf: SuggestionShelf, receipt: Reply) {
        let revision = self.revision_for(shelf);
        let index = shelf as usize;
        let row = &mut self.rows[index];
        row.attempted = Some(revision);
        row.receipt = Some(receipt);
        row.failed = false;
        self.left[index] = self.left[index].min(row.count().saturating_sub(VISIBLE));
    }

    pub fn poll(&mut self, revision: u64) -> bool {
        self.revision = revision;
        let mut changed = false;
        for (index, row) in self.rows.iter_mut().enumerate() {
            let Some(receipt) = &row.receipt else { continue; };
            let result = match receipt.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Disconnected) => None,
                Err(TryRecvError::Empty) => continue,
            };
            row.receipt = None;
            if index != SuggestionShelf::Added as usize && row.attempted != Some(revision) { continue; }
            if let Some(items) = result { row.replace(items); }
            else { row.failed = true; }
            self.left[index] = self.left[index].min(row.count().saturating_sub(VISIBLE));
            changed = true;
        }
        changed
    }

    fn decode(elem: u32) -> Option<(usize, u32)> {
        let key = elem.checked_sub(BASE)?;
        let shelf = (key / STRIDE) as usize;
        (shelf < SuggestionShelf::ALL.len()).then_some((shelf, key % STRIDE))
    }

    fn identify(&self, elem: u32) -> Option<(usize, usize)> {
        let (shelf, key) = Self::decode(elem)?;
        let row = &self.rows[shelf];
        let index = if key == RETRY && row.failed { row.cards.len() }
            else { row.cards.iter().position(|card| card.key == key)? };
        Some((shelf, index))
    }

    pub fn action(&self, elem: u32) -> Option<Action<'_>> {
        let (shelf, index) = self.identify(elem)?;
        let shelf_kind = SuggestionShelf::ALL[shelf];
        Some(self.rows[shelf].cards.get(index).map_or(Action::Retry(shelf_kind),
            |card| Action::Open(shelf_kind, &card.item)))
    }

    fn shown(&self, shelf: usize) -> bool {
        let row = &self.rows[shelf];
        !row.published || row.count() != 0
    }

    fn position(&self, shelf: usize) -> usize {
        (0..shelf).filter(|&previous| self.shown(previous)).count()
    }

    pub fn follow(&mut self, elem: u32) {
        let Some((shelf, index)) = self.identify(elem) else { return; };
        let left = self.left[shelf];
        self.left[shelf] = left.clamp(index.saturating_sub(VISIBLE - 1), index);
        let position = self.position(shelf);
        self.scroll = self.scroll.clamp(position.saturating_sub(1), position);
    }

    pub fn write(&self, c: &mut Canon) {
        for (index, row) in self.rows.iter().enumerate() {
            c.u64(self.left[index] as u64).u32(row.next_key).bool(row.attempted.is_some());
            if let Some(value) = row.attempted { c.u64(value); }
            c.bool(row.receipt.is_some()).bool(row.published).bool(row.failed).seq(row.cards.len());
            for card in &row.cards {
                c.u32(card.key).bool(card.item.album);
                write_row(c, &card.item.row);
            }
        }
        c.u64(self.scroll as u64).u64(self.revision);
    }
}

pub(super) struct Suggestions<'a> {
    pub entry: EntryId,
    pub shelves: &'a Shelves,
}

impl Suggestions<'_> {
    fn group(row: usize) -> GroupId { GroupId(GROUP_BASE + row as u32) }

    fn key(&self, row: usize, col: usize) -> FocusKey<u32> {
        let key = self.shelves.rows[row].cards.get(col).map_or(RETRY, |card| card.key);
        FocusKey { entry: self.entry, elem: BASE + row as u32 * STRIDE + key }
    }

    fn count(&self, row: usize) -> usize {
        self.shelves.rows[row].count()
    }

    pub fn was_card(&self, elem: u32) -> bool {
        Shelves::decode(elem).is_some_and(|(row, _)| self.count(row) != 0)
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
        if col == self.shelves.rows[row].cards.len() {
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
            if offset < 0.0 || frame.y >= CLIP.y + CLIP.h { continue; }
            TextView::new(label, theme::JELLYFIN_SHELF_HEADING_SIZE, theme::JELLYFIN_CARD_TITLE)
                .with_measure(f.measure).max_lines(1).draw(p, frame);
            let shelf = &self.shelves.rows[row];
            let first = self.shelves.left[row];
            for (col, card) in shelf.cards.iter().enumerate().skip(first).take(VISIBLE) {
                let rect = self.card_rect(row, col);
                let key = self.key(row, col);
                super::album_grid::draw_music_tile(f, p, rect, sid, &card.item.row, true, f.focus.current == Some(key));
                self.stop(f, p, row, col);
            }
            let retry = shelf.cards.len();
            if shelf.failed && (first..first + VISIBLE).contains(&retry) {
                let key = self.key(row, retry);
                let rect = self.hit_rect(row, retry);
                if let Ok(label) = std::ffi::CString::new(msg::music_retry()) {
                    crate::ui::widgets::Button::new(label.as_ptr(), theme::size::JELLYFIN_CARD_TITLE, rect)
                        .style(crate::ui::widgets::ControlStyle::Keyline).focused(f.focus.current == Some(key))
                        .draw(&crate::ui::Env::inert(), p);
                }
                self.stop(f, p, row, retry);
            } else if !shelf.published && !shelf.failed {
                TextView::new(msg::music_loading(), theme::size::JELLYFIN_CARD_TITLE, theme::JELLYFIN_CARD_TITLE)
                    .with_measure(f.measure).max_lines(1).draw(p, Rect::new(HEADING.x, CARD_Y + offset, HEADING.w, HEADING.h));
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
        self.shelves.identify(*elem).map(|(row, _)| Self::group(row))
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        let Some((row, col)) = self.shelves.identify(key.elem) else { return Step::Edge; };
        match dir {
            Dir::Left if col != 0 => Step::Move(self.key(row, col - 1)),
            Dir::Right if col + 1 < self.count(row) => Step::Move(self.key(row, col + 1)),
            _ => Step::Edge,
        }
    }

    fn place(&self, elem: &u32, cx: &Cx<'_, H>, _: At) -> Option<Placed> {
        self.group_of(elem, cx)?;
        let (row, col) = self.shelves.identify(*elem)?;
        let rect = self.hit_rect(row, col);
        Some(Placed { rect, rest_rect: rect, clip: CLIP, index: Some(col as u32) })
    }

    fn reconcile(&self, want: FocusKey<u32>, cx: &Cx<'_, H>) -> FocusKey<u32> {
        if self.group_of(&want.elem, cx).is_some() { want }
        else if let Some((row, _)) = Shelves::decode(want.elem).filter(|&(row, _)| self.count(row) != 0) {
            self.key(row, self.shelves.left[row])
        } else { self.key((0..3).find(|&row| self.count(row) > 0).unwrap_or(0), 0) }
    }

    fn seat(&self, group: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        let row = (group.0.saturating_sub(GROUP_BASE) as usize).min(2);
        self.key(row, self.shelves.left[row].min(self.count(row).saturating_sub(1)))
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::jf::music::Row;
    use std::sync::mpsc;

    fn song(id: i64) -> Suggestion {
        Suggestion { album: false, row: Row { id, position: 0, name: String::new(),
            artwork: String::new(), artist: String::new(), album: String::new(),
            duration_ms: 0, disc: None, track: None } }
    }

    fn request(shelves: &mut Shelves) -> mpsc::Sender<Option<Vec<Suggestion>>> {
        let (send, receipt) = mpsc::channel();
        assert!(shelves.needs_request(SuggestionShelf::Recent));
        shelves.requesting(SuggestionShelf::Recent, receipt);
        send
    }

    #[test]
    fn history_refresh_keeps_card_identity_and_previous_rows_on_error() {
        let mut shelves = Shelves::default();
        let key = BASE + STRIDE;
        request(&mut shelves).send(Some(vec![song(41), song(42)])).unwrap();
        assert!(shelves.poll(0));
        assert_eq!(shelves.identify(key), Some((1, 0)));
        assert!(!shelves.poll(1));
        request(&mut shelves).send(Some(vec![song(42), song(41)])).unwrap();
        assert!(shelves.poll(1));
        assert_eq!(shelves.identify(key), Some((1, 1)));

        assert!(!shelves.poll(2));
        request(&mut shelves).send(None).unwrap();
        assert!(shelves.poll(2));
        assert_eq!(shelves.identify(key), Some((1, 1)));
        assert!(matches!(shelves.action(BASE + STRIDE + RETRY), Some(Action::Retry(SuggestionShelf::Recent))));
        assert!(!shelves.needs_request(SuggestionShelf::Recent));

        shelves.retry(SuggestionShelf::Recent);
        let obsolete = request(&mut shelves);
        assert!(!shelves.poll(3));
        obsolete.send(Some(vec![song(99)])).unwrap();
        assert!(!shelves.poll(3));
        assert_eq!(shelves.identify(key), Some((1, 1)));
        request(&mut shelves).send(Some(vec![song(99)])).unwrap();
        assert!(shelves.poll(3));
        assert!(shelves.action(key).is_none());
    }
}
