//! The stock television Programs shelves. The data layer owns the recommendations; this view
//! owns only selection, the retained row offsets and presentation.
use crate::jf::livetv::{ProgramCard, ProgramSection, ProgramShelf};
use crate::screens::registry::AppLike;
use crate::ui::{
    card_row, fmt,
    icons::Icon,
    label::{HAlign, Label},
    screen::{Activate, Dir, DrawFrame, Hover, Stop},
    theme::{self, size},
    widgets::{Art, JellyfinCard},
    Rect,
};
use nj_machine::machine::{Canon, EntryId, FocusKey};
use nj_platform::i18n::msg;

const FIRST: u32 = crate::ui::dispatch::STRIP_BASE - 8192;
const SLOTS: u32 = 64;
pub(super) const CLIP: Rect = Rect::new(0.0, 117.0, 1920.0, 963.0);
const TOP: f32 = 213.0;
const LEFT: f32 = 76.0;

struct Shelf {
    section: ProgramSection,
    cards: Vec<ProgramCard>,
    read_unix_s: i64,
    failed: bool,
}

pub(super) struct Programs {
    shelves: Vec<Shelf>,
    top: usize,
    left: [usize; 6],
}

fn label(section: ProgramSection) -> &'static str {
    match section {
        ProgramSection::OnNow => msg::jellyfin_livetv_on_now(),
        ProgramSection::Shows => msg::jellyfin_livetv_shows(),
        ProgramSection::Movies => msg::jellyfin_livetv_movies(),
        ProgramSection::Sports => msg::jellyfin_livetv_sports(),
        ProgramSection::Kids => msg::jellyfin_livetv_kids(),
        ProgramSection::News => msg::jellyfin_livetv_news(),
    }
}

impl Programs {
    pub(super) fn new() -> Self {
        Self {
            shelves: ProgramSection::ALL
                .into_iter()
                .map(|section| Shelf {
                    section,
                    cards: Vec::new(),
                    read_unix_s: 0,
                    failed: false,
                })
                .collect(),
            top: 0,
            left: [0; 6],
        }
    }

    pub(super) fn replace(&mut self, data: Vec<ProgramShelf>, read_unix_s: i64) {
        for update in data {
            let Some(index) = self
                .shelves
                .iter()
                .position(|shelf| shelf.section == update.section)
            else {
                continue;
            };
            let shelf = &mut self.shelves[index];
            shelf.failed = update.cards.is_none();
            if let Some(cards) = update.cards {
                shelf.cards = cards;
                shelf.read_unix_s = read_unix_s;
                self.left[index] = self.left[index].min(shelf.cards.len().saturating_sub(1));
            }
        }
        if self
            .shelves
            .get(self.top)
            .is_some_and(|shelf| shelf.cards.is_empty())
        {
            self.top = self
                .first()
                .and_then(|elem| self.position(elem))
                .map_or(0, |(shelf, _)| shelf);
        }
    }

    fn elem(shelf: usize, index: usize) -> u32 {
        FIRST + shelf as u32 * SLOTS + index as u32
    }

    pub(super) fn position(&self, elem: u32) -> Option<(usize, usize)> {
        let key = elem.checked_sub(FIRST)?;
        let (shelf, index) = ((key / SLOTS) as usize, (key % SLOTS) as usize);
        (index < self.shelves.get(shelf)?.cards.len()).then_some((shelf, index))
    }

    pub(super) fn pick(&self, elem: u32) -> Option<(&ProgramCard, i64)> {
        let (shelf, index) = self.position(elem)?;
        let shelf = &self.shelves[shelf];
        Some((&shelf.cards[index], shelf.read_unix_s))
    }

    pub(super) fn failed(&self) -> bool {
        self.shelves.iter().any(|shelf| shelf.failed)
    }

    pub(super) fn count(&self) -> usize {
        self.shelves.iter().map(|shelf| shelf.cards.len()).sum()
    }
    pub(super) fn first(&self) -> Option<u32> {
        self.shelves
            .iter()
            .position(|shelf| !shelf.cards.is_empty())
            .map(|shelf| Self::elem(shelf, 0))
    }

    pub(super) fn find(&self, origin: u32, id: &str) -> Option<u32> {
        let shelf = origin
            .checked_sub(FIRST)
            .map(|key| (key / SLOTS) as usize)?;
        self.shelves
            .get(shelf)?
            .cards
            .iter()
            .position(|card| card.programme.id == id)
            .map(|index| Self::elem(shelf, index))
    }

    pub(super) fn neighbour(&self, elem: u32, dir: Dir) -> Option<u32> {
        let (shelf, index) = self.position(elem)?;
        match dir {
            Dir::Left => index.checked_sub(1).map(|index| Self::elem(shelf, index)),
            Dir::Right => (index + 1 < self.shelves[shelf].cards.len())
                .then_some(Self::elem(shelf, index + 1)),
            Dir::Up => (0..shelf)
                .rev()
                .find(|&shelf| !self.shelves[shelf].cards.is_empty())
                .map(|shelf| Self::elem(shelf, index.min(self.shelves[shelf].cards.len() - 1))),
            Dir::Down => ((shelf + 1)..self.shelves.len())
                .find(|&shelf| !self.shelves[shelf].cards.is_empty())
                .map(|shelf| Self::elem(shelf, index.min(self.shelves[shelf].cards.len() - 1))),
        }
    }

    fn visible(shelf: usize) -> usize {
        if shelf == 0 {
            4
        } else {
            6
        }
    }

    pub(super) fn focus(&mut self, elem: u32) {
        let Some((shelf, index)) = self.position(elem) else {
            return;
        };
        self.top = shelf;
        let visible = Self::visible(shelf);
        self.left[shelf] = self.left[shelf]
            .min(index)
            .max(index.saturating_sub(visible - 1));
    }

    fn section_height(&self, shelf: usize) -> f32 {
        if self.shelves[shelf].cards.is_empty() {
            118.0
        } else if shelf == 0 {
            490.0
        } else {
            610.0
        }
    }

    fn heading_y_at(&self, shelf: usize, top: usize) -> f32 {
        let before = |index: usize| {
            (0..index)
                .map(|shelf| self.section_height(shelf))
                .sum::<f32>()
        };
        TOP + before(shelf) - before(top)
    }

    fn rect_at(&self, shelf: usize, index: usize, top: usize, left: usize) -> Rect {
        let (w, h, pitch) = if shelf == 0 {
            (393.0, 221.0, 451.0)
        } else {
            (241.0, 362.0, 299.0)
        };
        Rect::new(
            LEFT + (index as f32 - left as f32) * pitch,
            self.heading_y_at(shelf, top) + 108.0,
            w,
            h,
        )
    }

    pub(super) fn rect(&self, elem: u32, drawn: bool) -> Option<Rect> {
        let (shelf, index) = self.position(elem)?;
        let top = if drawn { self.top } else { shelf };
        let left = if drawn {
            self.left[shelf]
        } else {
            self.left[shelf]
                .min(index)
                .max(index.saturating_sub(Self::visible(shelf) - 1))
        };
        Some(self.rect_at(shelf, index, top, left))
    }

    pub(super) fn draw<H: AppLike>(
        &self,
        entry: EntryId,
        sid: u16,
        now_unix_ms: i64,
        f: &mut DrawFrame<'_, '_, H>,
    ) {
        let p = f.painter.alpha(f.page_alpha);
        let focused = f
            .focus
            .current
            .filter(|key| key.entry == entry)
            .map(|key| key.elem);
        let _scope = f.clip(p, CLIP);
        let clipped = p.clipped(CLIP);
        for (index, shelf) in self.shelves.iter().enumerate() {
            let y = self.heading_y_at(index, self.top);
            if y + self.section_height(index) < CLIP.y || y > CLIP.y + CLIP.h {
                continue;
            }
            let heading = f
                .measure
                .fit_line(label(shelf.section), 1740.0, size::DISPLAY, false);
            Label::new(heading.as_ptr(), size::DISPLAY, theme::JELLYFIN_CARD_TITLE)
                .h(HAlign::Left)
                .draw(clipped, Rect::new(63.0, y, 1740.0, 72.0));
            if shelf.cards.is_empty() && shelf.failed {
                let error =
                    f.measure
                        .fit_line(msg::jellyfin_livetv_failed(), 1740.0, size::LABEL, false);
                Label::new(error.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_CAPTION)
                    .h(HAlign::Left)
                    .draw(clipped, Rect::new(76.0, y + 66.0, 1740.0, 45.0));
            }
            for (col, card) in shelf
                .cards
                .iter()
                .enumerate()
                .skip(self.left[index])
                .take(Self::visible(index) + 1)
            {
                let rect = self.rect_at(index, col, self.top, self.left[index]);
                let elem = Self::elem(index, col);
                let art = Art::Jellyfin {
                    sid,
                    key: &card.artwork,
                    res: (rect.w as i32, rect.h as i32),
                    title: &card.programme.name,
                    fallback: JellyfinCard::Media {
                        icon: Some(Icon::LibraryTv),
                        watched: false,
                    },
                };
                let start = shelf.read_unix_s * 1000 + card.programme.start_ms;
                let end = shelf.read_unix_s * 1000 + card.programme.end_ms;
                let progress = (index == 0 && start <= now_unix_ms && now_unix_ms < end)
                    .then(|| (now_unix_ms - start) as f32 / (end - start).max(1) as f32);
                card_row::draw_webos_tile(clipped, art, rect, focused == Some(elem), progress);
                let time = |ms: i64| {
                    fmt::time_of_day(
                        ms.div_euclid(1000),
                        fmt::local_offset_s(ms.div_euclid(1000)),
                    )
                };
                let times = format!("{} - {}", time(start), time(end));
                let caption = if index == 0 {
                    times
                } else {
                    format!(
                        "{} {}",
                        fmt::date_of_day(start.div_euclid(1000), false),
                        times
                    )
                };
                card_row::draw_webos_tile_labels(
                    clipped,
                    rect,
                    &card.programme.name,
                    &caption,
                    f.measure,
                );
                if f.records_stops() {
                    let hit =
                        Rect::new(rect.x - 13.0, rect.y - 13.0, rect.w + 26.0, rect.h + 107.0);
                    f.stop(
                        clipped,
                        Stop {
                            key: FocusKey { entry, elem },
                            rect: hit,
                            rest_rect: hit,
                            clip: CLIP,
                            hover: Hover::Focus,
                            activate: Activate::Press,
                        },
                    );
                }
            }
        }
    }

    pub(super) fn write(&self, c: &mut Canon) {
        c.u32(self.top as u32);
        for left in self.left {
            c.u32(left as u32);
        }
        c.u32(self.shelves.len() as u32);
        for shelf in &self.shelves {
            c.u64(shelf.read_unix_s as u64)
                .bool(shelf.failed)
                .u32(shelf.cards.len() as u32);
            for card in &shelf.cards {
                c.str(&card.channel_id)
                    .str(&card.programme.id)
                    .str(&card.programme.name)
                    .str(&card.programme.overview)
                    .str(&card.programme.thumb)
                    .u32(card.programme.genres.len() as u32);
                for genre in &card.programme.genres {
                    c.str(genre);
                }
                c.str(&card.artwork)
                    .u64(card.programme.start_ms as u64)
                    .u64(card.programme.end_ms as u64);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jf::livetv::Programme;

    fn cards(count: usize) -> Vec<ProgramCard> {
        (0..count)
            .map(|id| ProgramCard {
                channel_id: "fixture".into(),
                programme: Programme {
                    id: id.to_string(),
                    ..Default::default()
                },
                artwork: String::new(),
            })
            .collect()
    }

    #[test]
    fn a_programme_selection_scrolls_its_shelf_and_retains_identity_across_a_partial_failure() {
        let mut view = Programs::new();
        view.replace(
            vec![
                ProgramShelf {
                    section: ProgramSection::OnNow,
                    cards: Some(cards(7)),
                },
                ProgramShelf {
                    section: ProgramSection::Movies,
                    cards: Some(cards(1)),
                },
            ],
            100,
        );
        let elem = Programs::elem(0, 5);
        view.focus(elem);
        assert_eq!(view.left[0], 2);
        assert_eq!(view.neighbour(elem, Dir::Down), Some(Programs::elem(2, 0)));
        assert_eq!(view.pick(elem).unwrap().0.programme.id, "5");
        view.replace(
            vec![ProgramShelf {
                section: ProgramSection::OnNow,
                cards: None,
            }],
            200,
        );
        assert!(view.failed());
        assert_eq!(view.pick(elem).unwrap().1, 100);
        assert_eq!(view.find(elem, "5"), Some(elem));
    }
}
