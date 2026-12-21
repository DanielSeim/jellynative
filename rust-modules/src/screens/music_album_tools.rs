//! The album query's toolbar, A–Z rail and modal choices.

use super::album_filters;
use crate::jf::music::ArtistView;
use super::{AppLike, EntryId, FocusKey, GroupId, Rect};
use crate::jf::music::{AlbumInitial, AlbumQuery, AlbumSort, Category};
use crate::ui::label::{HAlign, Label};
use crate::ui::screen::{Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable,
    GroupKind, GroupSpec, Hover, Placed, Seat, Step, Stop};
use crate::ui::{icons::{self, Icon}, theme, Painter};
use nj_machine::machine::Cx;
use nj_platform::i18n::msg;

pub(super) const TOOLBAR: GroupId = GroupId(3);
pub(super) const RAIL: GroupId = GroupId(4);
pub(super) const PAGER: GroupId = GroupId(7);
const POPUP: GroupId = GroupId(5);
const BASE: u32 = super::BAND - 128;
pub(super) const PREVIOUS_PAGE: u32 = BASE - 7;
pub(super) const NEXT_PAGE: u32 = BASE - 6;
const PREVIOUS_BOTTOM: u32 = BASE - 5;
const NEXT_BOTTOM: u32 = BASE - 4;
const PLAY: u32 = BASE - 3;
const VIEW: u32 = BASE - 2;
const SHUFFLE: u32 = BASE - 1;
const SORT: u32 = BASE;
const FILTER: u32 = BASE + 1;
const FIRST_LETTER: u32 = BASE + 2;
const OPTION: u32 = BASE + 32;
const DISMISS: u32 = BASE + 48;
const PANEL_BACKGROUND: u32 = BASE + 49;
const LETTERS: &[u8; 27] = b"#ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const ALBUM_PLAY_FRAME: Rect = Rect::new(792.0, 218.0, 64.0, 54.0);
const ALBUM_SHUFFLE_FRAME: Rect = Rect::new(883.0, 218.0, 64.0, 54.0);
const ALBUM_VIEW_FRAME: Rect = Rect::new(973.0, 218.0, 64.0, 54.0);
const SORT_FRAME: Rect = Rect::new(1064.0, 218.0, 64.0, 54.0);
const FILTER_FRAME: Rect = Rect::new(1155.0, 218.0, 64.0, 54.0);
const SONG_SHUFFLE_FRAME: Rect = Rect::new(898.0, 218.0, 64.0, 54.0);
const SONG_SORT_FRAME: Rect = Rect::new(989.0, 218.0, 64.0, 54.0);
const SONG_FILTER_FRAME: Rect = Rect::new(1079.0, 218.0, 64.0, 54.0);
const ARTIST_VIEW_FRAME: Rect = Rect::new(929.0, 218.0, 64.0, 54.0);
const ARTIST_FILTER_FRAME: Rect = Rect::new(1019.0, 218.0, 64.0, 54.0);
const ARTIST_RAIL_FRAME: Rect = Rect::new(1861.0, 339.0, 36.0, 729.0);
const ALBUM_COUNT: Rect = Rect::new(665.0, 218.0, 136.0, 54.0);
const ARTIST_COUNT: Rect = Rect::new(783.0, 218.0, 172.0, 54.0);
const MENU_ROW: f32 = 34.0;
const MENU_INSET: f32 = 30.0;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Menu { Sort = 1, Filter = 2, View = 3, SongSort = 4, AlbumView = 5 }

impl Menu {
    pub(super) fn opener(self) -> u32 {
        match self { Self::Sort | Self::View | Self::SongSort => SORT, Self::Filter => FILTER, Self::AlbumView => VIEW }
    }

    fn is_view(self) -> bool { matches!(self, Self::View | Self::AlbumView) }

    fn options(self) -> &'static [AlbumSort] {
        if self == Self::SongSort { &AlbumSort::SONGS } else { &AlbumSort::ALBUMS }
    }

    fn len(self) -> usize {
        if self.is_view() { ArtistView::ALL.len() } else { self.options().len() + 2 }
    }

    fn frame(self) -> Rect {
        match self {
            Self::Sort => Rect::new(795.0, 294.0, 330.0, 492.0),
            Self::SongSort => Rect::new(806.0, 140.0, 308.0, 801.0),
            Self::Filter => album_filters::PANEL,
            Self::View | Self::AlbumView => Rect::new(814.0, 425.0, 292.0, 231.0),
        }
    }

    fn row(self, index: usize) -> Rect {
        let panel = self.frame();
        if self.is_view() { return Rect::new(panel.x, panel.y + index as f32 * 77.0, panel.w, 77.0); }
        if self == Self::SongSort {
            let count = self.options().len();
            let y = if index < count { 257.0 + index as f32 * 42.75 }
                else { 808.0 + (index - count) as f32 * 42.75 };
            return Rect::new(panel.x + 30.0, y, panel.w - 60.0, 42.75);
        }
        let y = match self {
            Self::Sort if index >= AlbumSort::ALBUMS.len() => 683.0 + (index - AlbumSort::ALBUMS.len()) as f32 * MENU_ROW,
            _ => panel.y + 75.0 + index as f32 * MENU_ROW,
        };
        Rect::new(panel.x + MENU_INSET - 10.0, y, panel.w - (MENU_INSET - 10.0) * 2.0, MENU_ROW)
    }
}

pub(super) enum Command { Open(Menu), Close, Query(AlbumQuery, u32), Filter(album_filters::Action), View(ArtistView), WholeLibrary { shuffle: bool }, Page { previous: bool } }

pub(super) struct AlbumTools<'a> {
    pub entry: EntryId,
    pub category: Category,
    pub count: Option<(usize, usize)>,
    pub page_start: usize,
    pub page_size: usize,
    pub bottom_y: Option<f32>,
    pub artist_view: ArtistView,
    pub query: &'a AlbumQuery,
    pub filters: &'a album_filters::Filters,
    pub menu: Option<Menu>,
}

impl AlbumTools<'_> {
    pub(super) fn contains(elem: u32) -> bool { (PREVIOUS_PAGE..=DISMISS).contains(&elem) || album_filters::View::contains(elem) }

    fn albums(&self) -> bool { self.category == Category::Albums }

    fn artist(&self) -> bool { self.category.has_artist_options() }

    fn songs(&self) -> bool { self.category == Category::Tracks }

    fn sort_frame(&self) -> Rect {
        if self.artist() { ARTIST_VIEW_FRAME } else if self.songs() { SONG_SORT_FRAME } else { SORT_FRAME }
    }

    fn filter_frame(&self) -> Rect {
        if self.artist() { ARTIST_FILTER_FRAME } else if self.songs() { SONG_FILTER_FRAME } else { FILTER_FRAME }
    }

    fn rail_frame(&self) -> Rect {
        ARTIST_RAIL_FRAME
    }

    fn has_shuffle(&self) -> bool {
        self.songs() || self.albums()
    }

    fn page_controls(&self) -> bool {
        self.page_size > 0 && self.count.is_some_and(|(_, total)| total > self.page_size)
    }

    pub(super) fn pager_enabled(&self, elem: u32) -> bool {
        if !self.page_controls() { return false; }
        match elem {
            PREVIOUS_PAGE | PREVIOUS_BOTTOM => self.page_start > 0,
            NEXT_PAGE | NEXT_BOTTOM => self.count.is_some_and(|(_, total)| self.page_start.saturating_add(self.page_size)<total),
            _ => false,
        }
    }

    fn pager_rect(&self, elem: u32) -> Option<Rect> {
        if !self.page_controls() { return None; }
        let x = if self.songs() { 794.31 } else if self.albums() { 696.1 } else { 832.9 };
        let bottom_x = if self.songs() { 930.39 } else { 922.9 };
        match elem {
            PREVIOUS_PAGE => Some(Rect::new(x,207.89,75.06,75.08)),
            NEXT_PAGE => Some(Rect::new(x+90.72,207.89,75.06,75.08)),
            PREVIOUS_BOTTOM => Some(Rect::new(bottom_x,self.bottom_y?,75.06,75.08)),
            NEXT_BOTTOM => Some(Rect::new(bottom_x+90.72,self.bottom_y?,75.06,75.08)),
            _ => None,
        }
    }

    fn bottom_controls(&self) -> Vec<u32> {
        [PREVIOUS_BOTTOM, NEXT_BOTTOM].into_iter().filter(|elem| self.pager_enabled(*elem) && self.pager_rect(*elem).is_some()).collect()
    }

    fn toolbar_controls(&self) -> Vec<u32> {
        let mut keys = [PREVIOUS_PAGE, NEXT_PAGE].into_iter().filter(|elem| self.pager_enabled(*elem)).collect::<Vec<_>>();
        if self.albums() { keys.extend([PLAY, SHUFFLE, VIEW, SORT, FILTER]); }
        else if self.has_shuffle() { keys.extend([SHUFFLE, SORT, FILTER]); }
        else { keys.extend([SORT, FILTER]); }
        keys
    }

    fn first_control(&self) -> u32 { self.toolbar_controls()[0] }

    fn filter_view(&self) -> album_filters::View<'_> {
        album_filters::View { entry: self.entry, query: self.query, filters: self.filters }
    }

    fn letter(elem: u32) -> Option<(&'static str, AlbumInitial)> {
        let index = elem.checked_sub(FIRST_LETTER)? as usize;
        let letter = *LETTERS.get(index)?;
        let initial = if letter == b'#' { AlbumInitial::BeforeA } else { AlbumInitial::Letter(char::from(letter)) };
        Some((std::str::from_utf8(&LETTERS[index..index + 1]).expect("ASCII alphabet"), initial))
    }

    fn option(menu: Menu, elem: u32) -> Option<usize> {
        let index = elem.checked_sub(OPTION)? as usize;
        (index < menu.len()).then_some(index)
    }

    fn key(&self, elem: u32) -> FocusKey<u32> { FocusKey { entry: self.entry, elem } }

    pub(super) fn command(&self, elem: u32) -> Option<Command> {
        if let Some(menu) = self.menu {
            if elem == DISMISS { return Some(Command::Close); }
            if menu == Menu::Filter { return self.filter_view().action(elem).map(Command::Filter); }
            let index = Self::option(menu, elem)?;
            if menu.is_view() { return Some(Command::View(ArtistView::ALL[index])); }
            let mut query = self.query.clone();
            match menu {
                Menu::Sort | Menu::SongSort if index >= menu.options().len() =>
                    query.descending = index == menu.options().len() + 1,
                Menu::Sort | Menu::SongSort => query.choose_sort(menu.options()[index]),
                Menu::Filter | Menu::View | Menu::AlbumView => unreachable!("menu handled above"),
            }
            return Some(Command::Query(query, menu.opener()));
        }
        match elem {
            PREVIOUS_PAGE | PREVIOUS_BOTTOM if self.pager_enabled(elem) => Some(Command::Page { previous: true }),
            NEXT_PAGE | NEXT_BOTTOM if self.pager_enabled(elem) => Some(Command::Page { previous: false }),
            PLAY if self.albums() => Some(Command::WholeLibrary { shuffle: false }),
            VIEW if self.albums() => Some(Command::Open(Menu::AlbumView)),
            SHUFFLE if self.has_shuffle() => Some(Command::WholeLibrary { shuffle: true }),
            SORT => Some(Command::Open(if self.artist() { Menu::View } else if self.songs() { Menu::SongSort } else { Menu::Sort })),
            FILTER => Some(Command::Open(Menu::Filter)),
            _ if !self.songs() => {
                let (_, initial) = Self::letter(elem)?;
                let mut query = self.query.clone();
                query.initial = (query.initial != Some(initial)).then_some(initial);
                Some(Command::Query(query, elem))
            }
            _ => None,
        }
    }

    pub(super) fn first_option(&self) -> u32 {
        if self.menu == Some(Menu::Filter) { return self.filter_view().first(); }
        OPTION + match self.menu {
            Some(menu @ (Menu::Sort | Menu::SongSort)) => menu.options().iter().position(|sort| *sort == self.query.sort).unwrap_or(0) as u32,
            Some(Menu::View | Menu::AlbumView) => self.artist_view as u32,
            _ => 0,
        }
    }

    fn placement(&self, elem: u32) -> Option<(GroupId, usize, Rect, Rect)> {
        if let Some(menu) = self.menu {
            if menu == Menu::Filter {
                let placed = self.filter_view().place(elem)?;
                return Some((POPUP, placed.index? as usize, placed.rect, placed.clip));
            }
            let index = Self::option(menu, elem)?;
            let panel = menu.frame();
            return Some((POPUP, index, menu.row(index), panel));
        }
        if let Some(index) = self.bottom_controls().iter().position(|&control| control == elem) {
            return Some((PAGER, index, self.pager_rect(elem)?, Rect::FULL));
        }
        if let Some(index) = self.toolbar_controls().iter().position(|&control| control == elem) {
            let frame = match elem {
                PREVIOUS_PAGE | NEXT_PAGE => self.pager_rect(elem)?,
                PLAY => ALBUM_PLAY_FRAME,
                VIEW => ALBUM_VIEW_FRAME,
                SHUFFLE => if self.albums() { ALBUM_SHUFFLE_FRAME } else { SONG_SHUFFLE_FRAME },
                SORT => self.sort_frame(),
                FILTER => self.filter_frame(),
                _ => unreachable!(),
            };
            let frame = if self.page_controls() && !matches!(elem, PREVIOUS_PAGE | NEXT_PAGE) {
                let x = if self.songs() { match elem { SHUFFLE => 975.75, SORT => 1066.47, _ => 1157.19 } }
                    else if self.albums() { match elem { PLAY => 877.5, SHUFFLE => 968.2, VIEW => 1059.0, SORT => 1149.7, _ => 1240.4 } }
                    else { frame.cx()+90.72-37.53 };
                Rect::new(x,207.89,75.06,75.08)
            } else { frame };
            return Some((TOOLBAR, index, frame, Rect::FULL));
        }
        match elem {
            _ if !self.songs() => {
                Self::letter(elem)?;
                let index = (elem - FIRST_LETTER) as usize;
                let frame = self.rail_frame();
                let pitch = frame.h / LETTERS.len() as f32;
                let rect = Rect::new(frame.x, frame.y + index as f32 * pitch, frame.w, pitch);
                Some((RAIL, index, rect, frame))
            }
            _ => None,
        }
    }

    fn label(&self, index: usize) -> (&'static str, bool) {
        let options = self.menu.unwrap_or(Menu::Sort).options();
        let Some(&sort) = options.get(index) else {
            return if index == options.len() { (msg::music_album_order_ascending(), !self.query.descending) }
                else { (msg::music_album_order_descending(), self.query.descending) };
        };
        let label = match sort {
            AlbumSort::Name => msg::music_album_order_name(),
            AlbumSort::Artist => msg::music_album_order_artist(),
            AlbumSort::CommunityRating => msg::music_album_order_community(),
            AlbumSort::CriticRating => msg::music_album_order_critics(),
            AlbumSort::Added => msg::music_album_order_added(),
            AlbumSort::Released => msg::music_album_order_released(),
            AlbumSort::SongName => msg::music_song_order_track_name(),
            AlbumSort::SongAlbum => msg::music_album(),
            AlbumSort::SongAlbumArtist => msg::music_song_order_album_artist(),
            AlbumSort::SongArtist => msg::music_artist(),
            AlbumSort::SongPlayed => msg::music_song_order_date_played(),
            AlbumSort::SongPlayCount => msg::music_song_order_play_count(),
            AlbumSort::SongReleased => msg::music_album_order_released(),
            AlbumSort::SongRuntime => msg::music_song_order_runtime(),
            AlbumSort::SongRandom | AlbumSort::AlbumRandom => msg::music_song_order_random(),
        };
        (label, self.query.sort == sort)
    }

    pub(super) fn draw<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, painter: Painter) {
        if self.menu.is_some_and(Menu::is_view) { self.draw_view_menu(f, painter); return; }
        let toolbar = Self { menu: None, ..*self };
        if self.albums() {
            toolbar.draw_element(f, painter, PLAY, msg::music_play_all(), false, Some(Icon::Play));
        }
        if self.has_shuffle() {
            toolbar.draw_element(f, painter, SHUFFLE, msg::music_shuffle_library(), false, Some(Icon::Shuffle));
        }
        if self.albums() || self.artist() {
            let view = if self.albums() { VIEW } else { SORT };
            toolbar.draw_element(f, painter, view, msg::music_artist_view(), self.albums(), Some(Icon::MusicGrid));
        }
        if let Some((loaded, total)) = self.count.filter(|_| self.albums() || self.artist() || self.page_controls()) {
            let (start, end) = if loaded == 0 { (0,0) }
                else if self.page_controls() { (self.page_start+1,(self.page_start+self.page_size).min(total)) }
                else { (1,loaded) };
            let count = msg::music_artist_range(&start.to_string(), &end.to_string(), &total.to_string());
            let frame = if self.page_controls() {
                if self.songs() { Rect::new(670.0,208.0,120.0,75.0) }
                else if self.albums() { Rect::new(589.3,208.0,105.0,75.0) }
                else { Rect::new(700.0,208.0,130.0,75.0) }
            } else if self.albums() { ALBUM_COUNT } else { ARTIST_COUNT };
            let size = if self.page_controls() || self.albums() { theme::size::LABEL } else { theme::size::JELLYFIN_CARD_TITLE };
            let label = f.measure.fit_line(&count, frame.w, size, false);
            Label::new(label.as_ptr(), size, theme::JELLYFIN_CARD_TITLE).h(HAlign::Center).draw(painter, frame);
            if let Some(y) = self.bottom_y {
                let frame = Rect::new(810.0,y,114.0,75.0);
                let label = f.measure.fit_line(&count,frame.w,theme::size::LABEL,false);
                Label::new(label.as_ptr(),theme::size::LABEL,theme::JELLYFIN_CARD_TITLE).h(HAlign::Center).draw(painter,frame);
            }
        }
        for (elem, icon) in [(PREVIOUS_PAGE, Icon::BackArrow), (NEXT_PAGE, Icon::ForwardArrow), (PREVIOUS_BOTTOM, Icon::BackArrow), (NEXT_BOTTOM, Icon::ForwardArrow)] {
            if let Some(rect) = self.pager_rect(elem) {
                let key = self.key(elem);
                let focused = f.focus.current == Some(key);
                let enabled = self.pager_enabled(elem);
                let ink = if enabled { theme::JELLYFIN_CARD_TITLE } else { theme::dim(theme::JELLYFIN_CARD_TITLE,0.35) };
                let size = if focused { 49.4 } else { 38.0 };
                icons::draw(painter,icon,Rect::new(rect.cx()-size/2.0,rect.cy()-size/2.0,size,size),ink);
                if enabled { f.stop(painter,Stop { key,rect,rest_rect:rect,clip:Rect::FULL,hover:Hover::Focus,activate:Activate::Direct }); }
            }
        }
        if !self.artist() {
            toolbar.draw_element(f, painter, SORT, msg::browse_library_sort(),
                matches!(self.menu, Some(Menu::Sort | Menu::SongSort)), Some(Icon::AlbumSort));
        }
        toolbar.draw_element(f, painter, FILTER, msg::browse_library_filter(),
            self.menu == Some(Menu::Filter) || self.query.favorites || self.query.facets.active(), Some(Icon::Filter));
        for index in 0..if self.songs() { 0 } else { LETTERS.len() } {
            let elem = FIRST_LETTER + index as u32;
            if let Some((label, initial)) = Self::letter(elem) {
                toolbar.draw_element(f, painter, elem, label, self.query.initial == Some(initial), None);
            }
        }
        if let Some(menu) = self.menu {
            painter.rrect(Rect::FULL, 0.0, 0.0, theme::scrim(0.55));
            f.stop(painter, Stop { key: self.key(DISMISS), rect: Rect::FULL, rest_rect: Rect::FULL,
                clip: Rect::FULL, hover: Hover::Ignore, activate: Activate::Direct });
            let panel = menu.frame();
            f.stop(painter, Stop { key: self.key(PANEL_BACKGROUND), rect: panel, rest_rect: panel,
                clip: panel, hover: Hover::Ignore, activate: Activate::Direct });
            if menu == Menu::Filter {
                self.filter_view().draw(f, painter);
                return;
            }
            self.draw_menu_heading(f, painter, menu);
            for index in 0..menu.len() {
                let elem = OPTION + index as u32;
                let (label, selected) = self.label(index);
                self.draw_element(f, painter, elem, label, selected, None);
            }
        }
    }

    fn draw_view_menu<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, p: Painter) {
        p.rrect(Rect::FULL, 0.0, 0.0, theme::SURFACE_APP);
        let back = Rect::new(30.0, 29.0, 56.0, 56.0);
        icons::draw(p, Icon::ChevronLeft, back.inset(12.0), theme::JELLYFIN_CARD_TITLE);
        f.stop(p, Stop { key: self.key(DISMISS), rect: back, rest_rect: back, clip: Rect::FULL,
            hover: Hover::Ignore, activate: Activate::Direct });
        for (index, view) in ArtistView::ALL.into_iter().enumerate() {
            let key = self.key(OPTION + index as u32);
            let rect = Menu::View.row(index);
            let focused = f.focus.current == Some(key);
            let text = match view { ArtistView::List => msg::music_artist_view_list(),
                ArtistView::Poster => msg::music_artist_view_poster(), ArtistView::PosterCard => msg::music_artist_view_card() };
            crate::ui::widgets::draw_tv_view_option(p, f.measure, rect, text, focused, view == self.artist_view);
            f.stop(p, Stop { key, rect, rest_rect: rect, clip: Rect::FULL, hover: Hover::Focus, activate: Activate::Direct });
        }
    }

    fn draw_menu_heading<H: AppLike>(&self, f: &DrawFrame<'_, '_, H>, p: Painter, menu: Menu) {
        let frame = menu.frame();
        p.rrect(frame, 4.0, 4.0, theme::SURFACE_APP);
        let draw = |text, y| {
            let inset = if menu == Menu::SongSort { 40.0 } else { MENU_INSET };
            let width = if menu == Menu::SongSort { frame.w - inset - 12.0 } else { frame.w - 2.0 * inset };
            let size = if menu == Menu::SongSort {
                // The reference title is left-aligned, and longer translated headings
                // may need a smaller typography rung to remain fully readable.
                [theme::size::DISPLAY, theme::size::TITLE, theme::size::HEADLINE, theme::size::BODY, theme::size::LABEL]
                    .into_iter().find(|&size| f.measure.width_str(text, size, false) <= width)
                    .unwrap_or(theme::size::LABEL)
            } else { theme::JELLYFIN_SHELF_HEADING_SIZE };
            let label = f.measure.fit_line(text, width, size, false);
            Label::new(label.as_ptr(), size, theme::JELLYFIN_CARD_TITLE)
                .draw(p, Rect::new(frame.x + inset, y, width, 42.0));
        };
        draw(msg::music_album_order_sort_by(), frame.y + if menu == Menu::SongSort { 47.0 } else { 24.0 });
        draw(msg::music_album_order_direction(), if menu == Menu::SongSort { 738.0 } else { 632.0 });
    }

    fn draw_element<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, p: Painter, elem: u32,
        text: &str, selected: bool, icon: Option<Icon>) {
        let Some((group, _, rect, clip)) = self.placement(elem) else { return; };
        let key = self.key(elem);
        let focused = f.focus.current == Some(key);
        let ink = if focused { theme::SURFACE_APP } else if selected {
            theme::JELLYFIN_HEADER_ACTIVE
        } else if group == RAIL && self.albums() { theme::JELLYFIN_CARD_CAPTION } else { theme::JELLYFIN_CARD_TITLE };
        let size = if group == RAIL { if self.albums() { theme::size::CAPTION } else { theme::size::JELLYFIN_CARD_CAPTION } }
            else if group == POPUP && self.menu == Some(Menu::SongSort) { theme::size::LABEL }
            else { theme::size::JELLYFIN_CARD_TITLE };
        if let Some(icon) = icon {
            if focused { p.rrect(rect, rect.h * 0.5, rect.h * 0.5, theme::JELLYFIN_CARD_TITLE); }
            let icon_size = if self.albums() && elem == VIEW { 48.0 }
                else if self.songs() || self.albums() { 40.0 } else { 30.0 };
            icons::draw(p, icon, Rect::new(rect.cx() - icon_size / 2.0, rect.cy() - icon_size / 2.0, icon_size, icon_size), ink);
            if focused {
                let label = f.measure.fit_line(text, 148.0, theme::size::JELLYFIN_CARD_CAPTION, false);
                Label::new(label.as_ptr(), theme::size::JELLYFIN_CARD_CAPTION, theme::JELLYFIN_CARD_TITLE)
                    .h(HAlign::Center).draw(p, Rect::new(rect.cx() - 74.0, rect.y + rect.h + 1.0, 148.0, 19.0));
            }
        } else if group == POPUP && self.menu == Some(Menu::SongSort) {
            crate::ui::widgets::draw_tv_sort_radio(p, f.measure, rect, text, focused, selected);
        } else if group == POPUP {
            let radius = 10.0;
            let ring = Rect::new(rect.x + 10.0, rect.cy() - radius, radius * 2.0, radius * 2.0);
            if focused {
                p.rrect(rect, 4.0, 4.0, theme::JELLYFIN_HEADER);
            }
            let mark = if focused { theme::JELLYFIN_HEADER_ACTIVE } else { theme::JELLYFIN_CARD_TITLE };
            p.rring(ring, radius, 2.0, mark);
            if selected {
                let dot_radius = 4.0;
                let dot = ring.inset(radius - dot_radius);
                p.rrect(dot, dot_radius, dot_radius, mark);
            }
            let left = 42.0;
            let label_frame = Rect::new(rect.x + left, rect.y, rect.w - left - 8.0, rect.h);
            let label = f.measure.fit_line(text, label_frame.w, size, false);
            Label::new(label.as_ptr(), size, theme::JELLYFIN_CARD_TITLE).draw(p, label_frame);
        } else {
            let label = f.measure.fit_line(text, rect.w - 8.0, size, false);
            if focused { p.rrect(rect, 4.0, 0.0, theme::JELLYFIN_CARD_TITLE); }
            Label::new(label.as_ptr(), size, ink).h(HAlign::Center).draw(p, rect);
        }
        f.stop(p, Stop { key, rect, rest_rect: rect, clip, hover: Hover::Focus, activate: Activate::Direct });
    }
}

impl<H: AppLike> Focusable<H> for AlbumTools<'_> {
    fn groups(&self, _: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        let group = |id, kind, extent, len| GroupSpec { id, kind, extent, len, seat: Seat::RememberedFirst,
            reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4], elem: ElemKind::Bare };
        if let Some(menu) = self.menu {
            let len = if menu == Menu::Filter { self.filter_view().len() } else { menu.len() };
            out.push(group(POPUP, GroupKind::Column, menu.frame(), len));
        } else {
            let controls = self.toolbar_controls();
            let extent = controls.iter().filter_map(|&elem| self.placement(elem).map(|(_, _, rect, _)| rect))
                .reduce(|first, second| first.union(second)).expect("toolbar controls");
            out.push(GroupSpec { seat: Seat::First, ..group(TOOLBAR, GroupKind::Row { wrap: false }, extent, controls.len()) });
            if !self.songs() { out.push(group(RAIL, GroupKind::Column, self.rail_frame(), LETTERS.len())); }
            let bottom = self.bottom_controls();
            if !bottom.is_empty() { out.push(group(PAGER, GroupKind::Row { wrap: false }, Rect::new(922.9,self.bottom_y.unwrap_or(1000.0),175.0,75.0), bottom.len())); }
        }
    }

    fn group_of(&self, key: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        self.placement(*key).map(|(group, _, _, _)| group)
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        if self.menu == Some(Menu::Filter) { return self.filter_view().neighbour(key, dir); }
        let Some((group, _, _, _)) = self.placement(key.elem) else { return Step::Edge; };
        if group == TOOLBAR || group == PAGER {
            let controls = if group == PAGER { self.bottom_controls() } else { self.toolbar_controls() };
            let Some(index) = controls.iter().position(|&elem| elem == key.elem) else { return Step::Edge; };
            let next = match dir { Dir::Left => index.checked_sub(1), Dir::Right => Some(index + 1), _ => None };
            return next.and_then(|index| controls.get(index)).map_or(Step::Edge, |&elem| Step::Move(self.key(elem)));
        }
        let next = match (group, dir) {
            (RAIL | POPUP, Dir::Up) => key.elem - 1,
            (RAIL | POPUP, Dir::Down) => key.elem + 1,
            _ => return Step::Edge,
        };
        if self.placement(next).is_some_and(|(next_group, _, _, _)| next_group == group) {
            Step::Move(self.key(next))
        } else {
            Step::Edge
        }
    }

    fn place(&self, key: &u32, _: &Cx<'_, H>, _: At) -> Option<Placed> {
        let (_, index, rect, clip) = self.placement(*key)?;
        Some(Placed { rect, rest_rect: rect, clip, index: Some(index as u32) })
    }

    fn reconcile(&self, want: FocusKey<u32>, _: &Cx<'_, H>) -> FocusKey<u32> {
        if self.placement(want.elem).is_some() { want }
        else { self.key(if self.menu.is_some() { self.first_option() } else { self.first_control() }) }
    }

    fn seat(&self, group: GroupId, from: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        match group {
            POPUP => self.key(self.first_option()),
            PAGER => self.key(self.bottom_controls().first().copied().unwrap_or_else(|| self.first_control())),
            RAIL => {
                let frame = self.rail_frame();
                let index = (((from.rect.cy() - frame.y) / (frame.h / LETTERS.len() as f32))
                    as usize).min(LETTERS.len() - 1);
                self.key(FIRST_LETTER + index as u32)
            }
            _ => self.key(self.first_control()),
        }
    }
}
