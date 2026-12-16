//! Search state for one mounted music library.

use super::{AppLike, EntryId, FocusKey, GroupId, Icon, PlayerLike, Rect, ServerId, library_tabs, write_row};
use crate::jf::music::{self, SearchKind};
use crate::ui::label::Label;
use crate::ui::screen::{Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable,
    GroupKind, GroupSpec, Hover, Link, Placed, Seat, Step, Stop};
use crate::ui::text_view::TextView;
use crate::ui::{icons, theme, widgets, Env, Painter, View};
use crate::ui::text_buffer::TextBuffer;
use nj_machine::machine::{Canon, Cx, TextEdit};
use nj_platform::i18n::msg;
use std::sync::mpsc::{Receiver, TryRecvError};

pub(super) const FIELD: u32 = super::BAND - 16;
const RESULT_BASE: u32 = 0x2000_0000;
const DEBOUNCE_US: u32 = 250_000;
const MAX_TERM_BYTES: usize = 512;
const FIELD_GROUP: GroupId = GroupId(0);
const FIRST_ROW_GROUP: u32 = 8;
const VISIBLE: usize = 6;
const COVER: f32 = 241.0;
const PITCH: f32 = 299.5;
const ROW_PITCH: f32 = 465.5;
const LEFT: f32 = 63.0;
const FIRST_HEADING: f32 = 342.0;
const COVER_INSET: f32 = 13.0;
const HEADING_TO_COVER: f32 = 100.0;
const CAPTION_BAND: f32 = 54.0;
const SCROLLED_HEADING: f32 = 170.0;
const FIELD_RECT: Rect = Rect::new(218.0, 225.0, 1552.0, 66.0);
// The TV browser reduces the layout viewport's CSS scale. These frames are the
// measured positions in a 1920 × 1080 screenshot with TV browser classification.
const HEADER: library_tabs::MusicHeader = library_tabs::MusicHeader {
    frame: Rect::new(0.0, 0.0, Rect::FULL.w, 118.0),
    controls: [
        Rect::new(30.0, 24.0, 74.0, 70.0), Rect::new(122.0, 24.0, 72.0, 70.0),
        Rect::new(1603.0, 24.0, 80.0, 70.0), Rect::new(1694.0, 24.0, 82.0, 70.0),
    ],
    clock: Rect::new(1794.0, 24.0, 106.0, 70.0),
    icon_size: 40.0,
    clock_size: theme::size::LABEL,
};
const BODY: Rect = Rect::new(0.0, HEADER.frame.h, Rect::FULL.w, Rect::FULL.h - HEADER.frame.h);

fn more_key(kind: SearchKind) -> u32 { FIELD - 1 - kind as u32 }

fn group(kind: SearchKind) -> GroupId { GroupId(FIRST_ROW_GROUP + kind as u32) }

struct Hit {
    key: u32,
    row: music::Row,
}

#[derive(Default)]
struct Results {
    rows: Vec<Hit>,
    next: Option<usize>,
    receipt: Option<Receiver<Option<music::Page>>>,
    failed: bool,
    left: usize,
}

impl Results {
    fn count(&self) -> usize {
        self.rows.len() + usize::from(self.next.is_some() && (!self.rows.is_empty() || self.failed))
    }
}

pub(super) enum Command {
    Edit,
    Field,
    Hit(SearchKind, u32),
    More(SearchKind),
    Back,
    Home,
    Profile,
}

pub(super) struct Search {
    draft: TextBuffer,
    term: String,
    delay: u32,
    editing: bool,
    shelves: [Results; 3],
    next_key: u32,
    top: Option<SearchKind>,
}

impl Default for Search {
    fn default() -> Self {
        Self { draft: TextBuffer::new(String::new(), 0), term: String::new(), delay: 0,
            editing: false, shelves: Default::default(), next_key: RESULT_BASE, top: None }
    }
}

impl Search {
    pub fn edit(&mut self, edit: &TextEdit) {
        if matches!(edit, TextEdit::Commit(text) if text.len() > MAX_TERM_BYTES) { return; }
        let mut next = self.draft.clone();
        next.edit(edit);
        if next.text().len() > MAX_TERM_BYTES { return; }
        self.draft = next;
        if self.term == self.draft.text().trim() { return; }
        self.term = self.draft.text().trim().to_owned();
        // Retiring receivers immediately prevents a reply to the previous term from entering
        // this publication, even if the worker has already sent it.
        self.shelves = Default::default();
        self.top = None;
        self.delay = if self.term.is_empty() { 0 } else { DEBOUNCE_US };
    }

    pub fn term(&self) -> &str { &self.term }
    pub fn editing(&self) -> bool { self.editing }
    pub fn set_editing(&mut self, editing: bool) { self.editing = editing; }

    pub fn due(&mut self, elapsed_us: u32) -> bool {
        if self.delay == 0 { return false; }
        self.delay = self.delay.saturating_sub(elapsed_us);
        if self.delay != 0 { return false; }
        for shelf in &mut self.shelves { shelf.next = Some(0); }
        true
    }

    pub fn next(&self, kind: SearchKind) -> Option<usize> {
        let shelf = &self.shelves[kind as usize];
        if shelf.receipt.is_some() { None } else { shelf.next }
    }

    pub fn requesting(&mut self, kind: SearchKind, receipt: Receiver<Option<music::Page>>) {
        let shelf = &mut self.shelves[kind as usize];
        shelf.receipt = Some(receipt);
    }

    pub fn first(&self) -> Option<u32> {
        self.visible_kinds().next().map(|kind| self.key(kind, 0))
    }

    pub fn poll(&mut self, selected: Option<u32>) -> (bool, Option<u32>) {
        let mut changed = false;
        let mut first_new = None;
        for (kind, shelf) in SearchKind::ALL.into_iter().zip(&mut self.shelves) {
            let Some(receipt) = &shelf.receipt else { continue; };
            let page = match receipt.try_recv() {
                Ok(page) => page,
                Err(TryRecvError::Disconnected) => None,
                Err(TryRecvError::Empty) => continue,
            };
            shelf.receipt = None;
            if let Some(page) = page {
                shelf.next = page.next;
                shelf.failed = false;
                for row in page.rows {
                    if shelf.rows.iter().any(|hit| hit.row.id == row.id) { continue; }
                    if self.next_key >= super::BAND - 128 {
                        shelf.next = None;
                        break;
                    }
                    let key = self.next_key;
                    self.next_key += 1;
                    if selected == Some(more_key(kind)) && first_new.is_none() {
                        first_new = Some(key);
                    }
                    shelf.rows.push(Hit { key, row });
                }
            } else {
                shelf.failed = true;
            }
            if selected == Some(more_key(kind)) && first_new.is_none() && shelf.next.is_none() {
                first_new = Some(shelf.rows.last().map_or(FIELD, |hit| hit.key));
            }
            shelf.left = shelf.left.min(shelf.count().saturating_sub(VISIBLE));
            changed = true;
        }
        if changed {
            if let Some(elem) = first_new.or(selected) { self.follow(elem); }
        }
        (changed, first_new)
    }

    pub fn row(&self, kind: SearchKind, key: u32) -> Option<&music::Row> {
        self.shelves[kind as usize].rows.iter().find(|hit| hit.key == key).map(|hit| &hit.row)
    }

    pub fn status(&self) -> &'static str {
        if self.term.is_empty() { "" }
        else if self.delay != 0 || self.shelves.iter().any(|shelf| shelf.receipt.is_some()) { msg::music_loading() }
        else if self.shelves.iter().all(|shelf| shelf.rows.is_empty() && shelf.next.is_none()) { msg::music_empty() }
        else { "" }
    }

    fn visible_kinds(&self) -> impl Iterator<Item = SearchKind> + '_ {
        SearchKind::ALL.into_iter().filter(|kind| self.shelves[*kind as usize].count() != 0)
    }

    fn position(&self, kind: SearchKind) -> usize {
        self.visible_kinds().take_while(|earlier| (*earlier as u8) < kind as u8).count()
    }

    fn heading_y(&self, kind: SearchKind) -> f32 {
        let (origin, top) = self.top.map_or((FIRST_HEADING, 0), |top| (SCROLLED_HEADING, self.position(top)));
        origin + (self.position(kind) as f32 - top as f32) * ROW_PITCH
    }

    fn identify(&self, elem: u32) -> Option<(SearchKind, usize)> {
        self.visible_kinds().find_map(|kind| {
            let shelf = &self.shelves[kind as usize];
            if elem == more_key(kind) && shelf.rows.len() < shelf.count() {
                Some((kind, shelf.rows.len()))
            } else {
                shelf.rows.iter().position(|hit| hit.key == elem).map(|index| (kind, index))
            }
        })
    }

    fn key(&self, kind: SearchKind, index: usize) -> u32 {
        self.shelves[kind as usize].rows.get(index).map_or_else(|| more_key(kind), |hit| hit.key)
    }

    pub fn follow(&mut self, elem: u32) {
        if elem == FIELD { self.top = None; }
        let Some((kind, index)) = self.identify(elem) else { return; };
        let shelf = &mut self.shelves[kind as usize];
        shelf.left = shelf.left.clamp(index.saturating_sub(VISIBLE - 1), index);
        let y = self.heading_y(kind);
        if y < BODY.y || y + HEADING_TO_COVER + COVER + CAPTION_BAND > Rect::FULL.h {
            self.top = Some(kind);
        }
    }

    pub fn command(&self, elem: u32) -> Option<Command> {
        match elem {
            FIELD => Some(Command::Edit),
            library_tabs::BACK => Some(Command::Back),
            library_tabs::HOME => Some(Command::Home),
            library_tabs::ACCOUNT => Some(Command::Profile),
            library_tabs::SEARCH => Some(Command::Field),
            _ => self.identify(elem).map(|(kind, index)| {
                if index == self.shelves[kind as usize].rows.len() { Command::More(kind) }
                else { Command::Hit(kind, elem) }
            }),
        }
    }

    pub fn probe(&self, out: &mut String) {
        use std::fmt::Write as _;
        let _ = write!(out, " results={}/{}/{} keyboard={} searching={}",
            self.shelves[0].rows.len(), self.shelves[1].rows.len(), self.shelves[2].rows.len(),
            self.editing, self.delay != 0 || self.shelves.iter().any(|shelf| shelf.receipt.is_some()));
    }

    pub fn write(&self, c: &mut Canon) {
        c.str(self.draft.text()).u64(self.draft.caret() as u64).str(&self.term)
            .u32(self.delay).bool(self.editing).u32(self.next_key)
            .u8(self.top.map_or(0, |kind| kind as u8 + 1));
        for shelf in &self.shelves {
            c.u64(shelf.next.map_or(u64::MAX, |position| position as u64))
                .bool(shelf.receipt.is_some()).bool(shelf.failed).u64(shelf.left as u64).seq(shelf.rows.len());
            for hit in &shelf.rows {
                c.u32(hit.key);
                write_row(c, &hit.row);
            }
        }
    }
}

pub(super) struct SearchView<'a> {
    pub entry: EntryId,
    pub search: &'a Search,
}

impl SearchView<'_> {
    fn key(&self, elem: u32) -> FocusKey<u32> { FocusKey { entry: self.entry, elem } }

    fn cover(&self, kind: SearchKind, index: usize) -> Rect {
        let left = self.search.shelves[kind as usize].left;
        Rect::new(LEFT + COVER_INSET + (index as f32 - left as f32) * PITCH,
            self.search.heading_y(kind) + HEADING_TO_COVER,
            COVER, COVER)
    }

    fn hit_rect(&self, kind: SearchKind, index: usize) -> Rect {
        let card = self.cover(kind, index);
        let shelf = &self.search.shelves[kind as usize];
        if index == shelf.rows.len() { Rect::new(card.x, card.y, card.w, 56.0) }
        else { Rect::new(card.x, card.y, card.w, card.h + CAPTION_BAND) }
    }

    pub fn links(&self, out: &mut Vec<Link>) {
        use library_tabs::{NAV, PROFILE};
        for (from, dir, to) in [
            (NAV, Dir::Right, PROFILE), (PROFILE, Dir::Left, NAV),
            (NAV, Dir::Down, FIELD_GROUP), (PROFILE, Dir::Down, FIELD_GROUP),
            (FIELD_GROUP, Dir::Up, NAV),
        ] {
            out.push(Link { from, dir, to });
        }
        let mut previous = FIELD_GROUP;
        for kind in self.search.visible_kinds() {
            let current = group(kind);
            out.push(Link { from: previous, dir: Dir::Down, to: current });
            out.push(Link { from: current, dir: Dir::Up, to: previous });
            previous = current;
        }
    }

    fn stop<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, p: Painter, elem: u32, rect: Rect) {
        f.stop(p, Stop { key: self.key(elem), rect, rest_rect: rect, clip: BODY,
            hover: Hover::Focus, activate: Activate::Direct });
    }

    fn draw_field<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, p: Painter, focused: bool) {
        let mut text = self.search.draft.text().to_owned();
        if self.search.editing { text.insert(self.search.draft.caret(), '│'); }
        let text = if text.is_empty() { msg::music_search() } else { text.as_str() };
        let edge = if focused { theme::JELLYFIN_HEADER_ACTIVE } else { theme::JELLYFIN_CARD_CAPTION };
        p.rrect(FIELD_RECT, 5.0, 0.0, edge);
        p.rrect(Rect::new(FIELD_RECT.x + 4.0, FIELD_RECT.y + 4.0, FIELD_RECT.w - 8.0,
            FIELD_RECT.h - 8.0), 2.0, 0.0, theme::JELLYFIN_SEARCH_FIELD);
        let icon = Rect::new(FIELD_RECT.x - 62.0, FIELD_RECT.cy() - 20.0, 40.0, 40.0);
        icons::draw(p, Icon::Search, icon, theme::JELLYFIN_CARD_CAPTION);
        let frame = Rect::new(FIELD_RECT.x + 10.0, FIELD_RECT.y, FIELD_RECT.w - 20.0, FIELD_RECT.h);
        let size = theme::size::BODY;
        let label = f.measure.fit_line(text, frame.w, size, false);
        Label::new(label.as_ptr(), size, theme::JELLYFIN_CARD_TITLE).draw(p, frame);
        self.stop(f, p, FIELD, FIELD_RECT);
    }

    pub fn draw<H: PlayerLike>(&self, f: &mut DrawFrame<'_, '_, H>, p: Painter, sid: ServerId, bound: bool) {
        let focus = f.focus.current.filter(|focus| focus.entry == self.entry).map(|key| key.elem);
        widgets::draw_tv_page_header(p, f.measure, HEADER.frame, msg::browse_chrome_search(),
            Rect::new(218.0, 0.0, 720.0, HEADER.frame.h), theme::size::HEADLINE);
        HEADER.draw(f, p, self.entry, focus, H::music_chrome(f.cx));
        if !bound { return; }
        let _scope = f.clip(p, BODY);
        let p = p.clipped(BODY);
        if self.search.top.is_none() { self.draw_field(f, p, focus == Some(FIELD)); }
        if self.search.visible_kinds().next().is_none() {
            TextView::new(self.search.status(), theme::size::CAPTION, theme::JELLYFIN_CARD_TITLE)
                .with_measure(f.measure).max_lines(1).draw(p, Rect::new(LEFT, FIRST_HEADING, 1100.0, 48.0));
        }
        for kind in self.search.visible_kinds() {
            let y = self.search.heading_y(kind);
            if y < BODY.y || y > Rect::FULL.h { continue; }
            let (title, icon) = match kind {
                SearchKind::Artists => (msg::music_artists(), Icon::User),
                SearchKind::Albums => (msg::music_albums(), Icon::LibraryMusic),
                SearchKind::Songs => (msg::music_tracks(), Icon::LibraryMusic),
            };
            let frame = Rect::new(LEFT, y, 1100.0, 65.0);
            let size = theme::size::DISPLAY;
            let label = f.measure.fit_line(title, frame.w, size, false);
            Label::new(label.as_ptr(), size, theme::JELLYFIN_CARD_TITLE).draw(p, frame);
            let shelf = &self.search.shelves[kind as usize];
            for index in shelf.left..shelf.count().min(shelf.left + VISIBLE) {
                let elem = self.search.key(kind, index);
                let focused = focus == Some(elem);
                if let Some(hit) = shelf.rows.get(index) {
                    super::album_grid::draw_music_tile_with_icon(f, p, self.cover(kind, index), sid,
                        &hit.row, true, focused, icon);
                } else {
                    let label = if shelf.receipt.is_some() { msg::music_loading() }
                        else if shelf.failed { msg::music_retry() } else { msg::music_load_more() };
                    if let Ok(label) = std::ffi::CString::new(label) {
                        widgets::Button::new(label.as_ptr(), theme::size::JELLYFIN_CARD_TITLE, self.hit_rect(kind, index))
                            .style(widgets::ControlStyle::Keyline).focused(focused).draw(&Env::inert(), p);
                    }
                }
                self.stop(f, p, elem, self.hit_rect(kind, index));
            }
        }
    }
}

impl<H: AppLike> Focusable<H> for SearchView<'_> {
    fn groups(&self, _: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        let fixed = [
            (library_tabs::NAV, HEADER.controls[0].union(HEADER.controls[1]), 2),
            (library_tabs::PROFILE, HEADER.controls[2].union(HEADER.controls[3]), 2),
            (FIELD_GROUP, FIELD_RECT, 1),
        ];
        let shelves = self.search.visible_kinds().map(|kind| {
            let shelf = &self.search.shelves[kind as usize];
            (group(kind), self.hit_rect(kind, shelf.left), shelf.count())
        });
        out.extend(fixed.into_iter().chain(shelves).map(|(id, extent, len)| GroupSpec {
            id, extent, len, kind: GroupKind::Row { wrap: false }, seat: Seat::RememberedFirst,
            reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4], elem: ElemKind::Bare,
        }));
    }

    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        match *elem {
            FIELD => Some(FIELD_GROUP),
            library_tabs::BACK | library_tabs::HOME => Some(library_tabs::NAV),
            library_tabs::SEARCH | library_tabs::ACCOUNT => Some(library_tabs::PROFILE),
            _ => self.search.identify(*elem).map(|(kind, _)| group(kind)),
        }
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        let elem = match (key.elem, dir) {
            (library_tabs::BACK, Dir::Right) => library_tabs::HOME,
            (library_tabs::HOME, Dir::Left) => library_tabs::BACK,
            (library_tabs::SEARCH, Dir::Right) => library_tabs::ACCOUNT,
            (library_tabs::ACCOUNT, Dir::Left) => library_tabs::SEARCH,
            (elem, _) => {
                let Some((kind, index)) = self.search.identify(elem) else { return Step::Edge; };
                let index = match dir {
                    Dir::Left if index > 0 => index - 1,
                    Dir::Right if index + 1 < self.search.shelves[kind as usize].count() => index + 1,
                    _ => return Step::Edge,
                };
                self.search.key(kind, index)
            }
        };
        Step::Move(self.key(elem))
    }

    fn place(&self, elem: &u32, _: &Cx<'_, H>, _: At) -> Option<Placed> {
        let (rect, clip, index) = if *elem == FIELD {
            (FIELD_RECT, BODY, None)
        } else if let Some(index) = library_tabs::HEADER_KEYS.iter().position(|key| key == elem) {
            (HEADER.controls[index], HEADER.frame, Some((index % 2) as u32))
        } else {
            let (kind, index) = self.search.identify(*elem)?;
            (self.hit_rect(kind, index), BODY, Some(index as u32))
        };
        Some(Placed { rect, rest_rect: rect, clip, index })
    }

    fn reconcile(&self, want: FocusKey<u32>, cx: &Cx<'_, H>) -> FocusKey<u32> {
        if self.group_of(&want.elem, cx).is_some() { want } else { self.key(FIELD) }
    }

    fn seat(&self, target: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        let elem = match target {
            library_tabs::NAV => library_tabs::BACK,
            library_tabs::PROFILE => library_tabs::SEARCH,
            _ => self.search.visible_kinds().find(|kind| group(*kind) == target)
                .map_or(FIELD, |kind| self.search.key(kind, self.search.shelves[kind as usize].left)),
        };
        self.key(elem)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn request(search: &mut Search, kind: SearchKind) -> mpsc::Sender<Option<music::Page>> {
        let (tx, rx) = mpsc::channel();
        search.requesting(kind, rx);
        tx
    }

    fn page(ids: std::ops::Range<i64>, next: Option<usize>) -> Option<music::Page> {
        Some(music::Page { next, rows: ids.map(|id| music::Row {
            id, position: 0, name: format!("Track {id}"), artwork: String::new(), artist: String::new(),
            album: String::new(), duration_ms: 0, disc: None, track: None,
        }).collect() })
    }

    #[test]
    fn paging_keeps_the_focused_control_through_retry_and_seats_the_first_new_cover() {
        let kind = SearchKind::Songs;
        let more = more_key(kind);
        let mut search = Search::default();
        search.edit(&TextEdit::Commit("Artist".into()));
        assert!(search.due(DEBOUNCE_US));
        request(&mut search, kind).send(page(1..9, Some(8))).unwrap();
        assert_eq!(search.poll(Some(FIELD)), (true, None));
        search.follow(more);
        assert_eq!(search.shelves[kind as usize].left, 3);

        let tx = request(&mut search, kind);
        assert!(matches!(search.command(more), Some(Command::More(SearchKind::Songs))));
        assert_eq!(search.next(kind), None);
        tx.send(None).unwrap();
        assert_eq!(search.poll(Some(more)), (true, None));
        assert_eq!(search.next(kind), Some(8));

        request(&mut search, kind).send(page(8..11, None)).unwrap();
        let (changed, focus) = search.poll(Some(more));
        assert!(changed);
        assert_eq!(search.row(kind, focus.unwrap()).map(|row| row.id), Some(9));
        assert_eq!(search.shelves[kind as usize].rows.len(), 10);
        assert!(search.command(more).is_none());
    }

    #[test]
    fn a_new_query_clears_the_viewport_and_never_adopts_an_old_result() {
        let mut search = Search::default();
        search.edit(&TextEdit::Commit("F".into()));
        assert!(search.due(DEBOUNCE_US));
        request(&mut search, SearchKind::Artists).send(page(1..2, None)).unwrap();
        request(&mut search, SearchKind::Albums).send(page(2..3, None)).unwrap();
        request(&mut search, SearchKind::Songs).send(page(3..12, Some(9))).unwrap();
        search.poll(Some(FIELD));
        let key = search.key(SearchKind::Songs, 8);
        search.follow(key);
        assert_eq!(search.top, Some(SearchKind::Songs));
        assert_eq!(search.shelves[SearchKind::Songs as usize].left, 3);
        let obsolete = request(&mut search, SearchKind::Songs);
        search.edit(&TextEdit::Commit("oo".into()));
        assert!(obsolete.send(page(12..14, None)).is_err());
        assert!(search.first().is_none());
        assert_eq!(search.top, None);
        assert_eq!(search.shelves[SearchKind::Songs as usize].left, 0);
    }
}
