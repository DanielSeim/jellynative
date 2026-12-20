//! Library-scoped album filters and their focusable dialog.

use super::{AppLike, EntryId, FocusKey, Rect};
use crate::jf::music::{AlbumFacet, AlbumFacets, AlbumQuery};
use crate::ui::label::Label;
use crate::ui::screen::{Activate, Dir, DrawFrame, Hover, Placed, Step, Stop};
use crate::ui::{icons::{self, Icon}, theme, Painter};
use nj_machine::machine::Canon;
use nj_platform::i18n::msg;
use std::sync::mpsc::{Receiver, TryRecvError};

const BASE: u32 = super::BAND - 0x0080_0000;
const STRIDE: u32 = 1 << 20;
const FIRST: u32 = BASE;
const RETRY: u32 = BASE + 5 * STRIDE;
// Jellyfin's 1080p TV filter dialog uses a common wide panel across music categories.
pub(super) const PANEL: Rect = Rect::new(688.0, 117.0, 544.0, 693.0);
const VIEWPORT: Rect = Rect::new(742.0, 154.0, 436.0, 620.0);
const HEADING: f32 = 107.0;
const CHOICE: f32 = 64.0;
const FACETS: [AlbumFacet; 4] = [AlbumFacet::Genre, AlbumFacet::Rating, AlbumFacet::Tag, AlbumFacet::Year];

#[derive(Default)]
pub(super) struct Filters {
    available: Option<(AlbumFacets, u64)>,
    receipt: Option<Receiver<Option<AlbumFacets>>>,
    failed: bool,
    expanded: u8,
}

impl Filters {
    pub fn needs_request(&self) -> bool { self.available.is_none() && self.receipt.is_none() }

    pub fn requesting(&mut self, receipt: Receiver<Option<AlbumFacets>>) {
        self.failed = false;
        self.receipt = Some(receipt);
    }

    pub fn poll(&mut self, query: &AlbumQuery) -> bool {
        let Some(receipt) = &self.receipt else { return false; };
        let available = match receipt.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => return false,
        };
        self.receipt = None;
        self.failed = available.is_none();
        self.available = available.map(|mut facets| {
            facets.include_selected(&query.facets);
            let mut canon = Canon::new();
            facets.write(&mut canon);
            (facets, canon.finish())
        });
        true
    }

    pub fn apply(&mut self, action: Action, query: &mut AlbumQuery) -> bool {
        match action {
            Action::Expand(section) => self.expanded ^= 1 << section,
            Action::Favorites => {
                query.favorites = !query.favorites;
                return true;
            }
            Action::Facet(facet, index) => {
                let values = self.choices(query, facet);
                if let Some(value) = values.get(index).cloned() {
                    query.facets.toggle(facet, &value);
                    return true;
                }
            }
            Action::Retry => {}
        }
        false
    }

    fn choices<'a>(&'a self, query: &'a AlbumQuery, facet: AlbumFacet) -> &'a [String] {
        if let Some((available, _)) = &self.available { return available.values(facet); }
        if self.failed { query.facets.values(facet) } else { &[] }
    }

    pub fn write(&self, canon: &mut Canon) {
        canon.bool(self.available.is_some());
        if let Some((_, digest)) = &self.available { canon.u64(*digest); }
        canon.bool(self.receipt.is_some()).bool(self.failed).u8(self.expanded);
    }
}

pub(super) enum Action { Expand(usize), Favorites, Facet(AlbumFacet, usize), Retry }

pub(super) struct View<'a> {
    pub entry: EntryId,
    pub query: &'a AlbumQuery,
    pub filters: &'a Filters,
}

struct Section {
    id: usize,
    start: usize,
    top: f32,
    choices: usize,
}

impl Section {
    fn key(&self, row: usize) -> u32 { BASE + self.id as u32 * STRIDE + row as u32 }
    fn bounds(&self, row: usize) -> (f32, f32) {
        if row == 0 { (self.top, HEADING) }
        else { (self.top + HEADING + (row - 1) as f32 * CHOICE, CHOICE) }
    }
}

impl View<'_> {
    pub fn contains(elem: u32) -> bool { (BASE..=RETRY).contains(&elem) }
    pub fn first(&self) -> u32 { FIRST }
    fn key(&self, elem: u32) -> FocusKey<u32> { FocusKey { entry: self.entry, elem } }

    fn values(&self, facet: AlbumFacet) -> &[String] {
        self.filters.choices(self.query, facet)
    }

    fn sections(&self) -> impl Iterator<Item = Section> + '_ {
        let mut start = 0;
        let mut top = 0.0;
        (0..5).filter_map(move |id| {
            let count = if id == 0 { 1 } else { self.values(FACETS[id - 1]).len() };
            if count == 0 { return None; }
            let choices = if self.filters.expanded & (1 << id) == 0 { 0 }
                else { count.min(STRIDE as usize - 1) };
            let section = Section { id, start, top, choices };
            start += 1 + choices;
            top += HEADING + choices as f32 * CHOICE;
            Some(section)
        })
    }

    fn end(&self) -> (usize, f32) {
        let section = self.sections().last().expect("general filter heading");
        (section.start + 1 + section.choices, section.top + HEADING + section.choices as f32 * CHOICE)
    }

    pub fn len(&self) -> usize { self.end().0 + usize::from(self.filters.failed) }

    fn row(&self, elem: u32) -> Option<(Section, usize)> {
        let delta = elem.checked_sub(BASE)?;
        let (id, row) = ((delta / STRIDE) as usize, (delta % STRIDE) as usize);
        let section = self.sections().find(|section| section.id == id && row <= section.choices)?;
        Some((section, row))
    }

    pub fn action(&self, elem: u32) -> Option<Action> {
        if elem == RETRY && self.filters.failed { return Some(Action::Retry); }
        let (section, row) = self.row(elem)?;
        Some(match (section.id, row) {
            (id, 0) => Action::Expand(id),
            (0, _) => Action::Favorites,
            (id, row) => Action::Facet(FACETS[id - 1], row - 1),
        })
    }

    fn bounds(&self, elem: u32) -> Option<(usize, f32, f32)> {
        if elem == RETRY && self.filters.failed {
            let (index, top) = self.end();
            return Some((index, top, CHOICE));
        }
        let (section, row) = self.row(elem)?;
        let (top, height) = section.bounds(row);
        Some((section.start + row, top, height))
    }

    fn scroll(&self, elem: u32) -> f32 {
        self.bounds(elem).map_or(0.0, |(_, top, height)| (top + height - VIEWPORT.h).max(0.0))
    }

    fn rect(top: f32, height: f32, scroll: f32) -> Rect {
        Rect::new(VIEWPORT.x, VIEWPORT.y + top - scroll, VIEWPORT.w, height)
    }

    pub fn place(&self, elem: u32) -> Option<Placed> {
        let (index, top, height) = self.bounds(elem)?;
        let rect = Self::rect(top, height, self.scroll(elem));
        Some(Placed { rect, rest_rect: rect, clip: VIEWPORT, index: Some(index as u32) })
    }

    pub fn neighbour(&self, key: FocusKey<u32>, dir: Dir) -> Step<u32> {
        let Some((index, _, _)) = self.bounds(key.elem) else { return Step::Edge; };
        let next = match dir {
            Dir::Up if index > 0 => index - 1,
            Dir::Down if index + 1 < self.len() => index + 1,
            _ => return Step::Edge,
        };
        for section in self.sections() {
            if (section.start..=section.start + section.choices).contains(&next) {
                return Step::Move(self.key(section.key(next - section.start)));
            }
        }
        Step::Move(self.key(RETRY))
    }

    pub fn draw<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, painter: Painter) {
        painter.rrect(PANEL, 4.0, 4.0, theme::SURFACE_APP);
        let _scope = f.clip(painter, VIEWPORT);
        let p = painter.clipped(VIEWPORT);
        let scroll = f.focus.current.filter(|key| key.entry == self.entry)
            .map_or(0.0, |key| self.scroll(key.elem));
        for section in self.sections() {
            let (top, height) = section.bounds(0);
            let rect = Self::rect(top, height, scroll);
            if (rect.y + rect.h) > VIEWPORT.y && rect.y < (VIEWPORT.y + VIEWPORT.h) {
                let heading = match section.id {
                    0 => msg::music_album_filters(),
                    1 => msg::music_genres(),
                    2 => msg::music_album_filter_ratings(),
                    3 => msg::music_album_filter_tags(),
                    _ => msg::music_album_filter_years(),
                };
                let icon = if self.filters.expanded & (1 << section.id) == 0 {
                    Icon::ChevronDown
                } else { Icon::ChevronUp };
                self.draw_row(f, p, section.key(0), rect, heading, Some(icon), None);
            }
            let choice_top = section.top + HEADING;
            let first = ((scroll - choice_top) / CHOICE).floor().max(0.0) as usize;
            let end = (((scroll + VIEWPORT.h - choice_top) / CHOICE).ceil().max(0.0) as usize)
                .min(section.choices);
            for index in first..end {
                let row = index + 1;
                let (top, height) = section.bounds(row);
                let (label, checked) = if section.id == 0 {
                    (msg::browse_favorites_title(), self.query.favorites)
                } else {
                    let facet = FACETS[section.id - 1];
                    let label = &self.values(facet)[index];
                    (label.as_str(), self.query.facets.contains(facet, label))
                };
                self.draw_row(f, p, section.key(row), Self::rect(top, height, scroll), label, None, Some(checked));
            }
        }
        let rect = Self::rect(self.end().1, CHOICE, scroll);
        if self.filters.failed {
            self.draw_row(f, p, RETRY, rect, msg::music_retry(), None, None);
        } else if self.filters.receipt.is_some() {
            let size = theme::size::JELLYFIN_CARD_TITLE;
            let text = f.measure.fit_line(msg::music_loading(), rect.w - 24.0, size, false);
            Label::new(text.as_ptr(), size, theme::JELLYFIN_CARD_TITLE).draw(p, rect.inset(12.0));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, p: Painter, elem: u32, rect: Rect,
        label: &str, icon: Option<Icon>, checked: Option<bool>) {
        let key = self.key(elem);
        let focused = f.focus.current == Some(key);
        let ground = if focused { theme::JELLYFIN_HEADER } else { theme::SURFACE_APP };
        let ink = theme::JELLYFIN_CARD_TITLE;
        if focused { p.rrect(rect.inset(2.0), 4.0, 4.0, ground); }
        if let Some(icon) = icon {
            icons::draw(p, icon, Rect::new(rect.x + rect.w - 51.0, rect.cy() - 14.0, 28.0, 28.0), ink);
            let divider = Rect::new(rect.x, rect.y + rect.h - 8.0, rect.w, 2.0);
            p.rrect(divider, 1.0, 1.0, theme::JELLYFIN_DIALOG_DIVIDER);
        }
        if let Some(checked) = checked {
            let box_frame = Rect::new(rect.x + 14.0, rect.cy() - 13.5, 27.0, 27.0);
            let mark = if checked { theme::JELLYFIN_HEADER_ACTIVE } else { ink };
            p.rrect(box_frame, 2.0, 2.0, mark);
            if checked { icons::draw(p, Icon::Check, box_frame.inset(2.0), ground); }
            else { p.rrect(box_frame.inset(2.0), 1.0, 1.0, ground); }
        }
        let left = if checked.is_some() { 53.0 } else if icon.is_some() { 2.0 } else { 12.0 };
        let label_frame = Rect::new(rect.x + left, rect.y, rect.w - left - 38.0, rect.h);
        let size = if icon.is_some() { theme::size::HEADLINE } else { theme::size::LABEL };
        let text = f.measure.fit_line(label, label_frame.w, size, false);
        Label::new(text.as_ptr(), size, ink).draw(p, label_frame);
        f.stop(p, Stop { key, rect, rest_rect: rect, clip: VIEWPORT, hover: Hover::Focus, activate: Activate::Direct });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn television_filter_headings_and_long_choice_lists_share_the_viewport() {
        let query = AlbumQuery::default();
        let mut filters = Filters::default();
        let (reply, receipt) = std::sync::mpsc::channel();
        filters.requesting(receipt);
        let mut server = AlbumFacets::default();
        for index in 0..20 { server.toggle(AlbumFacet::Genre, &format!("Genre {index:02}")); }
        reply.send(Some(server)).unwrap();
        assert!(filters.poll(&query));
        let genre = BASE + STRIDE;
        let view = View { entry: EntryId(1), query: &query, filters: &filters };
        assert_eq!(view.place(FIRST).unwrap().rect, Rect::new(742.0, 154.0, 436.0, 107.0));
        assert_eq!(view.place(genre).unwrap().rect, Rect::new(742.0, 261.0, 436.0, 107.0));
        assert!(matches!(view.action(genre), Some(Action::Expand(1))));
        filters.expanded |= 1 << 1;
        let view = View { entry: EntryId(1), query: &query, filters: &filters };
        let last = view.place(genre + 20).unwrap();
        assert_eq!(last.rect.y + last.rect.h, VIEWPORT.y + VIEWPORT.h);
        assert_eq!(last.clip, VIEWPORT);
        assert!(matches!(view.action(genre + 20), Some(Action::Facet(AlbumFacet::Genre, 19))));
    }

    #[test]
    fn retired_saved_facets_can_be_removed_even_if_the_server_cannot_supply_them() {
        let mut query = AlbumQuery::default();
        query.facets.toggle(AlbumFacet::Genre, "Retired");
        let mut filters = Filters::default();
        let (reply, receipt) = std::sync::mpsc::channel();
        filters.requesting(receipt);
        let mut server = AlbumFacets::default();
        server.toggle(AlbumFacet::Genre, "Jazz");
        reply.send(Some(server)).unwrap();
        assert!(filters.poll(&query));
        assert_eq!(filters.choices(&query, AlbumFacet::Genre), ["Jazz", "Retired"]);
        assert!(filters.apply(Action::Facet(AlbumFacet::Genre, 1), &mut query));
        assert!(!query.facets.active());

        query.facets.toggle(AlbumFacet::Genre, "Retired");
        let mut filters = Filters::default();
        let (reply, receipt) = std::sync::mpsc::channel();
        filters.requesting(receipt);
        assert!(filters.choices(&query, AlbumFacet::Genre).is_empty());
        reply.send(None).unwrap();
        assert!(filters.poll(&query));
        assert_eq!(filters.choices(&query, AlbumFacet::Genre), ["Retired"]);
        assert!(filters.apply(Action::Facet(AlbumFacet::Genre, 0), &mut query));
        assert!(!query.facets.active());
    }
}
