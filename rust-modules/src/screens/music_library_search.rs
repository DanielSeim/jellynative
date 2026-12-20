//! Search state for one mounted music library.

use super::{AppLike, EntryId, FocusKey, GroupId, Icon, PlayerLike, Rect, ServerId,
    album_grid::MusicTile, library_tabs, write_row};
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
const COVER: f32 = 241.0;
const CARD_GAP: f32 = 58.5;
const ROW_PITCH: f32 = 465.5;
const LEFT: f32 = 63.0;
const FIRST_HEADING: f32 = 342.0;
const COVER_INSET: f32 = 13.0;
const HEADING_TO_COVER: f32 = 100.0;
const CAPTION_BAND: f32 = 54.0;
const SCROLLED_HEADING: f32 = 170.0;
const FIELD_RECT: Rect = Rect::new(218.0, 225.0, 1552.0, 66.0);
// NativeShell shares the stock LG webOS library header geometry.
const HEADER: library_tabs::MusicHeader = library_tabs::MusicHeader {
    frame: Rect::new(0.0, 0.0, Rect::FULL.w, 117.0),
    controls: [
        Rect::new(30.0, 22.0, 75.0, 75.0), Rect::new(120.0, 22.0, 75.0, 75.0),
        widgets::TvLibraryChrome::SEARCH_FRAME, widgets::TvLibraryChrome::ACCOUNT_FRAME,
    ],
    clock: widgets::TvLibraryChrome::CLOCK_FRAME,
    icon_size: 38.0,
    clock_size: theme::size::LABEL,
};
const BODY: Rect = Rect::new(0.0, HEADER.frame.h, Rect::FULL.w, Rect::FULL.h - HEADER.frame.h);

fn more_key(kind: SearchKind) -> u32 { FIELD - 1 - kind as u32 }

fn group(kind: SearchKind) -> GroupId { GroupId(FIRST_ROW_GROUP + kind as u32) }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
enum CoverShape {
    #[default]
    Square,
    Portrait,
    Backdrop,
    Banner,
}

impl CoverShape {
    fn for_results(kind: SearchKind, rows: &[music::SearchRow]) -> Self {
        if kind == SearchKind::Songs { return Self::Square; }
        let mut ratios: Vec<_> = rows.iter().filter_map(|row| row.aspect).collect();
        if ratios.is_empty() { return Self::Square; }
        ratios.sort_unstable_by(f64::total_cmp);
        let mid = ratios.len() / 2;
        let median = if ratios.len().is_multiple_of(2) { ratios[mid - 1] / 2.0 + ratios[mid] / 2.0 }
            else { ratios[mid] };
        // The reference chooses a single shape for the entire shelf from the median image.
        let ratio = [(2.0 / 3.0, 0.15, 2.0 / 3.0), (16.0 / 9.0, 0.2, 16.0 / 9.0),
            (1.0, 0.15, 1.0), (4.0 / 3.0, 0.15, 2.0 / 3.0)]
            .into_iter().find(|&(target, tolerance, _)| (median - target).abs() <= tolerance)
            .map_or(median, |(_, _, snapped)| snapped);
        if ratio >= 3.0 { Self::Banner }
        else if ratio >= 1.33 { Self::Backdrop }
        else if ratio > 0.8 { Self::Square }
        else { Self::Portrait }
    }

    fn dimensions(self) -> (f32, f32) {
        match self {
            Self::Square => (COVER, COVER),
            Self::Portrait => (COVER, COVER * 1.5),
            Self::Backdrop => (393.0, 393.0 * 9.0 / 16.0),
            Self::Banner => (580.0, 145.0),
        }
    }

    fn visible(self) -> usize {
        let available = Rect::FULL.w - LEFT - COVER_INSET;
        let width = self.dimensions().0;
        (1.0 + (available - width) / (width + CARD_GAP)).floor() as usize
    }
}

struct Hit {
    key: u32,
    item: music::SearchRow,
}

#[derive(Default)]
struct Results {
    rows: Vec<Hit>,
    next: Option<usize>,
    receipt: Option<Receiver<Option<music::Page<music::SearchRow>>>>,
    failed: bool,
    left: usize,
    shape: CoverShape,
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
    Player,
    SyncPlay,
}

pub(super) struct Search {
    draft: TextBuffer,
    term: String,
    delay: u32,
    editing: bool,
    shelves: [Results; SearchKind::ALL.len()],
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

    pub fn requesting(&mut self, kind: SearchKind, receipt: Receiver<Option<music::Page<music::SearchRow>>>) {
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
                if shelf.rows.is_empty() {
                    shelf.shape = CoverShape::for_results(kind, &page.rows);
                }
                for item in page.rows {
                    if shelf.rows.iter().any(|hit| hit.item.row.id == item.row.id) { continue; }
                    if self.next_key >= super::BAND - 128 {
                        shelf.next = None;
                        break;
                    }
                    let key = self.next_key;
                    self.next_key += 1;
                    if selected == Some(more_key(kind)) && first_new.is_none() {
                        first_new = Some(key);
                    }
                    shelf.rows.push(Hit { key, item });
                }
            } else {
                shelf.failed = true;
            }
            if selected == Some(more_key(kind)) && first_new.is_none() && shelf.next.is_none() {
                first_new = Some(shelf.rows.last().map_or(FIELD, |hit| hit.key));
            }
            shelf.left = shelf.left.min(shelf.count().saturating_sub(shelf.shape.visible()));
            changed = true;
        }
        if changed {
            if let Some(elem) = first_new.or(selected) { self.follow(elem); }
        }
        (changed, first_new)
    }

    pub fn row(&self, kind: SearchKind, key: u32) -> Option<&music::Row> {
        self.shelves[kind as usize].rows.iter().find(|hit| hit.key == key).map(|hit| &hit.item.row)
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

    fn offset(&self, kind: SearchKind) -> f32 {
        self.visible_kinds().take_while(|earlier| (*earlier as u8) < kind as u8).map(|earlier| {
            let shape = self.shelves[earlier as usize].shape;
            let caption_gap = if earlier == SearchKind::Albums || earlier == SearchKind::Songs { 34.0 } else { 0.0 };
            ROW_PITCH + shape.dimensions().1 - COVER + caption_gap
        }).sum()
    }

    fn heading_y(&self, kind: SearchKind) -> f32 {
        let (origin, top) = self.top.map_or((FIRST_HEADING, 0.0), |top| (SCROLLED_HEADING, self.offset(top)));
        origin + self.offset(kind) - top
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
        shelf.left = shelf.left.clamp(index.saturating_sub(shelf.shape.visible() - 1), index);
        let height = shelf.shape.dimensions().1;
        let y = self.heading_y(kind);
        if y < BODY.y || y + HEADING_TO_COVER + height + CAPTION_BAND > Rect::FULL.h {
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
            library_tabs::PLAYER => Some(Command::Player),
            library_tabs::SYNCPLAY => Some(Command::SyncPlay),
            _ => self.identify(elem).map(|(kind, index)| {
                if index == self.shelves[kind as usize].rows.len() { Command::More(kind) }
                else { Command::Hit(kind, elem) }
            }),
        }
    }

    pub fn probe(&self, out: &mut String) {
        use std::fmt::Write as _;
        let [playlists, artists, albums, songs] = self.shelves.each_ref().map(|shelf| shelf.rows.len());
        let _ = write!(out, " results={playlists}/{artists}/{albums}/{songs} keyboard={} searching={}",
            self.editing, self.delay != 0 || self.shelves.iter().any(|shelf| shelf.receipt.is_some()));
    }

    pub fn write(&self, c: &mut Canon) {
        c.str(self.draft.text()).u64(self.draft.caret() as u64).str(&self.term)
            .u32(self.delay).bool(self.editing).u32(self.next_key)
            .u8(self.top.map_or(0, |kind| kind as u8 + 1));
        for shelf in &self.shelves {
            c.u64(shelf.next.map_or(u64::MAX, |position| position as u64))
                .bool(shelf.receipt.is_some()).bool(shelf.failed).u64(shelf.left as u64)
                .u8(shelf.shape as u8).seq(shelf.rows.len());
            for hit in &shelf.rows {
                c.u32(hit.key);
                write_row(c, &hit.item.row);
                c.option(hit.item.aspect, |c, aspect| { c.u64(aspect.to_bits()); });
                c.option(hit.item.year, |c, year| { c.u64(year as u64); });
            }
        }
    }
}

pub(super) struct SearchView<'a> {
    pub entry: EntryId,
    pub search: &'a Search,
    pub actions: library_tabs::HeaderActions,
}

impl SearchView<'_> {
    fn key(&self, elem: u32) -> FocusKey<u32> { FocusKey { entry: self.entry, elem } }

    fn cover(&self, kind: SearchKind, index: usize) -> Rect {
        let shelf = &self.search.shelves[kind as usize];
        let (width, height) = shelf.shape.dimensions();
        Rect::new(LEFT + COVER_INSET + (index as f32 - shelf.left as f32) * (width + CARD_GAP),
            self.search.heading_y(kind) + HEADING_TO_COVER, width, height)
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
        self.actions.draw(f, p, self.entry, focus, HEADER.frame, HEADER.controls[2]);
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
                SearchKind::Playlists => (msg::music_playlists(), Icon::LibraryPlaylists),
                SearchKind::Artists => (msg::music_artists(), Icon::User),
                SearchKind::Albums => (msg::music_albums(), Icon::LibraryMusic),
                SearchKind::Songs => (msg::music_tracks(), Icon::LibraryMusic),
            };
            let frame = Rect::new(LEFT, y, 1100.0, 65.0);
            let size = theme::size::DISPLAY;
            let label = f.measure.fit_line(title, frame.w, size, false);
            Label::new(label.as_ptr(), size, theme::JELLYFIN_CARD_TITLE).draw(p, frame);
            let shelf = &self.search.shelves[kind as usize];
            for index in shelf.left..shelf.count().min(shelf.left + shelf.shape.visible() + 1) {
                if self.cover(kind, index).x >= Rect::FULL.w { break; }
                let elem = self.search.key(kind, index);
                let focused = focus == Some(elem);
                if let Some(hit) = shelf.rows.get(index) {
                    let row = &hit.item.row;
                    let year;
                    let subtitle = match kind {
                        SearchKind::Albums => {
                            year = hit.item.year.map_or_else(String::new, |year| year.to_string());
                            &year
                        }
                        SearchKind::Songs => &row.artist,
                        SearchKind::Artists | SearchKind::Playlists => "",
                    };
                    MusicTile { row, subtitle, icon }.draw(f, p, self.cover(kind, index), sid, true, focused);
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
        let profile_first = self.actions.keys().next().unwrap_or(library_tabs::SEARCH);
        let profile_extent = self.actions.rect(profile_first, HEADER.controls[2], HEADER.controls[3]).unwrap_or(HEADER.controls[2]).union(HEADER.controls[3]);
        let fixed = [
            (library_tabs::NAV, HEADER.controls[0].union(HEADER.controls[1]), 2),
            (library_tabs::PROFILE, profile_extent, self.actions.keys().count()),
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
            elem if self.actions.keys().any(|key| key == elem) => Some(library_tabs::PROFILE),
            _ => self.search.identify(*elem).map(|(kind, _)| group(kind)),
        }
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        let profile: Vec<_> = self.actions.keys().collect();
        if let Some(index) = profile.iter().position(|elem| *elem == key.elem) {
            let next = match dir {
                Dir::Left => index.checked_sub(1),
                Dir::Right => (index + 1 < profile.len()).then_some(index + 1),
                _ => None,
            };
            return next.map_or(Step::Edge, |index| Step::Move(self.key(profile[index])));
        }
        let elem = match (key.elem, dir) {
            (library_tabs::BACK, Dir::Right) => library_tabs::HOME,
            (library_tabs::HOME, Dir::Left) => library_tabs::BACK,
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
        } else if let Some(index) = self.actions.keys().position(|key| key == *elem) {
            (self.actions.rect(*elem, HEADER.controls[2], HEADER.controls[3])?, HEADER.frame, Some(index as u32))
        } else if let Some(index) = library_tabs::HEADER_KEYS[..2].iter().position(|key| key == elem) {
            (HEADER.controls[index], HEADER.frame, Some(index as u32))
        } else {
            let (kind, index) = self.search.identify(*elem)?;
            (self.hit_rect(kind, index), BODY, Some(index as u32))
        };
        Some(Placed { rect, rest_rect: rect, clip, index })
    }

    fn reconcile(&self, want: FocusKey<u32>, cx: &Cx<'_, H>) -> FocusKey<u32> {
        if self.group_of(&want.elem, cx).is_some() { want }
        else if matches!(want.elem, library_tabs::PLAYER | library_tabs::SYNCPLAY) { self.key(library_tabs::SEARCH) }
        else { self.key(FIELD) }
    }

    fn seat(&self, target: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        let elem = match target {
            library_tabs::NAV => library_tabs::BACK,
            library_tabs::PROFILE => self.actions.keys().next().unwrap_or(library_tabs::SEARCH),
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

    fn request(search: &mut Search, kind: SearchKind) -> mpsc::Sender<Option<music::Page<music::SearchRow>>> {
        let (tx, rx) = mpsc::channel();
        search.requesting(kind, rx);
        tx
    }

    fn result(id: i64, aspect: Option<f64>) -> music::SearchRow {
        music::SearchRow { aspect, year: None, row: music::Row {
            id, position: 0, name: format!("Track {id}"), artwork: String::new(), artist: String::new(),
            album: String::new(), duration_ms: 0, disc: None, track: None,
        } }
    }

    fn page(ids: std::ops::Range<i64>, next: Option<usize>) -> Option<music::Page<music::SearchRow>> {
        Some(music::Page { next, total: (ids.end - ids.start) as usize, rows: ids.map(|id| result(id, None)).collect() })
    }

    #[test]
    fn search_shelves_pick_the_median_cover_shape_and_keep_it_when_appending() {
        let kind = SearchKind::Albums;
        assert_eq!(CoverShape::for_results(kind, &[result(1, Some(4.0))]), CoverShape::Banner);
        assert_eq!(CoverShape::for_results(kind, &[result(1, Some(1.7))]), CoverShape::Backdrop);
        assert_eq!(CoverShape::for_results(kind, &[result(1, Some(0.9))]), CoverShape::Square);
        assert_eq!(CoverShape::for_results(kind, &[result(1, Some(4.0 / 3.0))]), CoverShape::Portrait);
        assert_eq!(CoverShape::for_results(SearchKind::Songs, &[result(1, Some(0.68))]), CoverShape::Square);
        let mut search = Search::default();
        let rows = vec![result(1, Some(0.3)), result(2, None), result(3, Some(0.68)), result(4, Some(1.6))];
        request(&mut search, kind).send(Some(music::Page { rows, next: Some(4), total: 9 })).unwrap();
        search.poll(Some(FIELD));
        assert_eq!(search.shelves[kind as usize].shape, CoverShape::Portrait);
        let rows = (5..10).map(|id| result(id, Some(1.7))).collect();
        request(&mut search, kind).send(Some(music::Page { rows, next: None, total: 9 })).unwrap();
        search.poll(Some(FIELD));
        assert_eq!(search.shelves[kind as usize].shape, CoverShape::Portrait);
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
