//! The stock television Programs shelves. The data layer owns the recommendations; this view
//! owns only selection, the retained row offsets and presentation.
use super::program_options::{self, Closed, Editor, Mode};
use crate::catalog::ServerId;
use crate::jf::livetv::program_preferences::{self, Image, Options};
use crate::jf::livetv::{
    Error, ProgramCard, ProgramPage, ProgramSection, ProgramShelf, PROGRAM_PAGE_SIZE,
};
use crate::screens::registry::{AppFx, AppLike};
use crate::ui::{
    card_row, fmt,
    icons::Icon,
    label::{HAlign, Label},
    screen::{Activate, Dir, DrawFrame, Hover, Stop},
    theme::{self, size},
    widgets::{self, Art, JellyfinCard},
    Rect,
};
use nj_machine::machine::{Canon, Effects, EntryId, FocusKey, Fx};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;
use std::sync::mpsc::{self, Receiver, TryRecvError};

const FIRST: u32 = crate::ui::dispatch::STRIP_BASE - 8192;
const SLOTS: u32 = 64;
const HEADER_FIRST: u32 = FIRST - 8;
const LIST_FIRST: u32 = FIRST + 512;
const LIST_PREVIOUS: u32 = FIRST + 1024;
const LIST_NEXT: u32 = FIRST + 1025;
const LIST_RETRY: u32 = FIRST + 1026;
const LIST_SORT: u32 = FIRST + 1027;
const LIST_FILTER: u32 = FIRST + 1028;
const LIST_VIEW: u32 = FIRST + 1029;
const LIST_TOP: f32 = 352.0;
pub(super) const CLIP: Rect = Rect::new(0.0, 117.0, 1920.0, 963.0);
const TOP: f32 = 213.0;
const LEFT: f32 = 76.0;

struct Shelf {
    section: ProgramSection,
    cards: Vec<ProgramCard>,
    read_unix_s: i64,
    failed: bool,
}

struct Listing {
    section: ProgramSection,
    page: Option<ProgramPage>,
    requested: usize,
    receipt: Option<Receiver<Result<ProgramPage, Error>>>,
    failed: bool,
    top: usize,
    previous_starts: Vec<usize>,
    options: Options,
    editor: Option<Editor>,
    return_toolbar: Option<u32>,
}

pub(super) struct Programs {
    shelves: Vec<Shelf>,
    top: usize,
    left: [usize; 6],
    listing: Option<Listing>,
    pending: Option<u32>,
}

fn columns(section: ProgramSection) -> usize {
    if section == ProgramSection::Movies {
        6
    } else {
        4
    }
}

fn listing_columns(listing: &Listing) -> usize {
    match listing.options.view.image {
        Image::List => 1,
        Image::Banner => 3,
        Image::Disc => 6,
        Image::Logo | Image::Thumb => 4,
        Image::Primary => columns(listing.section),
    }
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
            listing: None,
            pending: None,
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

    pub(super) fn listing_label(&self) -> Option<&'static str> {
        self.listing.as_ref().map(|listing| label(listing.section))
    }

    fn heading(&self, elem: u32) -> Option<usize> {
        if self.listing.is_some() {
            return None;
        }
        let index = elem.checked_sub(HEADER_FIRST)? as usize;
        (index < self.shelves.len()).then_some(index)
    }

    fn list_index(&self, elem: u32) -> Option<usize> {
        let index = elem.checked_sub(LIST_FIRST)? as usize;
        let cards = &self.listing.as_ref()?.page.as_ref()?.cards;
        (index < cards.len()).then_some(index)
    }

    fn list_actions(&self) -> Vec<u32> {
        let Some(listing) = &self.listing else {
            return Vec::new();
        };
        if listing.receipt.is_some() {
            return listing.return_toolbar.into_iter().collect();
        }
        let mut actions = Vec::new();
        if listing.failed {
            actions.push(LIST_RETRY);
        }
        if let Some(page) = &listing.page {
            if page.start > 0 {
                actions.push(LIST_PREVIOUS);
            }
            if page.received > 0 && page.start.saturating_add(page.received) < page.total {
                actions.push(LIST_NEXT);
            }
        }
        actions.extend([LIST_SORT, LIST_FILTER, LIST_VIEW]);
        actions
    }

    pub(super) fn editor_title(&self) -> Option<&'static str> {
        self.listing.as_ref()?.editor.as_ref().map(Editor::title)
    }

    pub(super) fn contains(&self, elem: u32) -> bool {
        if let Some(editor) = self
            .listing
            .as_ref()
            .and_then(|listing| listing.editor.as_ref())
        {
            return editor.contains(elem);
        }
        if self.listing.is_some() {
            return self.list_index(elem).is_some() || self.list_actions().contains(&elem);
        }
        self.heading(elem).is_some() || self.position(elem).is_some()
    }

    fn request_page<H: AppLike>(
        &mut self,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        start: usize,
        fx: &mut Effects<'_, H>,
    ) {
        let Some(listing) = self.listing.as_mut() else {
            return;
        };
        if listing.receipt.is_some() {
            return;
        }
        listing.requested = start;
        listing.failed = false;
        let Some(binding) = binding else {
            listing.failed = true;
            fx.invalidate(Provenance::Input);
            return;
        };
        let (reply, receipt) = mpsc::channel();
        listing.receipt = Some(receipt);
        fx.push(Fx::App(AppFx::LiveProgramPage {
            sid,
            binding,
            section: listing.section,
            start,
            options: listing.options,
            reply,
        }));
        fx.invalidate(Provenance::Input);
    }

    pub(super) fn activate<H: AppLike>(
        &mut self,
        elem: u32,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        fx: &mut Effects<'_, H>,
    ) -> bool {
        if let Some(editor) = self
            .listing
            .as_mut()
            .and_then(|listing| listing.editor.as_mut())
        {
            self.pending = editor.activate(elem);
            fx.invalidate(Provenance::Input);
            return true;
        }
        if let Some(index) = self.heading(elem) {
            self.listing = Some(Listing {
                section: self.shelves[index].section,
                page: None,
                requested: 0,
                receipt: None,
                failed: false,
                top: 0,
                previous_starts: Vec::new(),
                options: program_preferences::current(sid, binding, self.shelves[index].section),
                editor: None,
                return_toolbar: None,
            });
            self.pending = None;
            self.request_page(sid, binding, 0, fx);
            return true;
        }
        if !self.list_actions().contains(&elem) {
            return false;
        }
        if self
            .listing
            .as_ref()
            .is_some_and(|listing| listing.receipt.is_some())
        {
            return true;
        }
        if let Some(mode) = match elem {
            LIST_SORT => Some(Mode::Sort),
            LIST_FILTER => Some(Mode::Filters),
            LIST_VIEW => Some(Mode::View),
            _ => None,
        } {
            let listing = self.listing.as_mut().expect("available list action");
            listing.editor = Some(Editor::new(mode, listing.options));
            self.pending = listing.editor.as_ref().and_then(Editor::first);
            listing.return_toolbar = Some(elem);
            fx.invalidate(Provenance::Input);
            return true;
        }
        let listing = self.listing.as_ref().expect("available list action");
        let start = match elem {
            LIST_PREVIOUS => listing.previous_starts.last().copied().unwrap_or_else(|| {
                listing
                    .page
                    .as_ref()
                    .map_or(0, |page| page.start.saturating_sub(PROGRAM_PAGE_SIZE))
            }),
            LIST_NEXT => listing
                .page
                .as_ref()
                .map_or(0, |page| page.start.saturating_add(page.received)),
            _ => listing.requested,
        };
        self.request_page(sid, binding, start, fx);
        true
    }

    pub(super) fn back_editor<H: AppLike>(
        &mut self,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        fx: &mut Effects<'_, H>,
    ) -> bool {
        let Some(listing) = self.listing.as_mut() else {
            return false;
        };
        let Some(editor) = listing.editor.as_mut() else {
            return false;
        };
        match editor.back(sid, binding, listing.section, fx) {
            Closed::Stay(key) => {
                self.pending = key;
            }
            Closed::Done(options) => {
                listing.options = options;
                listing.editor = None;
                self.pending = listing.return_toolbar.take();
            }
        }
        fx.invalidate(Provenance::Input);
        true
    }

    pub(super) fn poll<H: AppLike>(
        &mut self,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        fx: &mut Effects<'_, H>,
    ) {
        let Some(listing) = self.listing.as_mut() else {
            return;
        };
        if let Some(options) = listing.editor.as_mut().and_then(|editor| editor.poll(fx)) {
            listing.editor = None;
            listing.options = options;
            listing.page = None;
            listing.top = 0;
            listing.previous_starts.clear();
            self.pending = listing.return_toolbar;
            self.request_page(sid, binding, 0, fx);
            return;
        }
        let Some(receipt) = &listing.receipt else {
            return;
        };
        let result = match receipt.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(Error::Failed),
        };
        listing.receipt = None;
        match result {
            Ok(page) if page.section == listing.section && page.start == listing.requested => {
                if let Some(previous) = listing.page.as_ref() {
                    if page.start > previous.start {
                        listing.previous_starts.push(previous.start);
                    } else if page.start < previous.start {
                        listing.previous_starts.retain(|start| *start < page.start);
                    }
                }
                listing.page = Some(page);
                listing.top = 0;
                listing.failed = false;
                self.pending = listing.return_toolbar.take().or_else(|| self.first());
            }
            _ => listing.failed = true,
        }
        fx.invalidate(Provenance::Input);
    }

    pub(super) fn pending(&self) -> Option<u32> {
        self.pending
    }
    pub(super) fn acknowledge(&mut self, elem: u32) {
        if self.pending == Some(elem) {
            self.pending = None;
        }
    }

    pub(super) fn close(&mut self) -> Option<u32> {
        let listing = self.listing.take()?;
        self.pending = None;
        self.shelves
            .iter()
            .position(|shelf| shelf.section == listing.section)
            .map(|index| HEADER_FIRST + index as u32)
    }

    fn elem(shelf: usize, index: usize) -> u32 {
        FIRST + shelf as u32 * SLOTS + index as u32
    }

    pub(super) fn position(&self, elem: u32) -> Option<(usize, usize)> {
        if self.listing.is_some() {
            return None;
        }
        let key = elem.checked_sub(FIRST)?;
        let (shelf, index) = ((key / SLOTS) as usize, (key % SLOTS) as usize);
        (index < self.shelves.get(shelf)?.cards.len()).then_some((shelf, index))
    }

    pub(super) fn pick(&self, elem: u32) -> Option<(&ProgramCard, i64)> {
        if let Some(index) = self.list_index(elem) {
            let page = self.listing.as_ref()?.page.as_ref()?;
            return Some((&page.cards[index], page.read_unix_s));
        }
        let (shelf, index) = self.position(elem)?;
        let shelf = &self.shelves[shelf];
        Some((&shelf.cards[index], shelf.read_unix_s))
    }

    pub(super) fn failed(&self) -> bool {
        self.shelves.iter().any(|shelf| shelf.failed)
    }

    pub(super) fn count(&self) -> usize {
        if let Some(listing) = &self.listing {
            if let Some(editor) = listing.editor.as_ref() {
                return editor.count();
            }
            return listing.page.as_ref().map_or(0, |page| page.cards.len())
                + self.list_actions().len();
        }
        self.shelves.len()
            + self
                .shelves
                .iter()
                .map(|shelf| shelf.cards.len())
                .sum::<usize>()
    }
    pub(super) fn first(&self) -> Option<u32> {
        if let Some(listing) = &self.listing {
            if let Some(editor) = listing.editor.as_ref() {
                return editor.first();
            }
            if listing
                .page
                .as_ref()
                .is_some_and(|page| !page.cards.is_empty())
            {
                return Some(LIST_FIRST);
            }
            return self.list_actions().first().copied();
        }
        self.shelves
            .iter()
            .position(|shelf| !shelf.cards.is_empty())
            .map(|shelf| Self::elem(shelf, 0))
            .or(Some(HEADER_FIRST))
    }

    pub(super) fn find(&self, origin: u32, id: &str) -> Option<u32> {
        if let Some(listing) = &self.listing {
            return listing
                .page
                .as_ref()?
                .cards
                .iter()
                .position(|card| card.programme.id == id)
                .map(|index| LIST_FIRST + index as u32);
        }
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

    pub(super) fn probe(&self, elem: u32) -> String {
        if let Some(listing) = &self.listing {
            if let Some(editor) = listing.editor.as_ref() {
                return format!(
                    " view=programs category={:?}{}",
                    listing.section,
                    editor.probe(elem)
                );
            }
            return format!(
                " view=programs category={:?} index={} start={} total={} sort={:?} descending={} image={:?} show_title={}",
                listing.section,
                self.list_index(elem).map_or(-1, |i| i as i64),
                listing.page.as_ref().map_or(-1, |page| page.start as i64),
                listing.page.as_ref().map_or(0, |page| page.total),listing.options.sort.by,u8::from(listing.options.sort.descending),listing.options.view.image,u8::from(listing.options.view.show_title)
            );
        }
        if let Some(shelf) = self.heading(elem) {
            return format!(" view=programs shelf={shelf} col=-1");
        }
        self.position(elem).map_or_else(
            || " view=programs shelf=-1 col=-1".into(),
            |(shelf, index)| format!(" view=programs shelf={shelf} col={index}"),
        )
    }

    pub(super) fn neighbour(&self, elem: u32, dir: Dir) -> Option<u32> {
        if let Some(listing) = &self.listing {
            if let Some(editor) = listing.editor.as_ref() {
                return editor.neighbour(elem, dir);
            }
            let actions = self.list_actions();
            if let Some(index) = actions.iter().position(|&action| action == elem) {
                return match dir {
                    Dir::Left => index.checked_sub(1).map(|i| actions[i]),
                    Dir::Right => (index + 1 < actions.len()).then(|| actions[index + 1]),
                    Dir::Down => listing
                        .page
                        .as_ref()
                        .filter(|page| !page.cards.is_empty())
                        .map(|_| LIST_FIRST),
                    _ => None,
                };
            }
            let index = self.list_index(elem)?;
            let count = listing.page.as_ref()?.cards.len();
            let columns = listing_columns(listing);
            let next = match dir {
                Dir::Left => (index % columns > 0).then(|| index - 1),
                Dir::Right => {
                    (index % columns + 1 < columns && index + 1 < count).then_some(index + 1)
                }
                Dir::Up => {
                    if index >= columns {
                        Some(index - columns)
                    } else {
                        return actions.first().copied();
                    }
                }
                Dir::Down => (index / columns + 1 < count.div_ceil(columns))
                    .then_some((index + columns).min(count - 1)),
            };
            return next.map(|index| LIST_FIRST + index as u32);
        }
        if let Some(shelf) = self.heading(elem) {
            return match dir {
                Dir::Down => {
                    if self.shelves[shelf].cards.is_empty() {
                        (shelf + 1 < self.shelves.len()).then_some(HEADER_FIRST + shelf as u32 + 1)
                    } else {
                        Some(Self::elem(shelf, 0))
                    }
                }
                Dir::Up => shelf
                    .checked_sub(1)
                    .map(|shelf| HEADER_FIRST + shelf as u32),
                _ => None,
            };
        }
        let (shelf, index) = self.position(elem)?;
        match dir {
            Dir::Left => index.checked_sub(1).map(|index| Self::elem(shelf, index)),
            Dir::Right => (index + 1 < self.shelves[shelf].cards.len())
                .then_some(Self::elem(shelf, index + 1)),
            Dir::Up => Some(HEADER_FIRST + shelf as u32),
            Dir::Down => {
                (shelf + 1 < self.shelves.len()).then_some(HEADER_FIRST + shelf as u32 + 1)
            }
        }
    }

    fn visible(shelf: usize) -> usize {
        columns(ProgramSection::ALL[shelf])
    }

    pub(super) fn focus(&mut self, elem: u32) {
        if self.editor_title().is_some() {
            return;
        }
        if let Some(index) = self.list_index(elem) {
            if let Some(listing) = &mut self.listing {
                let row = index / listing_columns(listing);
                listing.top = if listing.options.view.image == Image::List {
                    listing.top.min(row).max(row.saturating_sub(5))
                } else {
                    row
                };
            }
            return;
        }
        if let Some(shelf) = self.heading(elem) {
            self.top = shelf;
            return;
        }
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
        let shelf = &self.shelves[shelf];
        if shelf.cards.is_empty() {
            return 118.0;
        }
        let base = if shelf.section == ProgramSection::Movies {
            632.0
        } else {
            490.0
        };
        base + if shelf
            .cards
            .iter()
            .any(|card| !card.programme.episode_caption.is_empty())
        {
            31.0
        } else {
            0.0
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
        let (w, h, pitch) = if Self::visible(shelf) == 4 {
            (393.0, 221.0, 451.0)
        } else {
            (241.0, 362.0, 299.0)
        };
        Rect::new(
            LEFT + (index as f32 - left as f32) * pitch,
            self.heading_y_at(shelf, top)
                + 108.0
                + if self.shelves[shelf]
                    .cards
                    .iter()
                    .any(|card| !card.programme.episode_caption.is_empty())
                    && self.shelves[shelf].cards[index]
                        .programme
                        .episode_caption
                        .is_empty()
                {
                    15.0
                } else {
                    0.0
                },
            w,
            h,
        )
    }

    fn list_rect(&self, index: usize, top: usize) -> Rect {
        let listing = self.listing.as_ref().expect("category list");
        let count = listing.page.as_ref().expect("category page").cards.len();
        let columns = listing_columns(listing);
        if listing.options.view.image == Image::List {
            return Rect::new(
                77.0,
                335.0 + (index as f32 - top as f32) * 122.0,
                1760.0,
                108.0,
            );
        }
        let (w, h, pitch, row_pitch) = match listing.options.view.image {
            Image::Banner => (512.5, 94.8, 570.9, 142.4),
            Image::Disc => (241.0, 241.0, 298.9, 399.0),
            _ if columns == 4 => (390.0, 219.0, 448.3, 408.0),
            _ => (241.0, 362.0, 298.9, 515.0),
        };
        let row_pitch =
            if !listing.options.view.show_title || listing.options.view.image == Image::Banner {
                h + 48.0
            } else {
                row_pitch
            };
        let row = index / columns;
        let in_row = (count - row * columns).min(columns);
        let x = LEFT + (columns - in_row) as f32 * pitch * 0.5;
        Rect::new(
            x + (index % columns) as f32 * pitch,
            LIST_TOP + (row as f32 - top as f32) * row_pitch,
            w,
            h,
        )
    }

    pub(super) fn rect(&self, elem: u32, drawn: bool) -> Option<Rect> {
        if let Some(editor) = self
            .listing
            .as_ref()
            .and_then(|listing| listing.editor.as_ref())
        {
            return editor.rect(elem);
        }
        if self.listing.is_some() {
            if let Some(index) = self.list_index(elem) {
                return Some(self.list_rect(
                    index,
                    if drawn {
                        self.listing.as_ref()?.top
                    } else {
                        index / listing_columns(self.listing.as_ref()?)
                    },
                ));
            }
            if self.list_actions().contains(&elem) {
                return Some(match elem {
                    LIST_PREVIOUS => Rect::new(570.0, 208.0, 75.0, 100.0),
                    LIST_NEXT => Rect::new(785.0, 208.0, 65.0, 100.0),
                    LIST_SORT => Rect::new(
                        if self.list_actions().contains(&LIST_NEXT) {
                            850.0
                        } else {
                            790.0
                        },
                        208.0,
                        245.0,
                        100.0,
                    ),
                    LIST_FILTER => Rect::new(
                        if self.list_actions().contains(&LIST_NEXT) {
                            1095.0
                        } else {
                            1035.0
                        },
                        208.0,
                        115.0,
                        100.0,
                    ),
                    LIST_VIEW => Rect::new(
                        if self.list_actions().contains(&LIST_NEXT) {
                            1210.0
                        } else {
                            1150.0
                        },
                        208.0,
                        108.0,
                        100.0,
                    ),
                    _ => Rect::new(1320.0, 208.0, 180.0, 100.0),
                });
            }
            return None;
        }
        if let Some(shelf) = self.heading(elem) {
            return Some(Rect::new(
                63.0,
                self.heading_y_at(shelf, if drawn { self.top } else { shelf }),
                360.0,
                87.0,
            ));
        }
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

    fn draw_listing<H: AppLike>(
        &self,
        entry: EntryId,
        sid: u16,
        now: i64,
        f: &mut DrawFrame<'_, '_, H>,
    ) {
        let Some(listing) = &self.listing else { return };
        let p = f.painter.alpha(f.page_alpha);
        let focused = f
            .focus
            .current
            .filter(|key| key.entry == entry)
            .map(|key| key.elem);
        if let Some(page) = &listing.page {
            let start = if page.received == 0 {
                0
            } else {
                page.start + 1
            };
            let count = msg::music_artist_range(
                &start.to_string(),
                &page.start.saturating_add(page.received).to_string(),
                &page.total.to_string(),
            );
            let count = f.measure.fit_line(&count, 270.0, size::LABEL, false);
            Label::new(count.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_TITLE)
                .h(HAlign::Center)
                .draw(p, Rect::new(650.0, 208.0, 140.0, 100.0));
        }
        for elem in self.list_actions() {
            let Some(rect) = self.rect(elem, true) else {
                continue;
            };
            let ink = if focused == Some(elem) {
                theme::JELLYFIN_HEADER_ACTIVE
            } else {
                theme::JELLYFIN_CARD_TITLE
            };
            if matches!(elem, LIST_SORT | LIST_FILTER | LIST_VIEW) && focused == Some(elem) {
                p.rrect(rect, 5.0, 5.0, theme::JELLYFIN_HEADER_ACTIVE);
            }
            if elem == LIST_SORT {
                let text = msg::jellyfin_livetv_category_sort_value(program_options::sort_label(
                    listing.options.sort.by,
                ));
                let label = f.measure.fit_line(&text, rect.w - 32.0, size::LABEL, true);
                Label::new(
                    label.as_ptr(),
                    size::LABEL,
                    if focused == Some(elem) {
                        theme::TINT_WHITE
                    } else {
                        theme::JELLYFIN_CARD_TITLE
                    },
                )
                .bold()
                .h(HAlign::Left)
                .draw(p, Rect::new(rect.x + 8.0, rect.y, rect.w - 32.0, rect.h));
                crate::ui::icons::draw(
                    p,
                    if listing.options.sort.descending {
                        Icon::SortDescending
                    } else {
                        Icon::SortAscending
                    },
                    Rect::new(rect.x + rect.w - 31.0, rect.cy() - 13.0, 26.0, 26.0),
                    if focused == Some(elem) {
                        theme::TINT_WHITE
                    } else {
                        ink
                    },
                );
            } else if elem == LIST_FILTER {
                let text =
                    f.measure
                        .fit_line(msg::browse_library_filter(), rect.w, size::LABEL, true);
                Label::new(
                    text.as_ptr(),
                    size::LABEL,
                    if focused == Some(elem) {
                        theme::TINT_WHITE
                    } else {
                        ink
                    },
                )
                .bold()
                .h(HAlign::Center)
                .draw(p, rect);
            } else if elem == LIST_VIEW {
                crate::ui::icons::draw(
                    p,
                    Icon::MoreVertical,
                    Rect::new(rect.cx() - 17.0, rect.cy() - 17.0, 34.0, 34.0),
                    if focused == Some(elem) {
                        theme::TINT_WHITE
                    } else {
                        ink
                    },
                );
            } else if elem == LIST_RETRY {
                let text = f
                    .measure
                    .fit_line(msg::settings_retry(), rect.w, size::LABEL, false);
                Label::new(text.as_ptr(), size::LABEL, ink)
                    .h(HAlign::Center)
                    .draw(p, rect);
            } else {
                crate::ui::icons::draw(
                    p,
                    if elem == LIST_PREVIOUS {
                        Icon::ChevronLeft
                    } else {
                        Icon::Chevron
                    },
                    Rect::new(rect.cx() - 19.0, rect.cy() - 19.0, 38.0, 38.0),
                    ink,
                );
            }
            if f.records_stops() {
                f.stop(
                    p,
                    Stop {
                        key: FocusKey { entry, elem },
                        rect,
                        rest_rect: rect,
                        clip: Rect::FULL,
                        hover: Hover::Focus,
                        activate: Activate::Direct,
                    },
                );
            }
        }
        if listing.receipt.is_some() && listing.page.is_none() {
            let text =
                f.measure
                    .fit_line(msg::jellyfin_livetv_loading(), 1200.0, size::LABEL, false);
            Label::new(text.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_CAPTION)
                .draw(p, Rect::new(76.0, 321.0, 1200.0, 70.0));
            return;
        }
        let Some(page) = &listing.page else {
            if listing.failed {
                let error =
                    f.measure
                        .fit_line(msg::jellyfin_livetv_failed(), 1200.0, size::LABEL, false);
                Label::new(error.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_CAPTION)
                    .draw(p, Rect::new(76.0, 321.0, 1200.0, 70.0));
            }
            return;
        };
        let clip = Rect::new(0.0, LIST_TOP - 28.0, 1920.0, 1080.0 - LIST_TOP + 28.0);
        let _scope = f.clip(p, clip);
        let clipped = p.clipped(clip);
        let columns = listing_columns(listing);
        let first = listing.top * columns;
        let rows = match listing.options.view.image {
            Image::List => 7,
            Image::Banner => 6,
            _ => 4,
        };
        for (index, card) in page
            .cards
            .iter()
            .enumerate()
            .skip(first)
            .take(columns * rows)
        {
            let elem = LIST_FIRST + index as u32;
            let rect = self.list_rect(index, listing.top);
            if listing.options.view.image == Image::List {
                let active = focused == Some(elem);
                if active {
                    clipped.rrect(rect, 6.0, 6.0, theme::JELLYFIN_DIALOG_FOCUS);
                }
                let image = Rect::new(rect.x, rect.y, 108.0, 108.0);
                card_row::draw_webos_tile(
                    clipped,
                    Art::Jellyfin {
                        sid,
                        key: &card.artwork,
                        res: (108, 108),
                        title: &card.programme.name,
                        fallback: JellyfinCard::Media {
                            icon: Some(Icon::LibraryLiveTv),
                            watched: false,
                        },
                    },
                    image,
                    false,
                    None,
                );
                let label =
                    f.measure
                        .fit_line(&card.programme.name, rect.w - 142.0, size::LABEL, false);
                Label::new(label.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_TITLE).draw(
                    clipped,
                    Rect::new(rect.x + 128.0, rect.y, rect.w - 142.0, rect.h),
                );
                if f.records_stops() {
                    f.stop(
                        clipped,
                        Stop {
                            key: FocusKey { entry, elem },
                            rect,
                            rest_rect: rect,
                            clip,
                            hover: Hover::Focus,
                            activate: Activate::Press,
                        },
                    );
                }
                continue;
            }
            self.draw_program_card(
                entry,
                sid,
                now,
                page.read_unix_s,
                page.section,
                card,
                elem,
                rect,
                focused,
                clip,
                clipped,
                f,
            );
        }
        if listing.options.view.image != Image::List && !page.cards.is_empty() {
            let last = self.list_rect(page.cards.len() - 1, listing.top);
            let captions =
                if listing.options.view.show_title && listing.options.view.image != Image::Banner {
                    107.0
                } else {
                    0.0
                };
            let y = last.y + last.h + captions + 38.0;
            if y + 40.0 < 1080.0 {
                let start = if page.received == 0 {
                    0
                } else {
                    page.start + 1
                };
                let count = msg::music_artist_range(
                    &start.to_string(),
                    &page.start.saturating_add(page.received).to_string(),
                    &page.total.to_string(),
                );
                let text = f.measure.fit_line(&count, 400.0, size::LABEL, false);
                Label::new(text.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_TITLE)
                    .h(HAlign::Center)
                    .draw(clipped, Rect::new(760.0, y, 400.0, 40.0));
            }
        }
    }

    fn draw_program_card<H: AppLike>(
        &self,
        entry: EntryId,
        sid: u16,
        now: i64,
        read: i64,
        section: ProgramSection,
        card: &ProgramCard,
        elem: u32,
        rect: Rect,
        focused: Option<u32>,
        clip: Rect,
        p: crate::ui::Painter,
        f: &mut DrawFrame<'_, '_, H>,
    ) {
        let art = Art::Jellyfin {
            sid,
            key: &card.artwork,
            res: (rect.w as i32, rect.h as i32),
            title: &card.programme.name,
            fallback: JellyfinCard::Media {
                icon: Some(Icon::LibraryLiveTv),
                watched: false,
            },
        };
        let start = read * 1000 + card.programme.start_ms;
        let end = read * 1000 + card.programme.end_ms;
        let on_now = section == ProgramSection::OnNow;
        let progress = (on_now && start <= now && now < end)
            .then(|| (now - start) as f32 / (end - start).max(1) as f32);
        if self
            .listing
            .as_ref()
            .is_some_and(|listing| matches!(listing.options.view.image, Image::Logo | Image::Disc))
            && !card.artwork.is_empty()
        {
            if focused == Some(elem) {
                p.rrect(rect.inset(-9.0), 9.0, 9.0, theme::JELLYFIN_HEADER_ACTIVE);
            }
            p.rrect(rect, 4.0, 4.0, theme::JELLYFIN_HEADER);
            widgets::draw_contained_art(p, rect, sid, &card.artwork, 4.0);
        } else {
            card_row::draw_webos_tile(p, art, rect, focused == Some(elem), None);
        }
        if let Some(frac) = progress {
            crate::ui::widgets::meter(
                p,
                Rect::new(rect.x, rect.y + rect.h - 8.0, rect.w, 8.0),
                frac,
                theme::JELLYFIN_HEADER_ACTIVE,
                theme::GUIDE_PROGRESS_TRACK,
            );
        }
        if self.listing.as_ref().is_some_and(|listing| {
            !listing.options.view.show_title || listing.options.view.image == Image::Banner
        }) {
            if f.records_stops() {
                f.stop(
                    p,
                    Stop {
                        key: FocusKey { entry, elem },
                        rect,
                        rest_rect: rect,
                        clip,
                        hover: Hover::Focus,
                        activate: Activate::Press,
                    },
                );
            }
            return;
        }
        let time = |ms: i64| {
            fmt::time_of_day(
                ms.div_euclid(1000),
                fmt::local_offset_s(ms.div_euclid(1000)),
            )
        };
        let times = format!("{} - {}", time(start), time(end));
        let caption = if on_now && self.listing.is_none() {
            times
        } else {
            format!(
                "{} {}",
                fmt::date_of_day(start.div_euclid(1000), false),
                time(start)
            )
        };
        card_row::draw_webos_tile_label_lines(
            p,
            rect,
            &card.programme.name,
            [&card.programme.episode_caption, &caption],
            f.measure,
        );
        if f.records_stops() {
            let hit = Rect::new(
                rect.x - 13.0,
                rect.y - 13.0,
                rect.w + 26.0,
                rect.h
                    + if card.programme.episode_caption.is_empty() {
                        107.0
                    } else {
                        142.0
                    },
            );
            f.stop(
                p,
                Stop {
                    key: FocusKey { entry, elem },
                    rect: hit,
                    rest_rect: hit,
                    clip,
                    hover: Hover::Focus,
                    activate: Activate::Press,
                },
            );
        }
    }

    pub(super) fn draw<H: AppLike>(
        &self,
        entry: EntryId,
        sid: u16,
        now_unix_ms: i64,
        f: &mut DrawFrame<'_, '_, H>,
    ) {
        if let Some(editor) = self
            .listing
            .as_ref()
            .and_then(|listing| listing.editor.as_ref())
        {
            editor.draw(entry, f);
            return;
        }
        if self.listing.is_some() {
            self.draw_listing(entry, sid, now_unix_ms, f);
            return;
        }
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
            let elem = HEADER_FIRST + index as u32;
            let ink = if focused == Some(elem) {
                theme::JELLYFIN_HEADER_ACTIVE
            } else {
                theme::JELLYFIN_CARD_TITLE
            };
            Label::new(heading.as_ptr(), size::DISPLAY, ink)
                .h(HAlign::Left)
                .draw(clipped, Rect::new(63.0, y, 1740.0, 72.0));
            let width = f.measure.width(&heading, size::DISPLAY, false);
            crate::ui::icons::draw(
                clipped,
                Icon::Chevron,
                Rect::new(63.0 + width + 9.0, y + 25.0, 24.0, 24.0),
                ink,
            );
            if f.records_stops() {
                let rect = Rect::new(63.0, y, width + 48.0, 87.0);
                f.stop(
                    clipped,
                    Stop {
                        key: FocusKey { entry, elem },
                        rect,
                        rest_rect: rect,
                        clip: CLIP,
                        hover: Hover::Focus,
                        activate: Activate::Direct,
                    },
                );
            }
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
                self.draw_program_card(
                    entry,
                    sid,
                    now_unix_ms,
                    shelf.read_unix_s,
                    shelf.section,
                    card,
                    elem,
                    rect,
                    focused,
                    CLIP,
                    clipped,
                    f,
                );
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
                Self::write_card(c, card);
            }
        }
        c.option(self.listing.as_ref(), |c, listing| {
            c.u32(listing.section as u32)
                .u32(listing.requested as u32)
                .bool(listing.receipt.is_some())
                .bool(listing.failed)
                .u32(listing.top as u32)
                .u32(listing.previous_starts.len() as u32);
            for previous in &listing.previous_starts {
                c.u32(*previous as u32);
            }
            program_options::write_options(c, listing.options);
            c.option(listing.editor.as_ref(), |c, editor| editor.write(c));
            c.option(listing.return_toolbar, |c, elem| {
                c.u32(elem);
            });
            c.option(listing.page.as_ref(), |c, page| {
                c.u32(page.start as u32)
                    .u32(page.received as u32)
                    .u64(page.total as u64)
                    .u64(page.read_unix_s as u64)
                    .u32(page.cards.len() as u32);
                for card in &page.cards {
                    Self::write_card(c, card);
                }
            });
        })
        .option(self.pending, |c, elem| {
            c.u32(elem);
        });
    }

    fn write_card(c: &mut Canon, card: &ProgramCard) {
        c.str(&card.channel_id)
            .str(&card.programme.id)
            .str(&card.programme.name)
            .str(&card.programme.overview)
            .str(&card.programme.episode_caption)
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
        assert_eq!(view.neighbour(elem, Dir::Down), Some(HEADER_FIRST + 1));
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
