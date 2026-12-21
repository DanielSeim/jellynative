//! The stock television video library. Its tab, page request, focus and scroll are retained by
//! this navigation entry while an item detail is open. The server worker owns blocking IO.
use crate::jf::video_library::{BrowsePreferences, Library, LibraryArtwork, Query, Sort, Tab, ViewMode, VisualPage};
use crate::screens::registry::{AppFx, ContentArg, ContentReq, HomeTab, MetadataLike, PreferenceCmd, SyncPlayLike};
use crate::ui::{icons::{self, Icon}, label::{HAlign, Label}, theme, widgets, Painter, Rect};
use crate::ui::screen::{Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable, GroupKind, GroupSpec,
    Enter, FocusTarget, Hover, Placed, RenderStrategy, Screen, ScreenEvent, Seat, Step, Stop};
use nj_machine::machine::{Canon, Cx, Effects, Delivery, Edge, EntryId, FocusKey, Fx, GroupId, Handled, InputKind, InstanceId, Key, LogicalState, Machine, MachineId};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;

#[path = "video_library_filters.rs"]
mod filters;

pub(crate) const SHAPE: &str = "VideoLibrary{entry:u32,instance:u32,library:Library,query:{tab:u32,sort:u32,descending:bool,random_seed:u64,filters:{flags:u32,facets:[[str];4]},facet:opt<(u32,str)>,initial:opt<u32>},rows:[str],shelves:[{name:str,facet:opt<(u32,str)>,landscape:bool,start:u64,len:u64,left:u64}],total:u64,page_start:u64,page_size:u32,next:opt<u64>,loading:bool,failed:bool,top:u64,view:u8,save_failed:bool,pending_saves:[{tab:u32,view:u8,sort:u32,descending:bool,random_seed:u64,filters:{flags:u32,facets:[[str];4]}}],menu:u8,filter_panel:{available:opt<u64>,loading:bool,failed:bool,expanded:u8}}";
const HEADER: GroupId = GroupId(1);
const TOOLS: GroupId = GroupId(2);
const GRID: GroupId = GroupId(3);
const ALPHA: GroupId = GroupId(4);
const MENU: GroupId = GroupId(5);
const HEADINGS: GroupId = GroupId(6);
const PAGER: GroupId = GroupId(7);
const BACK: u32 = 1;
const HOME: u32 = 2;
const GROUP: u32 = 3;
const SEARCH: u32 = 4;
const ACCOUNT: u32 = 5;
const PLAYER: u32 = 6;
const TAB: u32 = 16;
const PLAY: u32 = 30;
const SHUFFLE: u32 = 31;
const VIEW: u32 = 32;
const SORT: u32 = 33;
const FILTER: u32 = 34;
const RETRY: u32 = 35;
const PREVIOUS_PAGE: u32 = 36;
const NEXT_PAGE: u32 = 37;
const PREVIOUS_BOTTOM: u32 = 38;
const NEXT_BOTTOM: u32 = 39;
const LETTER: u32 = 64;
const OPTION: u32 = 128;
const DISMISS: u32 = 160;
const PANEL_BACKGROUND: u32 = 161;
const HEADING: u32 = 2048;
const CARD: u32 = 4096;
const HEADER_RECT: Rect = Rect::new(0.0, 0.0, 1920.0, 117.0);
const TAB_TRACK: Rect = Rect::new(451.0, 0.0, 1024.0, 117.0);
const CARDS_CLIP: Rect = Rect::new(0.0, 300.0, 1850.0, 780.0);
const LETTERS: &[u8] = b"#ABCDEFGHIJKLMNOPQRSTUVWXYZ";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu { Closed, Sort, Filter, View }

struct ShelfView {
    name: String,
    facet: Option<(Tab, String)>,
    landscape: bool,
    start: usize,
    len: usize,
    left: usize,
}

/// Stock TV artwork origins, pitches and visible rows measured at 1920 × 1080.
#[derive(Clone, Copy)]
struct GridGeometry {
    x: f32, y: f32, w: f32, h: f32, pitch_x: f32, pitch_y: f32, columns: usize, visible_rows: usize,
}

struct PendingBrowse {
    tab: Tab,
    preferences: BrowsePreferences,
    receipt: std::sync::mpsc::Receiver<bool>,
}

pub(crate) struct LibraryScreen {
    entry: EntryId,
    instance: InstanceId,
    library: Library,
    query: Query,
    rows: Vec<crate::catalog::Metadata>,
    artwork: std::collections::HashMap<String, LibraryArtwork>,
    shelves: Vec<ShelfView>,
    total: usize,
    page_start: usize,
    page_size: usize,
    next: Option<usize>,
    receipt: Option<std::sync::mpsc::Receiver<Option<VisualPage>>>,
    failed: bool,
    top: usize,
    view: ViewMode,
    save_failed: bool,
    pending_saves: Vec<PendingBrowse>,
    menu: Menu,
    filter_panel: filters::Panel,
}

impl LibraryScreen {
    pub(crate) fn new(entry: EntryId, instance: InstanceId, library: Library) -> Self {
        let kind = if library.series { crate::jf::home_preferences::LandingKind::Series }
            else { crate::jf::home_preferences::LandingKind::Movies };
        let target = crate::jf::home_preferences::LandingTarget {
            sid: library.sid, binding: library.binding, library: library.section, kind,
        };
        let tab = target.current().video_tab().unwrap_or(Tab::Items);
        let preferences = BrowsePreferences::current(&library, tab);
        let query = Query { tab, sort: preferences.sort, descending: preferences.descending,
            random_seed: preferences.random_seed, filters: preferences.filters, ..Default::default() };
        Self { entry, instance, library, query, rows: Vec::new(), artwork: Default::default(), shelves: Vec::new(), total: 0,
            page_start: 0, page_size: usize::from(crate::jf::store::current_display_preferences().library_page_size),
            next: Some(0), receipt: None, failed: false, top: 0, view: preferences.view, save_failed: false, pending_saves: Vec::new(),
            menu: Menu::Closed, filter_panel: Default::default() }
    }

    fn key(&self, elem: u32) -> FocusKey<u32> { FocusKey { entry: self.entry, elem } }
    fn tabs(&self) -> &'static [Tab] { Tab::for_library(self.library.series) }
    fn tab_index(&self) -> usize { self.tabs().iter().position(|tab| *tab == self.query.tab).unwrap_or(0) }
    fn index(&self, elem: u32) -> Option<usize> { let i = elem.checked_sub(CARD)? as usize; (i < self.rows.len()).then_some(i) }
    fn geometry(&self) -> GridGeometry {
        let series = self.library.series && self.query.tab != Tab::Episodes;
        if self.query.tab == Tab::Upcoming {
            return GridGeometry { x: 76.0, y: 334.0, w: 390.0, h: 219.375, pitch_x: 440.0, pitch_y: 320.0, columns: 4, visible_rows: 2 };
        }
        match self.view {
            ViewMode::Banner => GridGeometry { x: 76.4, y: 333.8, w: 512.5, h: 94.8, pitch_x: 570.9, pitch_y: 142.4, columns: 3, visible_rows: 5 },
            ViewMode::List => GridGeometry { x: 63.4, y: 310.0, w: 1712.6, h: 121.5, pitch_x: 0.0, pitch_y: 121.5, columns: 1, visible_rows: 6 },
            ViewMode::Poster | ViewMode::PosterCard => GridGeometry { x: 76.4, y: 333.8, w: 227.0, h: 340.6,
                pitch_x: 285.4, pitch_y: match (self.view, series) { (ViewMode::PosterCard, true) => 483.0,
                    (ViewMode::PosterCard, false) => 478.6, (_, true) => 499.2, _ => 494.8 }, columns: 6, visible_rows: 1 },
            ViewMode::Thumb | ViewMode::ThumbCard => GridGeometry { x: 76.4, y: 333.8, w: 369.8, h: 208.0,
                pitch_x: 428.2, pitch_y: match (self.view, series) { (ViewMode::ThumbCard, true) => 350.5,
                    (ViewMode::ThumbCard, false) => 346.0, (_, true) => 332.5, _ => 362.2 }, columns: 4, visible_rows: 2 },
        }
    }

    fn columns(&self) -> usize { self.geometry().columns }
    fn visible_rows(&self) -> usize { self.geometry().visible_rows }
    fn shelf_mode(&self) -> bool { self.query.tab == Tab::Suggestions || self.query.tab.facet() && self.query.facet.is_none() }
    fn grid_controls(&self) -> bool { !self.shelf_mode() && self.query.tab != Tab::Upcoming }
    fn page_end(&self) -> Option<usize> {
        (self.grid_controls() && self.page_size > 0).then(|| self.page_start.saturating_add(self.page_size))
    }
    fn page_controls(&self) -> bool {
        self.page_end().is_some() && self.total > self.page_size
    }
    fn has_previous_page(&self) -> bool { self.page_controls() && self.page_start > 0 }
    fn has_next_page(&self) -> bool { self.page_end().is_some_and(|end| end < self.total) }
    fn page_range(&self) -> (usize, usize) {
        if self.rows.is_empty() { return (0, 0); }
        (self.page_start+1, self.page_end().map_or(self.page_start+self.rows.len(), |end| end.min(self.total)))
    }
    fn bottom_pager_y(&self) -> Option<f32> {
        let geometry = self.geometry();
        let rows = self.rows.len().div_ceil(geometry.columns);
        if !self.page_controls() || self.next.is_some() || rows == 0 || rows > self.top + geometry.visible_rows { return None; }
        let gap = if self.view == ViewMode::List { 20.0 } else { 3.2 };
        Some((geometry.y + rows.saturating_sub(self.top) as f32 * geometry.pitch_y + gap).min(1000.0))
    }
    fn pager_keys(&self) -> Vec<u32> {
        let mut keys = Vec::new();
        if self.bottom_pager_y().is_some() {
            if self.has_previous_page() { keys.push(PREVIOUS_BOTTOM); }
            if self.has_next_page() { keys.push(NEXT_BOTTOM); }
        }
        keys
    }
    fn pager_rect(&self, elem: u32) -> Option<Rect> {
        match elem {
            PREVIOUS_PAGE if self.page_controls() => Some(Rect::new(696.1,208.0,75.0,75.0)),
            NEXT_PAGE if self.page_controls() => Some(Rect::new(786.8,208.0,75.0,75.0)),
            PREVIOUS_BOTTOM => Some(Rect::new(922.9,self.bottom_pager_y()?,75.0,75.0)),
            NEXT_BOTTOM => Some(Rect::new(1013.6,self.bottom_pager_y()?,75.0,75.0)),
            _ => None,
        }
    }
    fn pager_enabled(&self, elem: u32) -> bool {
        if self.failed { return false; }
        match elem { PREVIOUS_PAGE | PREVIOUS_BOTTOM => self.has_previous_page(), NEXT_PAGE | NEXT_BOTTOM => self.has_next_page(), _ => false }
    }

    fn shelf_index(&self, index: usize) -> Option<usize> {
        self.shelves.iter().position(|shelf| (shelf.start..shelf.start + shelf.len).contains(&index))
    }
    fn visible(&self) -> (usize, usize) {
        if self.shelf_mode() {
            let first = self.shelves.get(self.top).map_or(0, |shelf| shelf.start);
            let last = self.shelves.get(self.top+1).or_else(|| self.shelves.last()).map_or(first, |shelf| shelf.start+shelf.len);
            (first,last)
        } else {
            let first = self.top * self.columns();
            (first,(first + (self.visible_rows()+1)*self.columns()).min(self.rows.len()))
        }
    }
    fn heading_rect(&self, index: usize) -> Rect {
        Rect::new(63.0, 213.0 + (index as f32-self.top as f32)*606.0, 1740.0, 76.0)
    }
    fn card_rect(&self, index: usize) -> Rect {
        if let Some(shelf_index) = self.shelf_index(index) {
            let shelf = &self.shelves[shelf_index];
            let y = if self.query.tab == Tab::Suggestions { 304.0 } else { 321.0 };
            let (w,h,pitch) = if shelf.landscape { (390.0,219.375,450.0) } else { (241.0,362.0,300.0) };
            return Rect::new(76.0 + ((index-shelf.start) as f32-shelf.left as f32)*pitch,y+(shelf_index as f32-self.top as f32)*606.0,w,h);
        }
        let geometry = self.geometry();
        let row = index / geometry.columns;
        let col = index % geometry.columns;
        Rect::new(geometry.x + col as f32 * geometry.pitch_x, geometry.y + (row as f32 - self.top as f32) * geometry.pitch_y,
            geometry.w, geometry.h)
    }

    fn card_hit(&self, index: usize) -> Rect {
        let rect = self.card_rect(index);
        if self.shelf_mode() || self.view == ViewMode::List || self.query.tab == Tab::Upcoming { return rect; }
        let geometry = self.geometry();
        Rect::new(rect.x - 13.0, rect.y - 23.8, geometry.pitch_x, geometry.pitch_y)
    }

    fn persist_browse<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) {
        let preferences = BrowsePreferences { view: self.view, sort: self.query.sort, descending: self.query.descending,
            random_seed: self.query.random_seed, filters: self.query.filters.clone() };
        let tab = self.query.tab;
        let (reply, receipt) = std::sync::mpsc::channel();
        self.pending_saves.retain(|pending| pending.tab != tab);
        self.pending_saves.push(PendingBrowse { tab, preferences: preferences.clone(), receipt });
        self.save_failed = false;
        fx.push(Fx::App(AppFx::Preferences(PreferenceCmd::VideoBrowse {
            library: self.library.clone(), tab, preferences, reply,
        })));
    }

    fn poll_browse_saves(&mut self) -> bool {
        let mut changed = false;
        let current_tab = self.query.tab;
        self.pending_saves.retain(|pending| {
            let result = match pending.receipt.try_recv() {
                Ok(result) => result,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
                Err(std::sync::mpsc::TryRecvError::Empty) => return true,
            };
            if pending.tab == current_tab { self.save_failed = !result; }
            changed = true;
            false
        });
        changed
    }

    fn tab_label(&self, tab: Tab) -> &'static str {
        match tab {
            Tab::Items if self.library.series => msg::browse_kind_shows(),
            Tab::Items => msg::browse_kind_movies(), Tab::Suggestions => msg::music_suggestions(),
            Tab::Favorites => msg::jellyfin_library_favorites(), Tab::Collections => msg::browse_kind_collections(),
            Tab::Genres => msg::music_genres(), Tab::Upcoming => msg::jellyfin_library_upcoming(),
            Tab::Networks => msg::jellyfin_library_networks(), Tab::Episodes => msg::browse_kind_episodes(),
        }
    }

    fn tab_track<H: SyncPlayLike>(&self, cx: &Cx<'_, H>) -> Rect {
        if H::music_player_available(cx) && self.enabled(cx) {
            Rect::new(TAB_TRACK.x, TAB_TRACK.y, TAB_TRACK.w - 90.7, TAB_TRACK.h)
        } else { TAB_TRACK }
    }

    fn tab_frames(&self, measure: &dyn nj_machine::machine::Measure, track: Rect) -> Vec<Rect> {
        let widths: Vec<_> = self.tabs().iter().map(|&tab| measure.width_str(self.tab_label(tab), theme::size::LABEL, true) + 82.0).collect();
        let total: f32 = widths.iter().sum();
        let selected = self.tab_index();
        let before: f32 = widths[..selected].iter().sum();
        let offset = (before + widths[selected] / 2.0 - track.w / 2.0).clamp(0.0, (total - track.w).max(0.0));
        let mut x = track.x - offset;
        widths.into_iter().map(|w| { let rect = Rect::new(x, 0.0, w, HEADER_RECT.h); x += w; rect }).collect()
    }

    fn enabled<H: SyncPlayLike>(&self, cx: &Cx<'_, H>) -> bool { H::syncplay(cx).access != crate::jf::syncplay::Access::Denied }

    fn header_keys<H: SyncPlayLike>(&self, cx: &Cx<'_, H>) -> Vec<u32> {
        let mut keys = vec![BACK, HOME];
        keys.extend((0..self.tabs().len()).map(|i| TAB + i as u32));
        if self.enabled(cx) { keys.push(GROUP); }
        if H::music_player_available(cx) { keys.push(PLAYER); }
        keys.extend([SEARCH, ACCOUNT]);
        keys
    }

    fn tool_keys(&self) -> Vec<u32> {
        if self.failed { return vec![RETRY]; }
        if !self.grid_controls() { return Vec::new(); }
        let mut keys = Vec::new();
        if self.has_previous_page() { keys.push(PREVIOUS_PAGE); }
        if self.has_next_page() { keys.push(NEXT_PAGE); }
        if crate::jf::video_library::playable(&self.library, &self.query) && !self.rows.is_empty() { keys.extend([PLAY, SHUFFLE]); }
        keys.extend([VIEW, SORT, FILTER]); keys
    }
    fn series_sort(&self) -> bool {
        self.library.series && !matches!(self.query.tab, Tab::Episodes | Tab::Upcoming)
    }

    fn sort_options(&self) -> &'static [Sort] {
        if self.series_sort() { &Sort::SERIES } else { &Sort::MOVIES }
    }

    fn sort_panel(&self) -> Rect {
        if self.series_sort() { Rect::new(774.0, 187.0, 372.0, 706.0) }
        else { Rect::new(786.0, 144.0, 348.0, 792.0) }
    }

    fn sort_row(&self, index: usize) -> Rect {
        let panel = self.sort_panel();
        let count = self.sort_options().len();
        let shift = if self.series_sort() { 42.75 } else { 0.0 };
        let y = if index < count { 256.4 + shift + index as f32 * 42.65 }
            else { 808.0 - shift + (index-count) as f32 * 42.65 };
        Rect::new(panel.x + 32.0, y, panel.w - 64.0, 42.65)
    }

    fn filter_view(&self) -> filters::View<'_> {
        filters::View::new(self.entry, &self.filter_panel, &self.query.filters, &self.library, self.query.tab)
    }

    fn menu_len(&self) -> usize { match self.menu { Menu::Closed => 0, Menu::Sort => self.sort_options().len() + 2, Menu::Filter => self.filter_view().len(), Menu::View => ViewMode::ALL.len() } }
    fn menu_label(&self, index: usize) -> &'static str {
        match self.menu {
            Menu::Sort => if let Some(sort) = self.sort_options().get(index) {
                match sort {
                    Sort::Name => msg::music_album_order_name(),
                    Sort::Random => msg::music_song_order_random(),
                    Sort::Rating => msg::jellyfin_library_rating(),
                    Sort::Critics => msg::jellyfin_library_critics_rating(),
                    Sort::DateAdded if self.series_sort() => msg::jellyfin_library_show_added(),
                    Sort::DateAdded => msg::jellyfin_library_date_added(),
                    Sort::EpisodeAdded => msg::jellyfin_library_episode_added(),
                    Sort::DatePlayed => msg::music_song_order_date_played(),
                    Sort::ParentalRating => msg::jellyfin_library_parental_rating(),
                    Sort::PlayCount => msg::music_song_order_play_count(),
                    Sort::PremiereDate => msg::jellyfin_library_premiere(),
                    Sort::Runtime => msg::jellyfin_library_runtime(),
                }
            } else if index == self.sort_options().len() { msg::music_album_order_ascending() }
                else { msg::music_album_order_descending() },
            Menu::Filter => "",
            Menu::View => ViewMode::ALL[index].label(),
            Menu::Closed => "",
        }
    }

    fn rect<H: SyncPlayLike>(&self, elem: u32, cx: &Cx<'_, H>) -> Option<Rect> {
        if self.menu == Menu::Filter { return self.filter_view().place(elem).map(|p| p.rect); }
        if self.menu != Menu::Closed {
            let index = elem.checked_sub(OPTION)? as usize;
            return (index < self.menu_len()).then(|| match self.menu {
                Menu::Sort => self.sort_row(index),
                Menu::View => Rect::new(811.0, 309.3 + index as f32 * 76.9, 297.9, 76.9),
                _ => Rect::new(738.0, 540.0 - self.menu_len() as f32 * 41.0 + index as f32 * 82.0, 444.0, 82.0),
            });
        }
        let shift = if self.page_controls() { 90.7 } else { 0.0 };
        match elem {
            PREVIOUS_PAGE | NEXT_PAGE | PREVIOUS_BOTTOM | NEXT_BOTTOM if self.pager_enabled(elem) => self.pager_rect(elem),
            BACK => Some(Rect::new(29.0, 22.0, 75.0, 75.0)), HOME => Some(Rect::new(120.0, 22.0, 75.0, 75.0)),
            GROUP if self.enabled(cx) => Some(widgets::TvLibraryChrome::auxiliary_frame(widgets::TvLibraryChrome::SEARCH_FRAME, 1 + u32::from(H::music_player_available(cx)))),
            PLAYER if H::music_player_available(cx) => Some(widgets::TvLibraryChrome::auxiliary_frame(widgets::TvLibraryChrome::SEARCH_FRAME, 1)),
            SEARCH => Some(widgets::TvLibraryChrome::SEARCH_FRAME), ACCOUNT => Some(widgets::TvLibraryChrome::ACCOUNT_FRAME),
            PLAY if self.tool_keys().contains(&PLAY) => Some(Rect::new(787.0+shift, 208.0, 75.0, 75.0)),
            SHUFFLE if self.tool_keys().contains(&SHUFFLE) => Some(Rect::new(878.0+shift, 208.0, 75.0, 75.0)),
            VIEW if self.grid_controls() => Some(Rect::new(968.0+shift, 208.0, 75.0, 75.0)), SORT if self.grid_controls() => Some(Rect::new(1059.0+shift, 208.0, 75.0, 75.0)), FILTER if self.grid_controls() => Some(Rect::new(1150.0+shift, 208.0, 75.0, 75.0)),
            RETRY if self.failed => Some(Rect::new(810.0, 540.0, 300.0, 82.0)),
            elem if (TAB..TAB + self.tabs().len() as u32).contains(&elem) => self.tab_frames(cx.measure, self.tab_track(cx)).get((elem-TAB) as usize).copied(),
            elem if self.grid_controls() && (LETTER..LETTER + LETTERS.len() as u32).contains(&elem) => Some(Rect::new(1862.0, 340.0 + (elem-LETTER) as f32 * 27.0, 35.0, 27.0)),
            elem if (HEADING..HEADING+self.shelves.len() as u32).contains(&elem) => self.shelves.get((elem-HEADING) as usize).filter(|shelf| shelf.facet.is_some()).map(|_| self.heading_rect((elem-HEADING) as usize)),
            elem => self.index(elem).map(|index| self.card_hit(index)),
        }
    }

    fn request<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.receipt.is_some() { return; }
        let Some(start) = self.next else { return };
        let limit = self.page_end().map(|end| {
            let remaining = end.saturating_sub(start);
            if self.query.sort == Sort::Random { remaining } else { remaining.min(crate::jf::video_library::PAGE_SIZE) }
        });
        if limit == Some(0) { self.next = None; return; }
        let (reply, receipt) = std::sync::mpsc::channel();
        self.failed = false;
        self.receipt = Some(receipt);
        fx.push(Fx::App(AppFx::VideoLibrary { library: self.library.clone(), query: self.query.clone(), start, limit, reply }));
        fx.invalidate(Provenance::Input);
    }

    fn request_filter_facets<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) {
        if !self.filter_panel.needs_request(&self.library, self.query.tab) { return; }
        let (reply, receipt) = std::sync::mpsc::channel();
        self.filter_panel.requesting(receipt);
        fx.push(Fx::App(AppFx::VideoLibraryFilters { library: self.library.clone(), tab: self.query.tab, reply }));
        fx.invalidate(Provenance::Input);
    }

    fn load_page<H: SyncPlayLike>(&mut self, start: usize, fx: &mut Effects<'_, H>) {
        self.content(fx, ContentReq::VideoLibraryCancel);
        self.receipt = None; self.rows.clear(); self.artwork.clear(); self.shelves.clear();
        self.page_start = start; self.next = Some(start); self.top = 0;
        self.request(fx);
    }

    fn reload<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>) {
        self.total = 0;
        self.load_page(0, fx);
    }

    fn turn_page<H: SyncPlayLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if self.receipt.is_some() || !self.pager_enabled(elem) { return; }
        let previous = matches!(elem, PREVIOUS_PAGE | PREVIOUS_BOTTOM);
        let start = if previous { self.page_start.saturating_sub(self.page_size) }
            else { self.page_start.saturating_add(self.page_size) };
        self.load_page(start, fx);
        let preferred = if previous { PREVIOUS_PAGE } else { NEXT_PAGE };
        let target = if self.pager_enabled(preferred) { preferred }
            else if previous { NEXT_PAGE } else { PREVIOUS_PAGE };
        fx.push(Fx::Deliver(MachineId::Instance(self.instance), Delivery::Screen(ScreenEvent::Enter(Enter::Fresh { focus: FocusTarget::Elem(self.key(target)) }))));
        fx.remember(TOOLS, target);
    }

    fn content<H: SyncPlayLike>(&self, fx: &mut Effects<'_, H>, req: ContentReq) { fx.push(Fx::App(AppFx::Content(req))); }

    fn close_menu<H: SyncPlayLike>(&mut self, fx: &mut Effects<'_, H>, changed: bool) {
        let anchor = match self.menu { Menu::Sort => SORT, Menu::Filter => FILTER, Menu::View => VIEW, Menu::Closed => return };
        self.menu = Menu::Closed;
        if changed && anchor != VIEW { self.reload(fx); }
        fx.push(Fx::Deliver(MachineId::Instance(self.instance), Delivery::Screen(ScreenEvent::Enter(Enter::Fresh { focus: FocusTarget::Elem(self.key(anchor)) }))));
        fx.remember(TOOLS, anchor);
        fx.invalidate(Provenance::Input);
    }

    fn activate<H: SyncPlayLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if self.menu != Menu::Closed {
            if elem == DISMISS { self.close_menu(fx, false); return; }
            if self.menu == Menu::Filter {
                match self.filter_view().action(elem) {
                    Some(filters::Action::Expand(group)) => self.filter_panel.toggle(group),
                    Some(filters::Action::Flag(flag)) => { self.query.filters.toggle(flag); self.persist_browse(fx); self.reload(fx); }
                    Some(filters::Action::Facet(facet, value)) => { self.query.filters.facets.toggle(facet, &value); self.persist_browse(fx); self.reload(fx); }
                    Some(filters::Action::Retry) => self.request_filter_facets(fx),
                    None => return,
                }
                fx.invalidate(Provenance::Input);
                return;
            }
            let Some(index) = elem.checked_sub(OPTION).filter(|i| (*i as usize) < self.menu_len()) else { return };
            match self.menu {
                Menu::Sort => {
                    if let Some(&sort) = self.sort_options().get(index as usize) { self.query.choose_sort(sort); }
                    else { self.query.descending = index as usize == self.sort_options().len() + 1; }
                }
                Menu::Filter => return,
                Menu::View => { self.view = ViewMode::ALL[index as usize]; self.top = 0; }
                Menu::Closed => return,
            }
            self.persist_browse(fx);
            self.close_menu(fx, true);
            return;
        }
        match elem {
            BACK => { if self.query.facet.take().is_some() { self.reload(fx); } else { self.content(fx, ContentReq::Back); } },
            HOME => self.content(fx, ContentReq::MainTab(HomeTab::Home)), GROUP => self.content(fx, ContentReq::SyncPlayOpen),
            PLAYER => self.content(fx, ContentReq::MusicShow),
            SEARCH => self.content(fx, ContentReq::MainTab(HomeTab::Search)), ACCOUNT => self.content(fx, ContentReq::Account),
            RETRY => self.request(fx),
            PREVIOUS_PAGE | NEXT_PAGE | PREVIOUS_BOTTOM | NEXT_BOTTOM => self.turn_page(elem, fx),
            PLAY | SHUFFLE => self.content(fx, ContentReq::VideoLibraryQueue { library: self.library.clone(), query: self.query.clone(), shuffle: elem == SHUFFLE }),
            VIEW | SORT | FILTER => {
                self.menu = if elem == VIEW { Menu::View } else if elem == SORT { Menu::Sort } else { Menu::Filter };
                let target = match self.menu {
                    Menu::Sort => OPTION + self.sort_options().iter().position(|sort| *sort == self.query.sort).unwrap_or(0) as u32,
                    Menu::View => OPTION + ViewMode::ALL.iter().position(|view| *view == self.view).unwrap_or(0) as u32,
                    Menu::Filter => { self.request_filter_facets(fx); self.filter_view().first() },
                    Menu::Closed => OPTION,
                };
                fx.push(Fx::Deliver(MachineId::Instance(self.instance), Delivery::Screen(ScreenEvent::Enter(Enter::Fresh { focus: FocusTarget::Elem(self.key(target)) }))));
                fx.remember(MENU, target);
                fx.invalidate(Provenance::Input);
            }
            elem if (TAB..TAB + self.tabs().len() as u32).contains(&elem) => {
                let tab = self.tabs()[(elem - TAB) as usize];
                let preferences = self.pending_saves.iter().find(|pending| pending.tab == tab)
                    .map(|pending| pending.preferences.clone())
                    .unwrap_or_else(|| BrowsePreferences::current(&self.library, tab));
                self.query = Query { tab, sort: preferences.sort, descending: preferences.descending,
                    random_seed: preferences.random_seed, filters: preferences.filters, ..Default::default() };
                self.view = preferences.view;
                self.save_failed = false;
                self.filter_panel = Default::default();
                self.reload(fx);
            }
            elem if (LETTER..LETTER + LETTERS.len() as u32).contains(&elem) => {
                self.query.initial = (elem != LETTER).then(|| LETTERS[(elem - LETTER) as usize] as char); self.reload(fx);
            }
            elem if (HEADING..HEADING+self.shelves.len() as u32).contains(&elem) => {
                if let Some(facet) = self.shelves[(elem-HEADING) as usize].facet.clone() { self.query.facet = Some(facet); self.reload(fx); }
            }
            elem => if let Some(row) = self.index(elem).and_then(|i| self.rows.get(i)) {
                if row.kind == "collection" {
                    self.content(fx, ContentReq::Push(ContentArg::Collection(crate::catalog::collections::CollectionRef::by_rk(self.library.sid, &row.rating_key, self.library.section, &row.title))));
                } else {
                    self.content(fx, ContentReq::Push(ContentArg::Detail { sid: self.library.sid, rk: row.rating_key.clone() }));
                }
            },
        }
    }
}

impl LogicalState for LibraryScreen {
    fn write(&self, c: &mut Canon) {
        c.u32(self.entry.0).u32(self.instance.0); self.library.write(c); c.u32(self.query.tab as u32).u32(self.query.sort as u32).bool(self.query.descending).u64(self.query.random_seed); self.query.filters.write(c);
        c.bool(self.query.facet.is_some()); if let Some((tab, key)) = &self.query.facet { c.u32(*tab as u32).str(key); }
        c.bool(self.query.initial.is_some()); if let Some(initial) = self.query.initial { c.u32(initial as u32); }
        c.seq(self.rows.len()); for row in &self.rows { c.str(&row.rating_key); }
        c.seq(self.shelves.len()); for shelf in &self.shelves {
            c.str(&shelf.name).bool(shelf.facet.is_some()); if let Some((tab,key))=&shelf.facet { c.u32(*tab as u32).str(key); }
            c.bool(shelf.landscape).u64(shelf.start as u64).u64(shelf.len as u64).u64(shelf.left as u64);
        }
        c.u64(self.total as u64).u64(self.page_start as u64).u32(self.page_size as u32).bool(self.next.is_some()); if let Some(next) = self.next { c.u64(next as u64); }
        c.bool(self.receipt.is_some()).bool(self.failed).u64(self.top as u64).u8(self.view as u8).bool(self.save_failed);
        c.seq(self.pending_saves.len());
        for pending in &self.pending_saves {
            let preferences = &pending.preferences;
            c.u32(pending.tab as u32).u8(preferences.view as u8).u32(preferences.sort as u32)
                .bool(preferences.descending).u64(preferences.random_seed);
            preferences.filters.write(c);
        }
        c.u8(self.menu as u8); self.filter_panel.write(c);
    }
    fn probe(&self, out: &mut String) {
        use std::fmt::Write;
        let _ = write!(out, "tab={:?} rows={} total={} busy={} failed={} sort={:?} descending={} menu={:?} filter_active={} view={:?} save_failed={} save_pending={} page_start={} page_size={}", self.query.tab, self.rows.len(), self.total, self.receipt.is_some(), self.failed, self.query.sort, self.query.descending, self.menu, self.query.filters.active(), self.view, self.save_failed, self.pending_saves.iter().any(|pending| pending.tab == self.query.tab), self.page_start, self.page_size);
    }
}

impl<H: SyncPlayLike> Machine<H> for LibraryScreen {
    type Ev = ScreenEvent<H>;
    fn step(&mut self, ev: &Self::Ev, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) -> Handled {
        match ev {
            ScreenEvent::Enter(_) => { if self.rows.is_empty() { self.request(fx); } }
            ScreenEvent::Uncover => {
                let size = usize::from(crate::jf::store::current_display_preferences().library_page_size);
                if self.page_size != size { self.page_size = size; self.reload(fx); }
            }
            ScreenEvent::App(crate::screens::registry::AppMsg::MediaDeleted { sid, key, binding }) if *sid == self.library.sid && *binding == self.library.binding => {
                if self.rows.iter().any(|row| row.rating_key == *key) { self.reload(fx); }
            }
            ScreenEvent::Tick(_) => {
                if crate::jf::favorites::binding(self.library.sid) != Some(self.library.binding) {
                    self.rows.clear(); self.artwork.clear(); self.shelves.clear(); self.total = 0; self.next = None; self.receipt = None; self.failed = true; self.filter_panel = Default::default();
                    return Handled::Yes;
                }
                if self.poll_browse_saves() { fx.invalidate(Provenance::Input); }
                if self.filter_panel.poll(&self.query.filters.facets) { fx.invalidate(Provenance::Input); }
                if let Some(receipt) = &self.receipt {
                    let result = match receipt.try_recv() { Ok(result) => result, Err(std::sync::mpsc::TryRecvError::Disconnected) => None, Err(std::sync::mpsc::TryRecvError::Empty) => return Handled::Yes };
                    self.receipt = None;
                    if let Some(answer) = result {
                        let initial = self.rows.is_empty() && self.query.tab == Tab::Items && !answer.page.rows.is_empty();
                        self.total = answer.page.total;
                        if self.page_size > 0 && self.page_start > 0 && self.page_start >= self.total {
                            // A deleted last page returns to the last surviving server page.
                            let last = (self.total.saturating_sub(1) / self.page_size) * self.page_size;
                            self.load_page(last, fx);
                            return Handled::Yes;
                        }
                        self.next = answer.page.next.filter(|next| self.page_end().is_none_or(|end| *next < end));
                        self.artwork.extend(answer.page.artwork); self.rows.extend(answer.page.rows);
                        for shelf in answer.shelves {
                            let start = self.rows.len(); let len = shelf.rows.len();
                            self.rows.extend(shelf.rows);
                            self.shelves.push(ShelfView { name: shelf.name, facet: shelf.facet, landscape: shelf.landscape, start, len, left: 0 });
                        }
                        if initial && cx.focus.current.is_none_or(|key| key.entry == self.entry && key.elem == TAB) {
                            fx.push(Fx::Deliver(MachineId::Instance(self.instance), Delivery::Screen(ScreenEvent::Enter(Enter::Fresh { focus: FocusTarget::Elem(self.key(CARD)) }))));
                            fx.remember(GRID, CARD);
                        }
                    } else { self.failed = true; }
                    fx.invalidate(Provenance::Input);
                }
            }
            ScreenEvent::FocusMoved { to, .. } => if self.menu == Menu::Filter {
                fx.invalidate(Provenance::Input);
            } else if let Some(index) = self.index(to.elem) {
                let row = self.shelf_index(index).unwrap_or(index / self.columns());
                if let Some(shelf)=self.shelves.get_mut(row) {
                    let col=index-shelf.start;
                    let visible=if shelf.landscape {4} else {6};
                    if col<shelf.left { shelf.left=col; }
                    else if col>=shelf.left+visible { shelf.left=col+1-visible; }
                }
                if row < self.top { self.top = row; }
                else if row >= self.top + self.visible_rows() { self.top = row + 1 - self.visible_rows(); }
                if index + self.columns() * 2 >= self.rows.len() { self.request(fx); }
                fx.invalidate(Provenance::Input);
            } else if (HEADING..HEADING+self.shelves.len() as u32).contains(&to.elem) {
                self.top = (to.elem-HEADING) as usize; fx.invalidate(Provenance::Input);
            },
            ScreenEvent::Activate(elem) => self.activate(*elem, fx),
            ScreenEvent::Input(input) if matches!(input.kind, InputKind::Key { key: Key::Back, edge: Edge::Down, .. }) => {
                if self.menu != Menu::Closed { self.close_menu(fx, false); }
                else { self.activate(BACK, fx); }
            }
            _ => return Handled::No,
        }
        Handled::Yes
    }
}

impl<H: SyncPlayLike> Focusable<H> for LibraryScreen {
    fn groups(&self, cx: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        let group = |id, kind, extent, len| GroupSpec { id, kind, extent, len, seat: Seat::Remembered, reachable: AxisMask::BOTH, edge: [EdgeRule::Geometric; 4], elem: ElemKind::Bare };
        if self.menu != Menu::Closed {
            let (kind, extent) = if self.menu == Menu::Filter { (GroupKind::Column, filters::PANEL) } else { (GroupKind::Free, Rect::FULL) };
            out.push(group(MENU, kind, extent, self.menu_len())); return;
        }
        out.push(group(HEADER, GroupKind::Row { wrap: false }, HEADER_RECT, self.header_keys(cx).len()));
        if !self.tool_keys().is_empty() { out.push(group(TOOLS, GroupKind::Row { wrap: false }, Rect::new(if self.page_controls() { 696.0 } else { 750.0 },208.0,if self.page_controls() { 635.0 } else { 475.0 },75.0),self.tool_keys().len())); }
        if !self.rows.is_empty() { out.push(group(GRID, GroupKind::Grid { cols: self.columns(), holes: &[] }, CARDS_CLIP, self.rows.len())); }
        if self.grid_controls() { out.push(group(ALPHA, GroupKind::Free, Rect::new(1862.0,340.0,35.0,729.0),LETTERS.len())); }
        let pager = self.pager_keys();
        if !pager.is_empty() { out.push(group(PAGER, GroupKind::Row { wrap: false }, Rect::new(922.9,self.bottom_pager_y().unwrap_or(1000.0),166.0,75.0),pager.len())); }
        let headings = self.shelves.iter().filter(|shelf| shelf.facet.is_some()).count();
        if headings > 0 { out.push(group(HEADINGS,GroupKind::Column,CARDS_CLIP,headings)); }
    }
    fn group_of(&self, elem: &u32, cx: &Cx<'_, H>) -> Option<GroupId> {
        self.rect(*elem, cx)?;
        Some(if self.menu != Menu::Closed { MENU } else if self.header_keys(cx).contains(elem) { HEADER }
            else if self.tool_keys().contains(elem) { TOOLS } else if self.pager_keys().contains(elem) { PAGER } else if self.index(*elem).is_some() { GRID }
            else if (HEADING..HEADING+self.shelves.len() as u32).contains(elem) { HEADINGS } else { ALPHA })
    }
    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, cx: &Cx<'_, H>) -> Step<u32> {
        if self.menu == Menu::Filter { return self.filter_view().neighbour(key, dir); }
        let Some(group) = self.group_of(&key.elem, cx) else { return Step::Edge };
        if group == GRID {
            let index = self.index(key.elem).unwrap_or(0);
            if let Some(at) = self.shelf_index(index) {
                let shelf = &self.shelves[at];
                let col = index-shelf.start;
                let target = match dir {
                    Dir::Left if col > 0 => Some(CARD+index as u32-1), Dir::Right if col+1<shelf.len => Some(CARD+index as u32+1),
                    Dir::Up if shelf.facet.is_some() => Some(HEADING+at as u32),
                    Dir::Up if at>0 => self.shelves.get(at-1).map(|row| CARD+(row.start+col.min(row.len-1)) as u32),
                    Dir::Down => self.shelves.get(at+1).map(|row| if row.facet.is_some() { HEADING+at as u32+1 } else { CARD+(row.start+col.min(row.len-1)) as u32 }), _ => None,
                };
                return target.map_or(Step::Edge,|elem| Step::Move(self.key(elem)));
            }
            return crate::ui::poster_grid::neighbour(index, self.rows.len(), self.columns(), dir).map_or(Step::Edge, |i| Step::Move(self.key(CARD + i as u32)));
        }
        if group == HEADINGS {
            let index = (key.elem-HEADING) as usize;
            let target = match dir {
                Dir::Down => self.shelves.get(index).map(|row| CARD+row.start as u32),
                Dir::Up if index>0 => self.shelves.get(index-1).map(|row| CARD+row.start as u32), _ => None,
            };
            return target.map_or(Step::Edge,|elem| Step::Move(self.key(elem)));
        }
        let keys = if group == HEADER { self.header_keys(cx) } else if group == TOOLS { self.tool_keys() }
            else if group == PAGER { self.pager_keys() } else if group == ALPHA { (LETTER..LETTER + LETTERS.len() as u32).collect() } else { (OPTION..OPTION+self.menu_len() as u32).collect() };
        let Some(index) = keys.iter().position(|elem| *elem == key.elem) else { return Step::Edge };
        let next = match (group == ALPHA || group == MENU, dir) { (true, Dir::Up) | (false, Dir::Left) => index.checked_sub(1),
            (true, Dir::Down) | (false, Dir::Right) => Some(index + 1), _ => None };
        next.and_then(|index| keys.get(index)).map_or(Step::Edge, |elem| Step::Move(self.key(*elem)))
    }
    fn place(&self, elem: &u32, cx: &Cx<'_, H>, _: At) -> Option<Placed> {
        if self.menu == Menu::Filter { return self.filter_view().place(*elem); }
        let rect = self.rect(*elem, cx)?;
        let clip = if self.index(*elem).is_some() { CARDS_CLIP } else if (TAB..TAB + self.tabs().len() as u32).contains(elem) { self.tab_track(cx) } else { Rect::FULL };
        Some(Placed { rect, rest_rect: rect, clip, index: self.index(*elem).map(|i| i as u32) })
    }
    fn reconcile(&self, want: FocusKey<u32>, cx: &Cx<'_, H>) -> FocusKey<u32> {
        if self.rect(want.elem, cx).is_some() { return self.key(want.elem); }
        if self.menu == Menu::Filter { return self.key(self.filter_view().first()); }
        if want.elem == PLAYER { return self.key(SEARCH); }
        self.key(if self.menu != Menu::Closed { OPTION } else if self.rows.is_empty() { TAB + self.tab_index() as u32 } else { CARD })
    }
    fn seat(&self, group: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(if group == GRID { CARD + self.visible().0 as u32 } else if group == HEADER { TAB + self.tab_index() as u32 }
            else if group == TOOLS { self.tool_keys().first().copied().unwrap_or(TAB) } else if group == PAGER { self.pager_keys().first().copied().unwrap_or(CARD) } else if group == ALPHA { LETTER } else if group == HEADINGS { HEADING+self.top as u32 } else if self.menu == Menu::Filter { self.filter_view().first() } else { OPTION })
    }
}

fn text(p: Painter, measure: &dyn nj_machine::machine::Measure, frame: Rect, value: &str, size: i32, ink: [f32;4], centered: bool) {
    let label = measure.fit_line(value, frame.w, size, false);
    Label::new(label.as_ptr(), size, ink).h(if centered { HAlign::Center } else { HAlign::Left }).draw(p, frame);
}

impl<H: MetadataLike + SyncPlayLike> Screen<H> for LibraryScreen {
    fn name(&self) -> &'static str { "video_library" }
    fn state(&self) -> &dyn LogicalState { self }
    fn crumb(&self, _: &Cx<'_, H>) -> Option<std::borrow::Cow<'_, str>> { None }
    fn prepare(&mut self, _: &mut crate::ui::frame::Budget, _: &Cx<'_, H>) {}
    fn render(&self) -> RenderStrategy { RenderStrategy::Page }
    fn draw(&mut self, f: &mut DrawFrame<'_, '_, H>) {
        let p = f.painter.alpha(f.page_alpha);
        let focused = f.focus.current.filter(|key| key.entry == self.entry).map(|key| key.elem);
        if self.menu == Menu::View {
            p.rrect(Rect::FULL, 0.0, 0.0, theme::JELLYFIN_ACTION_BACKGROUND);
            let back = Rect::new(30.0, 29.0, 56.0, 56.0);
            icons::draw(p, Icon::ChevronLeft, back.inset(12.0), theme::JELLYFIN_CARD_TITLE);
            f.stop(p, Stop { key: self.key(DISMISS), rect: back, rest_rect: back, clip: Rect::FULL,
                hover: Hover::Ignore, activate: Activate::Direct });
            for (index, view) in ViewMode::ALL.into_iter().enumerate() {
                let elem = OPTION + index as u32;
                let rect = self.rect(elem, f.cx).unwrap();
                widgets::draw_tv_view_option(p, f.measure, rect, view.label(), focused == Some(elem), self.view == view);
                f.stop(p, Stop { key: self.key(elem), rect, rest_rect: rect, clip: Rect::FULL,
                    hover: Hover::Focus, activate: Activate::Direct });
            }
            return;
        }
        p.rrect(Rect::FULL, 0.0, 0.0, theme::JELLYFIN_MOVIE_BACKGROUND);
        widgets::draw_tv_page_header(p, f.measure, HEADER_RECT, &self.library.name, Rect::new(219.0, 0.0, 232.0, 117.0), theme::size::HEADLINE);
        for (elem, icon) in [(BACK, Icon::BackArrow), (HOME, Icon::Home), (GROUP, Icon::SyncPlayGroup), (PLAY, Icon::Play), (SHUFFLE, Icon::Shuffle), (VIEW, Icon::MusicGrid), (SORT, Icon::AlbumSort), (FILTER, Icon::Filter)] {
            if let Some(rect) = self.rect(elem, f.cx) {
                let active = focused == Some(elem) || (elem == GROUP && H::syncplay(f.cx).member.is_some())
                    || (elem == FILTER && self.query.filters.active());
                icons::draw(p, icon, Rect::new(rect.cx()-19.0, rect.cy()-19.0, 38.0, 38.0), if active { theme::JELLYFIN_HEADER_ACTIVE } else { theme::JELLYFIN_CARD_TITLE });
            }
        }
        {
            if let Some(rect) = self.rect(PLAYER, f.cx) {
                widgets::TvLibraryChrome::draw_audio_player(p, rect, focused == Some(PLAYER));
            }
            widgets::TvLibraryChrome::draw(H::detail_chrome(f.cx), p, [Rect::new(1583.0,22.0,75.0,75.0),Rect::new(1673.0,22.0,75.0,75.0),Rect::new(1758.0,22.0,119.0,75.0)], [focused == Some(SEARCH),focused == Some(ACCOUNT)],38.0,theme::size::LABEL);
        }
        {
            let _clip = f.clip(p, self.tab_track(f.cx));
            for (index, rect) in self.tab_frames(f.measure, self.tab_track(f.cx)).into_iter().enumerate() {
                let focus = focused == Some(TAB + index as u32);
                let selected = index == self.tab_index();
                let size=if focus {theme::size::HEADLINE} else {theme::size::LABEL};
                let ink=if focus {theme::JELLYFIN_HEADER_ACTIVE} else if selected {theme::TINT_WHITE} else {theme::JELLYFIN_CARD_CAPTION};
                let label=f.measure.fit_line(self.tab_label(self.tabs()[index]),rect.w,size,true);
                Label::new(label.as_ptr(),size,ink).h(HAlign::Center).bold().draw(p,rect);
            }
        }
        let (range_start, range_end) = self.page_range();
        let count = msg::music_artist_range(&range_start.to_string(), &range_end.to_string(), &self.total.to_string());
        if self.grid_controls() { text(p, f.measure, Rect::new(if self.page_controls() {589.3} else {680.0},208.0,105.0,75.0), &count, theme::size::LABEL, theme::JELLYFIN_CARD_TITLE, true); }
        for (elem, icon) in [(PREVIOUS_PAGE, Icon::BackArrow), (NEXT_PAGE, Icon::ForwardArrow), (PREVIOUS_BOTTOM, Icon::BackArrow), (NEXT_BOTTOM, Icon::ForwardArrow)] {
            if let Some(rect) = self.pager_rect(elem) {
                let ink = if focused == Some(elem) { theme::JELLYFIN_HEADER_ACTIVE }
                    else if self.pager_enabled(elem) { theme::JELLYFIN_CARD_TITLE }
                    else { theme::dim(theme::JELLYFIN_CARD_TITLE, 0.35) };
                icons::draw(p, icon, Rect::new(rect.cx()-19.0,rect.cy()-19.0,38.0,38.0), ink);
            }
        }
        if let Some(y) = self.bottom_pager_y() { text(p, f.measure, Rect::new(815.0,y,105.0,75.0), &count, theme::size::LABEL, theme::JELLYFIN_CARD_TITLE, true); }
        let (first,last) = self.visible();
        for (index,shelf) in self.shelves.iter().enumerate().skip(self.top).take(2) {
            text(p,f.measure,self.heading_rect(index),&shelf.name,theme::size::DISPLAY,if focused==Some(HEADING+index as u32) { theme::JELLYFIN_HEADER_ACTIVE } else { theme::JELLYFIN_CARD_TITLE },false);
        }
        {
            let _clip = f.clip(p, CARDS_CLIP);
            for index in first..last {
                let row = &self.rows[index]; let rect = self.card_rect(index); let active = focused == Some(CARD + index as u32);
                let view = if self.shelf_mode() || self.query.tab == Tab::Upcoming { ViewMode::Poster } else { self.view };
                let artwork = self.artwork.get(&row.rating_key);
                let key = match view {
                    ViewMode::Banner => artwork.and_then(|art| (!art.banner.is_empty()).then_some(art.banner.as_str())).unwrap_or(&row.thumb),
                    ViewMode::Thumb | ViewMode::ThumbCard => artwork.and_then(|art| (!art.landscape.is_empty()).then_some(art.landscape.as_str())).unwrap_or(&row.thumb),
                    _ => &row.thumb,
                };
                let icon = Some(if matches!(row.kind.as_str(), "show" | "episode") { Icon::LibraryTv } else { Icon::LibraryMovie });
                let watched = row.view_count > 0;
                let visual = if active && view == ViewMode::List { rect.scaled(1.025) } else { rect };
                let art_rect = if view == ViewMode::List {
                    let scale = if active { 1.025 } else { 1.0 };
                    Rect::new(visual.x + 13.5 * scale, visual.y + 6.75 * scale, 108.0 * scale, 108.0 * scale)
                } else { rect };
                let art = widgets::Art::Jellyfin { sid: self.library.sid.raw(), key, res: (art_rect.w as i32, art_rect.h as i32), title: &row.title,
                    fallback: widgets::JellyfinCard::Media { icon, watched } };
                let title = if row.kind == "episode" && !row.grandparent_title.is_empty() { &row.grandparent_title } else { &row.title };
                let caption = if row.kind == "episode" { format!("{} - {}", crate::ui::fmt::episode_address(row.parent_index,row.index),row.title) }
                    else if row.year > 0 { row.year.to_string() } else { String::new() };
                match view {
                    ViewMode::List => {
                        if active { p.rrect(visual, 5.0, 5.0, theme::JELLYFIN_DETAIL_PLACEHOLDER); }
                        widgets::card(p, art_rect, art, 4.0, false, 1.0, 0.0);
                        let scale = if active { 1.025 } else { 1.0 };
                        let mut right = visual.x + visual.w - 34.0 * scale;
                        let ink = if active { theme::JELLYFIN_CARD_TITLE } else { theme::JELLYFIN_CARD_CAPTION };
                        if artwork.is_some_and(|art| art.has_subtitles) {
                            let badge = Rect::new(right - 60.0 * scale, visual.cy() - 20.0 * scale, 60.0 * scale, 40.0 * scale);
                            widgets::draw_tv_media_badge(p, f.measure, badge, "CC");
                            right = badge.x - 28.0 * scale;
                        }
                        if row.kind != "show" && row.duration > 0 {
                            let duration = crate::ui::fmt::jellyfin_video_runtime(row.duration);
                            let width = f.measure.width_str(&duration, theme::size::LABEL, false);
                            text(p, f.measure, Rect::new(right - width, visual.y, width + 1.0, visual.h),
                                &duration, theme::size::LABEL, ink, false);
                            right -= width + 28.0;
                        }
                        let x = art_rect.x + art_rect.w + 20.25 * scale;
                        let width = (right - x).max(1.0);
                        if row.kind == "episode" {
                            let label = Rect::new(x, visual.y + 22.0, width, 39.0);
                            text(p, f.measure, label, title, theme::size::LABEL, theme::JELLYFIN_CARD_TITLE, false);
                            text(p, f.measure, Rect::new(x, label.y + 39.0, width, 36.0), &caption,
                                theme::size::CAPTION, theme::JELLYFIN_CARD_CAPTION, false);
                        } else {
                            text(p, f.measure, Rect::new(x, visual.y, width, visual.h), &row.title,
                                theme::size::LABEL, theme::JELLYFIN_CARD_TITLE, false);
                        }
                    }
                    ViewMode::PosterCard | ViewMode::ThumbCard => {
                        let panel = Rect::new(rect.x - 13.0, rect.y - 13.0, rect.w + 26.0, rect.h + 116.0);
                        p.rrect(panel, 18.0, 18.0, if active { theme::JELLYFIN_HEADER_ACTIVE } else { theme::JELLYFIN_HEADER });
                        widgets::card(p, rect, art, 5.0, false, 1.0, 0.0);
                        let ink = if active { theme::TINT_WHITE } else { theme::JELLYFIN_CARD_TITLE };
                        let label = Rect::new(rect.x + 8.0, rect.y + rect.h + 8.0, rect.w - 16.0, 39.0);
                        text(p, f.measure, label, title, theme::size::LABEL, ink, true);
                        text(p, f.measure, Rect::new(label.x, label.y + label.h, label.w, 30.0), &caption,
                            theme::size::CAPTION, if active { ink } else { theme::JELLYFIN_CARD_CAPTION }, true);
                    }
                    ViewMode::Banner => crate::ui::card_row::draw_webos_tile(p, art, rect, active, None),
                    ViewMode::Poster | ViewMode::Thumb => {
                        crate::ui::card_row::draw_webos_tile(p, art, rect, active, None);
                        crate::ui::card_row::draw_webos_tile_labels(p, rect, title, &caption, f.measure);
                    }
                }
                if row.kind == "show" { widgets::draw_tv_remaining_count(p, f.measure, art_rect, row.leaf_count.saturating_sub(row.viewed_leaf_count)); }
            }
        }
        let (queue_loading, queue_failed) = H::video_shuffle_status(f.cx, self.library.sid, &self.library.section.to_string());
        if queue_loading || queue_failed {
            let label = if queue_loading { msg::jellyfin_detail_shuffle_loading() } else { msg::jellyfin_detail_shuffle_failed() };
            text(p,f.measure,Rect::new(540.0,130.0,840.0,55.0),label,theme::size::LABEL,theme::JELLYFIN_CARD_TITLE,true);
        } else if self.save_failed {
            text(p, f.measure, Rect::new(540.0, 130.0, 840.0, 55.0), msg::settings_playback_save_failed(),
                theme::size::LABEL, theme::JELLYFIN_CARD_TITLE, true);
        }
        if self.failed && !self.rows.is_empty() {
            text(p,f.measure,Rect::new(810.0,540.0,300.0,82.0),msg::jellyfin_library_retry(),theme::size::BODY,theme::JELLYFIN_HEADER_ACTIVE,true);
        }
        if self.rows.is_empty() {
            let label = if self.failed { msg::jellyfin_library_retry() } else if self.receipt.is_some() { msg::browse_library_loading() } else { msg::jellyfin_library_empty() };
            text(p,f.measure,Rect::new(700.0,500.0,520.0,150.0),label,theme::size::BODY,theme::JELLYFIN_CARD_TITLE,true);
        } else if self.grid_controls() && !self.page_controls() && self.next.is_none() && self.rows.len() <= self.columns() * self.visible_rows() {
            let geometry = self.geometry();
            let rows = self.rows.len().div_ceil(geometry.columns);
            let bottom_gap = if self.view == ViewMode::List { 20.0 } else { 0.0 };
            let y = (geometry.y + rows as f32 * geometry.pitch_y + bottom_gap).min(1025.0);
            text(p,f.measure,Rect::new(790.0,y,340.0,55.0),&count,theme::size::LABEL,theme::JELLYFIN_CARD_TITLE,true);
        }
        for (index, letter) in LETTERS.iter().enumerate().filter(|_| self.grid_controls()) {
            let frame = Rect::new(1862.0,340.0+index as f32*27.0,35.0,27.0);
            text(p,f.measure,frame,&(*letter as char).to_string(),theme::size::CAPTION,if focused==Some(LETTER+index as u32) { theme::JELLYFIN_HEADER_ACTIVE } else { theme::JELLYFIN_CARD_CAPTION },true);
        }
        let keys = if self.menu == Menu::Closed {
            let mut keys = self.header_keys(f.cx); keys.extend(self.tool_keys()); keys.extend(self.pager_keys()); keys.extend((first..last).map(|i| CARD+i as u32)); if self.grid_controls() { keys.extend(LETTER..LETTER+LETTERS.len() as u32); }
            keys.extend(self.shelves.iter().enumerate().skip(self.top).take(2).filter(|(_, shelf)| shelf.facet.is_some()).map(|(index,_)| HEADING+index as u32)); keys
        } else {
            p.rrect(Rect::FULL,0.0,0.0,theme::scrim_black(0.65));
            if self.menu == Menu::Filter {
                f.stop(p, Stop { key: self.key(DISMISS), rect: Rect::FULL, rest_rect: Rect::FULL, clip: Rect::FULL,
                    hover: Hover::Ignore, activate: Activate::Direct });
                f.stop(p, Stop { key: self.key(PANEL_BACKGROUND), rect:filters::PANEL, rest_rect:filters::PANEL, clip:filters::PANEL,
                    hover: Hover::Ignore, activate:Activate::Direct });
                self.filter_view().draw(f, p);
            } else if self.menu == Menu::Sort {
                let panel = self.sort_panel();
                p.rrect(panel, 4.0, 4.0, theme::JELLYFIN_ACTION_BACKGROUND);
                f.stop(p, Stop { key: self.key(DISMISS), rect: Rect::FULL, rest_rect: Rect::FULL, clip: Rect::FULL,
                    hover: Hover::Ignore, activate: Activate::Direct });
                f.stop(p, Stop { key: self.key(PANEL_BACKGROUND), rect:panel, rest_rect:panel, clip:panel,
                    hover: Hover::Ignore, activate:Activate::Direct });
                let headings = [(msg::music_album_order_sort_by(), panel.y + 46.0),
                    (msg::music_album_order_direction(), self.sort_row(self.sort_options().len()).y - 70.0)];
                for (title, y) in headings {
                    let frame = Rect::new(panel.x + 40.0, y, panel.w - 52.0, 42.0);
                    let size = [theme::size::DISPLAY, theme::size::TITLE, theme::size::HEADLINE, theme::size::BODY]
                        .into_iter().find(|&size| f.measure.width_str(title, size, false) <= frame.w).unwrap_or(theme::size::LABEL);
                    text(p, f.measure, frame, title, size, theme::JELLYFIN_CARD_TITLE, false);
                }
                for index in 0..self.menu_len() {
                    let selected = self.sort_options().get(index).map_or_else(
                        || self.query.descending == (index == self.sort_options().len() + 1), |sort| *sort == self.query.sort);
                    widgets::draw_tv_sort_radio(p, f.measure, self.sort_row(index), self.menu_label(index),
                        focused == Some(OPTION + index as u32), selected);
                }

            }
            if self.menu == Menu::Filter { Vec::new() } else { (OPTION..OPTION+self.menu_len() as u32).collect() }
        };
        for elem in keys { if let Some(placed)=<Self as Focusable<H>>::place(self,&elem,f.cx,At::Drawn) {
            f.stop(p,Stop { key:self.key(elem),rect:placed.rect,rest_rect:placed.rest_rect,clip:placed.clip,hover:Hover::Focus,activate:Activate::Direct });
        } }
    }
}
