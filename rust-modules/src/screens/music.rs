//! Native navigation for Jellyfin music libraries.

use std::borrow::Cow;
use std::convert::Infallible;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use crate::catalog::ServerId;
use crate::jf::favorites::MusicGroup;
use crate::jf::music::{self, AlbumFilter, Category, Listing};
use crate::player::music::{Error as AudioError, Phase as AudioPhase, Repeat, Snapshot};
use crate::screens::registry::{AppFx, AppLike, ContentReq, HomeTab, PlayerLike, BAND};
use crate::ui::consts;
use crate::ui::form::{Form, FormSection, FormTable, RowKey, RowKind};
use crate::ui::frame::Budget;
use crate::ui::icons::Icon;
use crate::ui::label::HAlign;
use crate::ui::route_screen::{RouteGround, RouteLayout};
use crate::ui::screen::{At, Dir, DrawFrame, Enter, FocusTarget, Focusable, GroupSpec, Part, Placed,
    RenderStrategy, Screen, ScreenEvent, Step};
use crate::ui::table::Row;
use crate::ui::table_screen::{Header, TableScreen};
use crate::ui::text_view::TextView;
use crate::ui::{theme, widgets, Rect};
use nj_machine::machine::{Canon, Cx, Delivery, Edge, Effects, EntryId, FocusKey, Fx, GroupId,
    Handled, InputKind, InstanceId, Key, LogicalState, Machine, MachineId, TextEdit};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;

#[path = "music_controls.rs"]
mod controls;
#[path = "music_queue_panel.rs"]
mod queue_panel;
#[path = "music_library_tabs.rs"]
mod library_tabs;
#[path = "music_library_search.rs"]
mod library_search;
#[path = "music_album_grid.rs"]
mod album_grid;
#[path = "music_lyrics.rs"]
pub(crate) mod lyrics;
#[path = "music_queue_menu.rs"]
pub(crate) mod queue_menu;
#[path = "music_album_detail.rs"]
mod album_detail;
#[path = "music_album_tools.rs"]
mod album_tools;
#[path = "music_album_filters.rs"]
mod album_filters;
#[path = "music_suggestions.rs"]
mod suggestions;

pub(crate) const NAME: &str = "music";
pub(crate) const SHAPE: &str = "Music{page:MusicPage,group_access:bool,group_member:bool,busy:bool,failed:bool,changed:bool,next:u64,total:opt<u64>,rows:[MusicRow],sel:u32,scroll:f32,player_available:bool,queue_len:u64,current_song:opt<MusicRow>,song_favorite:opt<bool>,song_favorite_read:bool,song_favorite_write:opt<u64>,playing:opt<{phase:u8,paused:bool,position:u64,seekable:bool,pcm:if_active<{codec:str,rate:u32,channels:u8,bits:u8}>,queue:{index:u64,len:u64,shuffle:bool,repeat:u8,loading:bool,failed:bool}}>,queue_panel:{top:u64,len:u64,current:u64,revision:u64},category_queries:[{sort:u8,descending:bool,favorites:bool,initial:u8,facets:[[str];4],random_seed:u64};4],artist_views:[u8;3],album_menu:u8,category_facets:[{available:opt<u64>,loading:bool,failed:bool,expanded:u8};4],suggestions:{shelves:[{left:u64,next_key:u32,attempted:opt<u64>,loading:bool,published:bool,failed:bool,cards:[{key:u32,album:bool,row:MusicRow}]};3],scroll:u64,revision:u64},parent_detail:opt<{row:MusicRow,aspect:opt<f64bits>,genres:[str],favorite:bool,artist:opt<{id:u64,name:str}>,can_edit:bool}>,refreshing_playlist:opt<u64>,playlist_revision:u64,album_more_open:bool,favorite_pending:bool,favorite_failed:bool,search:opt<{draft:str,caret:u64,term:str,delay:u32,editing:bool,next_key:u32,top:u8,shelves:[{next:u64,loading:bool,failed:bool,left:u64,shape:u8,rows:[{key:u32,row:MusicRow,aspect:opt<f64bits>,year:opt<i64>}]};4]}>,playback_skip:(u8,u8)};MusicPage{Libraries,Categories{library:i64,name:str},List{library:i64,listing:MusicListing,name:str},Track{row:MusicRow,source:MusicListing},Playing(MusicRow),Search{library:i64,name:str},PlaylistEditor{intent:Edit{playlist:i64,name:str}|Add{song:i64}|SaveQueue{songs:[i64]}|Delete{playlist:i64,name:str}},Lyrics,QueueMenu};MusicListing{Libraries,Category{library:i64,kind:u8},Albums{library:i64,filter:u8,id:i64},AlbumTracks(i64),PlaylistTracks(i64),Favorites{group:u8},ArtistAlbums(i64),InstantMix,ArtistTracks{artist:i64,library:opt<i64>,album_artist:bool}};MusicRow{id:i64,position:u64,name:str,artwork:str,artist:str,album:str,duration:i64,disc:opt<i64>,track:opt<i64>}";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Libraries,
    Categories { library: i64, name: String },
    List { library: i64, listing: Listing, name: String },
    Track { row: Box<music::Row>, source: Listing },
    Playing(Box<music::Row>),
    Search { library: i64, name: String },
    PlaylistEditor(crate::jf::playlists::AudioIntent),
    Lyrics,
    QueueMenu,
}

fn category_title(category: Category) -> &'static str {
    match category {
        Category::Albums => msg::music_albums(),
        Category::Artists => msg::music_artists(),
        Category::AlbumArtists => msg::music_album_artists(),
        Category::Tracks => msg::music_tracks(),
        Category::Playlists => msg::music_playlists(),
        Category::Genres => msg::music_genres(),
        Category::Suggestions => msg::music_suggestions(),
    }
}

impl Page {
    /// Favorite music belongs to the viewer and can span libraries.
    pub(crate) fn favorites(group: MusicGroup, name: String) -> Self {
        Self::List { library: 0, listing: Listing::Favorites(group), name }
    }

    fn listing(&self) -> Option<Listing> {
        match self {
            Self::Libraries => Some(Listing::Libraries),
            Self::List { listing, .. } => Some(*listing),
            Self::Categories { library, .. } => Some(Listing::Category { library: *library, category: Category::Albums }),
            Self::Track { .. } | Self::Playing(_) | Self::Search { .. } | Self::PlaylistEditor(_) | Self::Lyrics | Self::QueueMenu => None,
        }
    }

    pub(crate) fn library_root(&self) -> Option<i64> {
        let Listing::Category { library, .. } = self.listing()? else { return None; };
        Some(library)
    }

    pub(crate) fn album_root(&self) -> Option<i64> {
        let Listing::AlbumTracks(album) = self.listing()? else { return None; };
        Some(album)
    }

    pub(crate) fn artist_source(&self) -> Option<Listing> {
        let (artist, library, album_artist) = match self.listing()? {
            Listing::ArtistAlbums(artist) => (artist, None, false),
            Listing::Albums { library, filter: AlbumFilter::Artist(artist) } => (artist, Some(library), false),
            Listing::Albums { library, filter: AlbumFilter::AlbumArtist(artist) } => (artist, Some(library), true),
            _ => return None,
        };
        Some(Listing::ArtistTracks { artist, library, album_artist })
    }

    pub(crate) fn item_menu(&self, row: &music::Row) -> Option<(MusicGroup, Listing)> {
        if let Some(listing) = self.listing().filter(|listing| listing.is_track_list()) {
            return Some((MusicGroup::Songs, listing));
        }
        let destination = self.open(row)?;
        if let Some(album) = destination.album_root() {
            return Some((MusicGroup::Albums, Listing::AlbumTracks(album)));
        }
        if let Some(playlist) = destination.playlist_root() {
            return Some((MusicGroup::Playlists, Listing::PlaylistTracks(playlist)));
        }
        destination.artist_source().map(|listing| (MusicGroup::Artists, listing))
    }

    pub(crate) fn playlist_root(&self) -> Option<i64> {
        let Listing::PlaylistTracks(playlist) = self.listing()? else { return None; };
        Some(playlist)
    }

    fn song_library(&self) -> Option<i64> {
        let Listing::Category { library, category: Category::Tracks } = self.listing()? else { return None; };
        Some(library)
    }

    pub(crate) fn uses_tv_header(&self) -> bool {
        matches!(self, Self::Search { .. } | Self::Playing(_) | Self::Lyrics | Self::QueueMenu) ||
            matches!(self.listing(), Some(Listing::Category { .. } | Listing::AlbumTracks(_) | Listing::PlaylistTracks(_)))
            || self.artist_source().is_some()
    }

    fn title(&self) -> &str {
        match self {
            Self::Libraries => msg::music_title(),
            Self::Categories { name, .. } | Self::List { name, .. } | Self::Search { name, .. } => name,
            Self::Track { row, .. } | Self::Playing(row) => &row.name,
            Self::PlaylistEditor(_) => msg::jellyfin_playlist_title(),
            Self::Lyrics => msg::music_lyrics(),
            Self::QueueMenu => msg::music_queue_more(),
        }
    }

    pub(crate) fn open(&self, row: &music::Row) -> Option<Self> {
        let name = row.name.clone();
        let library = match *self {
            Self::Libraries => return Some(Self::Categories { library: row.id, name }),
            Self::Categories { library, .. } | Self::List { library, .. } => library,
            _ => return None,
        };
        let listing = self.listing()?;
        let album_filter = |filter| Listing::Albums { library, filter };
        let listing = match listing {
            Listing::Category { category, .. } => match category {
                Category::Albums => Listing::AlbumTracks(row.id),
                Category::Artists => album_filter(AlbumFilter::Artist(row.id)),
                Category::AlbumArtists => album_filter(AlbumFilter::AlbumArtist(row.id)),
                Category::Playlists => Listing::PlaylistTracks(row.id),
                Category::Genres => album_filter(AlbumFilter::Genre(row.id)),
                Category::Suggestions => return None,
                Category::Tracks => return Some(Self::Track { row: Box::new(row.clone()), source: listing }),
            },
            Listing::Albums { .. } | Listing::ArtistAlbums(_) | Listing::Favorites(MusicGroup::Albums) =>
                Listing::AlbumTracks(row.id),
            Listing::Favorites(MusicGroup::Artists) => Listing::ArtistAlbums(row.id),
            Listing::Favorites(MusicGroup::Playlists) => Listing::PlaylistTracks(row.id),
            Listing::Favorites(MusicGroup::Songs) =>
                return Some(Self::Track { row: Box::new(row.clone()), source: listing }),
            Listing::AlbumTracks(_) | Listing::PlaylistTracks(_) | Listing::ArtistTracks { .. } => return Some(Self::Track { row: Box::new(row.clone()), source: listing }),
            Listing::Libraries | Listing::InstantMix => return None,
        };
        Some(Self::List { library, listing, name })
    }
}

pub(super) fn write_row(c: &mut Canon, row: &music::Row) {
    c.u64(row.id as u64).u64(row.position as u64).str(&row.name).str(&row.artwork)
        .str(&row.artist).str(&row.album).u64(row.duration_ms as u64);
    for value in [row.disc, row.track] {
        c.bool(value.is_some());
        if let Some(value) = value { c.u64(value as u64); }
    }
}

pub(super) fn write_listing(c: &mut Canon, listing: Listing) {
    match listing {
        Listing::Libraries => { c.u8(0); }
        Listing::Category { library, category } => { c.u8(1).u64(library as u64).u8(category as u8); }
        Listing::Albums { library, filter } => {
            let (tag, id) = match filter {
                AlbumFilter::Artist(id) => (0, id),
                AlbumFilter::AlbumArtist(id) => (1, id),
                AlbumFilter::Genre(id) => (2, id),
            };
            c.u8(2).u64(library as u64).u8(tag).u64(id as u64);
        }
        Listing::AlbumTracks(id) => { c.u8(3).u64(id as u64); }
        Listing::PlaylistTracks(id) => { c.u8(4).u64(id as u64); }
        Listing::Favorites(group) => { c.u8(5).u8(group as u8); }
        Listing::ArtistAlbums(id) => { c.u8(6).u64(id as u64); }
        Listing::InstantMix => { c.u8(7); }
        Listing::ArtistTracks { artist, library, album_artist } => {
            c.u8(8).u64(artist as u64).bool(library.is_some());
            if let Some(library) = library { c.u64(library as u64); }
            c.bool(album_artist);
        }
    }
}

pub(super) fn write_query(c: &mut Canon, query: &music::AlbumQuery) {
    let initial = match query.initial {
        None => 0,
        Some(music::AlbumInitial::BeforeA) => b'#',
        Some(music::AlbumInitial::Letter(letter)) => letter as u8,
    };
    c.u8(query.sort as u8).bool(query.descending).bool(query.favorites).u8(initial);
    query.facets.write(c);
    c.u64(query.random_seed);
}

impl LogicalState for Page {
    fn probe(&self, out: &mut String) {
        out.push_str(match self {
            Self::Libraries => "libraries",
            Self::Categories { .. } => "albums",
            Self::List { listing: Listing::Category { category, .. }, .. } => match category {
                Category::Albums => "albums",
                Category::Artists => "artists",
                Category::AlbumArtists => "album-artists",
                Category::Tracks => "songs",
                Category::Playlists => "playlists",
                Category::Genres => "genres",
                Category::Suggestions => "suggestions",
            },
            Self::List { listing: Listing::Albums { .. } | Listing::ArtistAlbums(_), .. } => "filtered-albums",
            Self::List { listing: Listing::Favorites(group), .. } => match group {
                MusicGroup::Artists => "favorite-artists",
                MusicGroup::Albums => "favorite-albums",
                MusicGroup::Songs => "favorite-songs",
                MusicGroup::Playlists => "favorite-playlists",
            },
            Self::List { listing: Listing::AlbumTracks(_), .. } => "album-songs",
            Self::List { listing: Listing::PlaylistTracks(_), .. } => "playlist-songs",
            Self::List { listing: Listing::Libraries, .. } => "libraries",
            Self::List { listing: Listing::InstantMix, .. } => "instant-mix",
            Self::List { listing: Listing::ArtistTracks { .. }, .. } => "artist-songs",
            Self::PlaylistEditor(_) => "playlist-editor",
            Self::Lyrics => "lyrics",
            Self::QueueMenu => "queue-menu",
            Self::Track { .. } => "song-info",
            Self::Playing(_) => "now-playing",
            Self::Search { .. } => "music-search",
        });
    }

    fn write(&self, c: &mut Canon) {
        match self {
            Self::Libraries => { c.u8(0); }
            Self::Categories { library, name } => { c.u8(1).u64(*library as u64).str(name); }
            Self::List { library, listing, name } => {
                c.u8(2).u64(*library as u64).str(name);
                write_listing(c, *listing);
            }
            Self::Track { row, source } => { c.u8(3); write_row(c, row); write_listing(c, *source); }
            Self::Playing(row) => { c.u8(4); write_row(c, row); }
            Self::Search { library, name } => { c.u8(5).u64(*library as u64).str(name); }
            Self::Lyrics => { c.u8(7); }
            Self::QueueMenu => { c.u8(8); }
            Self::PlaylistEditor(intent) => {
                use crate::jf::playlists::AudioIntent;
                c.u8(6);
                match intent {
                    AudioIntent::Edit { playlist, name } => { c.u8(0).u64(*playlist as u64).str(name); }
                    AudioIntent::Delete { playlist, name } => { c.u8(3).u64(*playlist as u64).str(name); }
                    AudioIntent::Add { song } => { c.u8(1).u64(*song as u64); }
                    AudioIntent::SaveQueue { songs } => { c.u8(2).seq(songs.len()); for song in songs { c.u64(*song as u64); } }
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Item(usize), More, Back, Play, PlayTrackList, AlbumMix, AlbumShuffle, TrackListFavorite, AlbumMore, Pause, Stop, OpenPlayer,
    Previous, Next, SeekBack, SeekForward, Shuffle, Repeat, SongFavorite, Lyrics, SaveQueue, QueueMore, Append, AddPlaylist, Home, HeaderSearch, HeaderAccount,
}

type MusicForm = Form<Action, (), Infallible>;
type Rows = FormSection<Action, (), Infallible>;

const MORE: u32 = 1;
const BACK: u32 = 2;
const ROW_BASE: u32 = 3;
const TRANSPORT: u32 = BAND - 3;
const STOP: u32 = BAND - 2;
const NOW_PLAYING: u32 = BAND - 1;
const PREVIOUS: u32 = BAND - 4;
const NEXT: u32 = BAND - 5;
const SHUFFLE: u32 = BAND - 6;
const REPEAT: u32 = BAND - 7;
const APPEND: u32 = BAND - 8;
const HOME: u32 = BAND - 9;
const ALBUM_MIX: u32 = BAND - 10;
const ALBUM_SHUFFLE: u32 = BAND - 11;
const ALBUM_FAVORITE: u32 = BAND - 12;
const ALBUM_MORE: u32 = BAND - 16;
const ADD_PLAYLIST: u32 = BAND - 17;
const SONG_FAVORITE: u32 = BAND - 19;
const SEEK_BACK: u32 = BAND - 20;
const SEEK_FORWARD: u32 = BAND - 21;
const SAVE_QUEUE: u32 = BAND - 22;
const LYRICS: u32 = BAND - 23;
const QUEUE_MORE: u32 = BAND - 25;

const PLAYER_COVER: Rect = Rect::new(63.0, 216.0, 287.0, 430.0);
const PLAYER_TEXT: Rect = Rect::new(370.0, 300.0, 1490.0, 36.0);
const PLAYER_METER: Rect = Rect::new(464.5, 452.0, 1298.5, 5.0);
// The stock webOS NativeShell applies a larger TV type scale than browser TV mode.
const PLAYER_TYPE: i32 = 27;

pub(crate) struct MusicScreen {
    entry: EntryId,
    instance: InstanceId,
    sid: ServerId,
    binding: Option<music::Binding>,
    page: Page,
    group_access: bool,
    group_member: bool,
    rows: Vec<music::Row>,
    receipt: Option<Receiver<Option<music::BrowseReply>>>,
    parent_detail: Option<music::MusicParentDetail>,
    refreshing_playlist: Option<u64>,
    playlist_revision: u64,
    album_more_open: bool,
    favorite_receipt: Option<Receiver<Option<bool>>>,
    favorite_failed: bool,
    next: Option<usize>,
    total: Option<usize>,
    failed: bool,
    changed: bool,
    playing: Option<Snapshot>,
    current_song: Option<music::Row>,
    song_favorite: Option<bool>,
    song_favorite_read: Option<Receiver<Option<bool>>>,
    song_favorite_write: Option<(i64, Receiver<Option<bool>>)>,

    player_available: bool,
    queue_len: usize,
    player_status: String,
    queue_panel: queue_panel::QueuePanel,
    category_queries: [music::AlbumQuery; 4],
    artist_views: [music::ArtistView; 3],
    album_menu: Option<album_tools::Menu>,
    category_filters: [album_filters::Filters; 4],
    suggestions: suggestions::Shelves,
    search: Option<library_search::Search>,
    form: FormTable<Action, (), Infallible>,
    ground: RouteGround,
    ground_ready: bool,
}

impl MusicScreen {
    pub(crate) fn new(entry: EntryId, instance: InstanceId, sid: ServerId, page: Page, binding: Option<music::Binding>) -> Self {
        let page = match (page, binding) {
            (Page::Categories { library, name }, Some(binding)) => {
                let target = crate::jf::home_preferences::LandingTarget {
                    sid, binding, library, kind: crate::jf::home_preferences::LandingKind::Music,
                };
                match target.current().music_category().unwrap_or(Category::Albums) {
                    Category::Albums => Page::Categories { library, name },
                    category => Page::List { library, listing: Listing::Category { library, category }, name },
                }
            }
            (page, _) => page,
        };
        let changed = binding.is_none() || binding != music::binding(sid);
        let next = page.listing().filter(|_| !changed).map(|_| 0);
        let search = matches!(page, Page::Search { .. }).then(library_search::Search::default);
        let preferences = match (page.listing(), binding) {
            (Some(Listing::Category { library, .. }), Some(binding)) if !changed =>
                music::browse_preferences(sid, binding, library),
            _ => music::BrowsePreferences::default(),
        };
        let [albums, album_artists, artists] = preferences.queries;
        Self { entry, instance, sid, page, binding, group_access: false, group_member: false, rows: Vec::new(),
            receipt: None, parent_detail: None, refreshing_playlist: None, playlist_revision: crate::jf::playlists::audio_revision(), album_more_open: false, favorite_receipt: None, favorite_failed: false, next, total: None, failed: false, changed,
            playing: None, current_song: None, song_favorite: None, song_favorite_read: None, song_favorite_write: None, player_available: false, queue_len: 0, player_status: String::new(), queue_panel: Default::default(), category_queries: [albums, album_artists, artists, preferences.songs], artist_views: preferences.artist_views, album_menu: None,
            category_filters: Default::default(),
            suggestions: Default::default(), search,
            form: FormTable::new(BAND),
            ground: RouteGround::new(), ground_ready: false }
    }

    fn root(&self) -> bool { self.page == Page::Libraries }

    fn tabs(&self) -> Option<library_tabs::MusicTabs> {
        if self.changed { return None; }
        let Listing::Category { category, .. } = self.page.listing()? else { return None; };
        Some(library_tabs::MusicTabs { entry: self.entry, active: category, group_access: self.group_access, group_member: self.group_member, player_available: self.player_available })
    }

    fn select_category<H: AppLike>(&mut self, category: Category, fx: &mut Effects<'_, H>) {
        let Some(Listing::Category { library, category: active }) = self.page.listing() else { return; };
        if category == active { return; }
        let name = self.page.title().to_owned();
        self.page = Page::List { library, listing: Listing::Category { library, category }, name };
        self.reload(fx);
    }

    fn reload<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        self.rows.clear();
        self.receipt = None;
        self.next = Some(0);
        self.total = None;
        self.failed = false;
        self.request(fx);
        self.rebuild(None, false, fx);
    }

    fn album_tools(&self) -> Option<album_tools::AlbumTools<'_>> {
        let category = self.tabs()?.active;
        let index = category.browse_option_index()?;
        Some(album_tools::AlbumTools { entry: self.entry, category,
            query: &self.category_queries[index], filters: &self.category_filters[index],
            menu: self.album_menu, artist_view: self.artist_views.get(index).copied().unwrap_or_default(), count: self.total.map(|total| (self.rows.len(), total)) })
    }

    fn suggestions(&self) -> Option<suggestions::Suggestions<'_>> {
        (self.tabs()?.active == Category::Suggestions).then_some(suggestions::Suggestions {
            entry: self.entry, shelves: &self.suggestions,
        })
    }

    fn focus_on<H: AppLike>(&self, elem: u32, fx: &mut Effects<'_, H>) {
        fx.push(Fx::Deliver(MachineId::Instance(self.instance), Delivery::Screen(
            ScreenEvent::Enter(Enter::Fresh { focus: FocusTarget::Elem(FocusKey { entry: self.entry, elem }) }))));
        fx.invalidate(Provenance::Input);
    }

    fn retain_browse_preferences<H: AppLike>(&self, fx: &mut Effects<'_, H>) {
        let (Some(Listing::Category { library, category }), Some(binding)) = (self.page.listing(), self.binding) else { return; };
        let Some(index) = category.browse_option_index() else { return; };
        fx.push(Fx::App(AppFx::MusicSavePreferences { sid: self.sid, binding, library, category,
            query: self.category_queries[index].clone(), view: self.artist_views.get(index).copied().unwrap_or_default() }));
    }

    fn album_action<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) -> bool {
        let Some(tools) = self.album_tools() else { return false; };
        let index = tools.category.browse_option_index().expect("category toolbar");
        match tools.command(elem) {
            Some(album_tools::Command::Open(menu)) => {
                self.album_menu = Some(menu);
                if menu == album_tools::Menu::Filter { self.request_album_facets(fx); }
                if let Some(tools) = self.album_tools() { self.focus_on(tools.first_option(), fx); }
            }
            Some(album_tools::Command::Close) => {
                if let Some(menu) = self.album_menu.take() { self.focus_on(menu.opener(), fx); }
            }
            Some(album_tools::Command::Query(query, elem)) => {
                self.album_menu = None;
                if query != self.category_queries[index] {
                    self.category_queries[index] = query;
                    self.retain_browse_preferences(fx);
                    self.reload(fx);
                }
                self.focus_on(elem, fx);
            }
            Some(album_tools::Command::WholeLibrary { shuffle }) => {
                if let Some(library) = self.page.library_root() {
                    let placeholder = music::Row { id: library, name: self.page.title().to_owned(),
                        artwork: String::new(), artist: String::new(), album: String::new(), duration_ms: 0,
                        disc: None, track: None, position: 0 };
                    fx.push(Fx::App(AppFx::Content(ContentReq::MusicPlayWholeLibrary {
                        library, row: Box::new(placeholder), shuffle,
                    })));
                }
            }
            Some(album_tools::Command::View(view)) => {
                if self.artist_views[index] != view {
                    self.artist_views[index] = view;
                    self.retain_browse_preferences(fx);
                }
                if let Some(menu) = self.album_menu.take() { self.focus_on(menu.opener(), fx); }
            }
            Some(album_tools::Command::Filter(action)) => {
                if matches!(action, album_filters::Action::Retry) {
                    self.request_album_facets(fx);
                    if let Some(tools) = self.album_tools() { self.focus_on(tools.first_option(), fx); }
                } else if self.category_filters[index].apply(action, &mut self.category_queries[index]) {
                    self.retain_browse_preferences(fx);
                    self.reload(fx);
                } else {
                    fx.invalidate(Provenance::Input);
                }
            }
            None => return self.album_menu.is_some(),
        }
        true
    }

    fn is_playlist_detail(&self) -> bool {
        !self.changed && matches!(self.page.listing(), Some(Listing::PlaylistTracks(_)))
    }

    fn is_album_detail(&self) -> bool {
        !self.changed && matches!(self.page.listing(), Some(Listing::AlbumTracks(_)))
    }

    fn is_track_list_detail(&self) -> bool { self.is_album_detail() || self.is_playlist_detail() }

    fn is_artist_detail(&self) -> bool { !self.changed && self.page.artist_source().is_some() }

    fn is_parent_detail(&self) -> bool { self.is_track_list_detail() || self.is_artist_detail() }

    fn detail_view(&self) -> Option<album_detail::DetailView<'_>> {
        if !self.is_parent_detail() { return None; }
        let footer = self.form.index_of_key(RowKey(MORE)).map(|_| (MORE,
            if self.failed { msg::music_retry() } else { msg::music_load_more() }));
        Some(album_detail::DetailView { entry: self.entry, name: self.parent_detail.as_ref().map_or_else(|| self.page.title(), |detail| detail.row.name.as_str()),
            detail: self.parent_detail.as_ref(), kind: if self.is_playlist_detail() { album_detail::Kind::Playlist }
                else if self.is_artist_detail() { album_detail::Kind::Artist } else { album_detail::Kind::Album }, favorite_pending: self.favorite_receipt.is_some(),
            more_open: self.album_more_open, player_available: self.player_available, group_access: self.group_access, group_member: self.group_member, rows: &self.rows, total: self.total,
            selected: self.form.selected_key().map(|key| key.0), footer })
    }

    fn category_grid(&self) -> Option<album_grid::MusicGrid<'_>> {
        let category = self.tabs()?.active;
        let kind = if category == Category::Albums {
            album_grid::Kind::from_album_view(self.artist_views[0])
        } else if category.has_artist_options() {
            album_grid::Kind::from_artist_view(self.artist_views[category.browse_option_index()?])
        } else { album_grid::Kind::from_category(category)? };
        let footer = if self.form.index_of_key(RowKey(MORE)).is_some() {
            Some((MORE, if self.failed { msg::music_retry() } else { msg::music_load_more() }))
        } else if self.form.index_of_key(RowKey(BACK)).is_some() {
            Some((BACK, msg::music_back()))
        } else {
            None
        };
        Some(album_grid::MusicGrid { entry: self.entry, kind, rows: &self.rows,
            selected: self.form.selected_key().map(|key| key.0), footer,
            result_count: category.browse_option_index().and(self.total).map(|total| (self.rows.len(), total)) })
    }

    fn search_view(&self) -> Option<library_search::SearchView<'_>> {
        Some(library_search::SearchView { entry: self.entry, search: self.search.as_ref()?,
            actions: library_tabs::HeaderActions { group_access: self.group_access, group_member: self.group_member, player_available: self.player_available }, })
    }

    fn now_playing(&self) -> Option<&music::Row> {
        match (&self.page, self.changed) {
            (Page::Playing(row), false) => Some(self.current_song.as_ref().unwrap_or(row)),
            _ => None,
        }
    }

    fn artwork(&self) -> Option<&str> {
        if self.changed { return None; }
        if let Some(detail) = &self.parent_detail {
            return (!detail.row.artwork.is_empty()).then_some(detail.row.artwork.as_str());
        }
        let row = match (&self.page, self.form.selected_id()) {
            (Page::Track { row, .. }, _) => row.as_ref(),
            (_, Some(Action::Item(index))) => self.rows.get(*index)?,
            _ => return None,
        };
        (!row.artwork.is_empty()).then_some(row.artwork.as_str())
    }

    fn layout(&self) -> RouteLayout {
        if self.root() { RouteLayout::below_tab_bar() } else { RouteLayout::screen() }
    }

    fn status(&self) -> &str {
        if self.changed { msg::music_changed() }
        else if let Some(search) = &self.search { search.status() }
        else if matches!(self.page, Page::Playing(_)) { &self.player_status }
        else if self.receipt.is_some() { msg::music_loading() }
        else if self.favorite_failed { msg::music_favorite_failed() }
        else if self.failed { msg::music_failed() }
        else if self.page.listing().is_some() && self.rows.is_empty() && self.next.is_none() {
            if self.root() { msg::music_no_libraries() } else { msg::music_empty() }
        } else { "" }
    }

    fn view(&self) -> TableScreen<'_> {
        let title = if self.changed { msg::music_title() } else { self.current_song.as_ref().map_or_else(|| self.page.title(), |song| song.name.as_str()) };
        let title = if self.tabs().is_some() { "" } else { title };
        let view = TableScreen::new(Header::new(self.layout(), None, title, self.status()),
            &self.form.table, GroupId(0), self.entry).keyed(&self.form);
        if self.tabs().is_some() {
            let frame = view.table.frame;
            let top = frame.y.max(169.0);
            view.with_frame(Rect::new(frame.x, top, frame.w, frame.y + frame.h - top)).uncommitted(true)
        } else {
            view
        }
    }

    fn draw_now_playing<H: PlayerLike>(&self, f: &mut DrawFrame<'_, '_, H>, row: &music::Row) {
        let p = f.painter.alpha(f.page_alpha);
        let label = |text: &str, frame, bold, alignment| {
            let view = TextView::new(text, PLAYER_TYPE, theme::JELLYFIN_CARD_TITLE)
                .with_measure(f.measure).h(alignment).max_lines(1).break_long_words();
            let view = if bold { view.bold() } else { view };
            view.draw(p, frame);
        };
        let art_key = if self.binding == music::binding(self.sid) { row.artwork.as_str() } else { "" };
        let cover = widgets::Art::Jellyfin {
            sid: self.sid.raw(), key: art_key, res: (287, 430), title: &row.name,
            fallback: widgets::JellyfinCard::Media { icon: Some(Icon::LibraryMusic), watched: false },
        };
        widgets::card(p, PLAYER_COVER, cover, 4.0, false, 1.0, 0.0);
        for (index, text) in [row.name.as_str(), &row.album, &row.artist].into_iter().enumerate() {
            label(text, Rect::new(PLAYER_TEXT.x, PLAYER_TEXT.y + index as f32 * PLAYER_TEXT.h,
                PLAYER_TEXT.w, PLAYER_TEXT.h), index == 0, HAlign::Left);
        }
        if let Some(duration) = u64::try_from(row.duration_ms).ok().filter(|duration| *duration != 0) {
            let elapsed = self.playing.map_or(0, |state| state.position_ms).min(duration);
            let fraction = elapsed as f32 / duration as f32;
            let left = time(elapsed);
            let right = time(duration);
            label(&left, Rect::new(PLAYER_TEXT.x, 433.0, 86.0, 36.0), false, HAlign::Left);
            label(&right, Rect::new(PLAYER_METER.x + PLAYER_METER.w, 433.0, 94.0, 36.0), false, HAlign::Right);
            widgets::meter(p, PLAYER_METER, fraction, theme::JELLYFIN_HEADER_ACTIVE, theme::JELLYFIN_CARD_CAPTION);
            let thumb = Rect::new(PLAYER_METER.x + fraction * PLAYER_METER.w - 14.5, PLAYER_METER.cy() - 14.5, 29.0, 29.0);
            p.rrect(thumb, 14.5, 14.5, theme::JELLYFIN_HEADER_ACTIVE);
        }
        if !self.playing.is_some_and(|state| matches!(state.phase, AudioPhase::Active(_))) {
            label(self.status(), Rect::new(PLAYER_TEXT.x, 572.0, PLAYER_TEXT.w, 36.0), false, HAlign::Left);
        }
        let queue_status = self.playing.and_then(|state| {
            let queue = state.queue;
            if queue.loading { Some(Cow::Borrowed(msg::music_queue_loading())) }
            else if queue.failed { Some(Cow::Borrowed(msg::music_queue_failed())) }
            else { None }
        });
        if let Some(queue_status) = &queue_status {
            label(queue_status, Rect::new(PLAYER_TEXT.x, 608.0, PLAYER_TEXT.w, 36.0), false, HAlign::Left);
        }
        self.controls().draw(f, p);
        if self.binding == music::binding(self.sid) { self.queue_panel.draw(f, p, self.entry, self.sid); }
    }

    fn controls(&self) -> controls::MusicControls<'_> {
        controls::MusicControls::new(&self.form, self.entry, self.playing, &self.queue_panel, self.song_favorite, self.song_favorite_read.is_some() || self.song_favorite_write.is_some())
    }

    fn rows(&self) -> MusicForm {
        let mut section = FormSection::new("");
        let button = |section: Rows, action, key, row| {
            section.item_keyed(action, RowKey(key), RowKind::Button, (), row)
        };
        if !self.changed {
            match &self.page {
                Page::Track { row, .. } => {
                    let mut lines = Vec::new();
                    if !row.artist.is_empty() { lines.push((msg::music_artist(), row.artist.clone())); }
                    if !row.album.is_empty() { lines.push((msg::music_album(), row.album.clone())); }
                    if row.duration_ms > 0 {
                        let seconds = row.duration_ms / 1000;
                        lines.push((msg::music_duration(), format!("{}:{:02}", seconds / 60, seconds % 60)));
                    }
                    if let Some(disc) = row.disc { lines.push((msg::music_disc(), disc.to_string())); }
                    if let Some(track) = row.track { lines.push((msg::music_track(), track.to_string())); }
                    for (label, value) in lines { section = section.note(format!("{label}  {value}")); }
                    section = button(section, Action::Play, TRANSPORT, Row::new(msg::music_play()));
                    if self.player_available {
                        section = button(section, Action::Append, APPEND,
                            Row::new(msg::music_add_to_queue()).value(self.queue_len.to_string()));
                    }
                    section = button(section, Action::AddPlaylist, ADD_PLAYLIST, Row::new(msg::jellyfin_playlist_add()));
                }
                Page::Playing(_) => {
                    if let Some(state) = self.playing {
                        match state.phase {
                            AudioPhase::Opening | AudioPhase::Active(_) => {
                                let label = if state.paused { msg::music_resume() } else { msg::music_pause() };
                                section = button(section, Action::Pause, TRANSPORT, Row::new(label));
                                section = button(section, Action::Stop, STOP, Row::new(msg::music_stop()));
                            }
                            AudioPhase::Ended | AudioPhase::Failed(_) => {
                                section = button(section, Action::Play, TRANSPORT, Row::new(msg::music_play()));
                            }
                        }
                        if state.queue.len > 1 {
                            section = button(section, Action::Previous, PREVIOUS, Row::new(msg::music_previous_song()));
                            section = button(section, Action::Next, NEXT, Row::new(msg::music_next_song()))
                                .disabled(state.queue.index >= state.queue.len && state.queue.repeat != Repeat::All);
                            let shuffle = if state.queue.shuffle { msg::music_shuffle_on() } else { msg::music_shuffle_off() };
                            section = button(section, Action::Shuffle, SHUFFLE, Row::new(shuffle));
                        }
                        section = button(section, Action::SeekBack, SEEK_BACK, Row::new(msg::music_seek_back())).disabled(!state.seekable);
                        section = button(section, Action::SeekForward, SEEK_FORWARD, Row::new(msg::music_seek_forward())).disabled(!state.seekable);
                        let favorite = if self.song_favorite == Some(true) { msg::music_remove_album_favorite() } else { msg::music_add_album_favorite() };
                        section = button(section, Action::SongFavorite, SONG_FAVORITE, Row::new(favorite));
                        section = button(section, Action::Lyrics, LYRICS, Row::new(msg::music_lyrics()));
                        section = button(section, Action::QueueMore, QUEUE_MORE, Row::new(msg::music_queue_more()));
                        let repeat = match state.queue.repeat {
                            Repeat::Off => msg::music_repeat_off(),
                            Repeat::All => msg::music_repeat_all(),
                            Repeat::One => msg::music_repeat_one(),
                        };
                        section = button(section, Action::Repeat, REPEAT, Row::new(repeat));
                        if state.queue.len > 0 && !state.queue.loading {
                            section = button(section, Action::SaveQueue, SAVE_QUEUE, Row::new(msg::music_save_queue()));
                        }
                    } else {
                        section = button(section, Action::Play, TRANSPORT, Row::new(msg::music_play()));
                    }
                }
                _ => {
                    if self.is_parent_detail() {
                        if !self.rows.is_empty() || self.is_artist_detail() && self.parent_detail.is_some() {
                            section = button(section, Action::PlayTrackList, TRANSPORT, Row::new(msg::music_play()));
                            if !self.is_playlist_detail() {
                                section = button(section, Action::AlbumMix, ALBUM_MIX, Row::new(msg::music_instant_mix()));
                            }
                            section = button(section, Action::AlbumShuffle, ALBUM_SHUFFLE, Row::new(msg::music_album_shuffle()));
                        }
                        if let Some(detail) = &self.parent_detail {
                            let label = if detail.favorite { msg::music_remove_album_favorite() } else { msg::music_add_album_favorite() };
                            section = button(section, Action::TrackListFavorite, ALBUM_FAVORITE, Row::new(label));
                            if self.player_available || detail.can_edit || (self.is_album_detail() && detail.artist.is_some()) {
                                section = button(section, Action::AlbumMore, ALBUM_MORE, Row::new(msg::music_album_more()));
                            }
                        }
                    }
                    if self.root() && self.player_available {
                        section = button(section, Action::OpenPlayer, NOW_PLAYING, Row::new(msg::music_now_playing()).chevron(true));
                    }
                    for (index, row) in self.rows.iter().enumerate() {
                        let item = Row::new(&row.name).server_label().value(&row.artist).chevron(true);
                        section = button(section, Action::Item(index), ROW_BASE + index as u32, item);
                    }
                    if self.next.is_some() && self.receipt.is_none() {
                        let label = if self.failed { msg::music_retry() } else { msg::music_load_more() };
                        section = button(section, Action::More, MORE, Row::new(label));
                    }
                }
            }
        }
        if self.is_parent_detail() {
            section = button(section, Action::Back, library_tabs::BACK, Row::new(msg::music_back()));
            section = button(section, Action::Home, library_tabs::HOME, Row::new(msg::browse_chrome_home()));
            section = button(section, Action::HeaderSearch, library_tabs::SEARCH, Row::new(msg::browse_chrome_search()));
            section = button(section, Action::HeaderAccount, library_tabs::ACCOUNT, Row::new(msg::settings_account_title()));
        } else {
            if self.now_playing().is_some() {
                section = button(section, Action::Home, HOME, Row::new(msg::browse_chrome_home()));
                section = button(section, Action::HeaderSearch, library_tabs::SEARCH, Row::new(msg::browse_chrome_search()));
                section = button(section, Action::HeaderAccount, library_tabs::ACCOUNT, Row::new(msg::settings_account_title()));
            }
            if self.changed || matches!(self.page, Page::Track { .. } | Page::Playing(_))
                || (self.page.listing().is_some() && self.rows.is_empty() && self.next.is_none())
            {
                section = button(section, Action::Back, BACK, Row::new(msg::music_back()));
            }
        }
        Form::new().section(section)
    }

    fn rebuild<H: AppLike>(&mut self, prefer: Option<Action>, move_focus: bool, fx: &mut Effects<'_, H>) {
        let rows = self.rows();
        self.form.set_or_open(rows, prefer.as_ref());
        self.form.table.list_focused = true;
        if move_focus {
            if let Some(key) = self.form.selected_key() {
                fx.push(Fx::Deliver(MachineId::Instance(self.instance), Delivery::Screen(
                    ScreenEvent::Enter(Enter::Fresh { focus: FocusTarget::Elem(FocusKey { entry: self.entry, elem: key.0 }) }))));
            }
        }
        fx.invalidate(Provenance::Input);
    }

    fn read_song_favorite<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        let (Some(row), Some(binding)) = (&self.current_song, self.binding) else { return; };
        let (reply, receipt) = mpsc::channel();
        self.song_favorite_read = Some(receipt);
        fx.push(Fx::App(AppFx::MusicSongFavoriteRead { sid: self.sid, binding, song: row.id, reply }));
        fx.invalidate(Provenance::Input);
    }

    fn sync_player<H: PlayerLike>(&mut self, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) {
        let view = H::music(cx);
        let queue_focus = cx.focus.current.filter(|focus| focus.entry == self.entry)
            .and_then(|focus| queue_panel::QueuePanel::index(focus.elem));
        let queue_view = view.filter(|_| self.now_playing().is_some());
        if self.queue_panel.sync(queue_view, queue_focus) { fx.invalidate(Provenance::Input); }
        let available = view.is_some();
        let queue_len = view.map_or(0, |view| view.snapshot.queue.len);
        let (song, playing) = match (&self.page, view) {
            (Page::Playing(_), Some(view)) => (Some(view.row), Some(view.snapshot)),
            _ => (None, None),
        };
        let song_changed = self.current_song.as_ref() != song;
        if self.player_available == available && self.playing == playing && !song_changed
            && self.queue_len == queue_len { return; }
        let refresh_rows = self.player_available != available || song_changed || self.queue_len != queue_len
            || self.playing.map(player_rows) != playing.map(player_rows);
        if song_changed {
            let id_changed = self.current_song.as_ref().map(|row| row.id) != song.map(|row| row.id);
            self.current_song = song.cloned();
            if id_changed {
                self.song_favorite = None;
                self.song_favorite_read = None;
                self.read_song_favorite(fx);
            }
        }
        self.player_available = available;
        if self.album_more_open && self.detail_view().is_none_or(|view| view.commands().next().is_none()) {
            self.album_more_open = false;
            self.focus_on(ALBUM_FAVORITE, fx);
        }
        self.queue_len = queue_len;
        self.playing = playing;
        self.player_status = playing.map_or_else(String::new, |view| playback_status(view.phase));
        if refresh_rows {
            let selected = self.form.selected_id().copied();
            let rows = self.rows();
            self.form.refresh_with(rows, selected.as_ref(), Some(&Action::Play));
        }
        fx.invalidate(Provenance::Input);
    }

    fn request<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.receipt.is_some() || self.changed { return; }
        if self.suggestions().is_some() {
            self.next = None;
            for shelf in music::SuggestionShelf::ALL { self.request_suggestions(shelf, fx); }
            return;
        }
        let (Some(listing), Some(start), Some(binding)) = (self.page.listing(), self.next, self.binding)
            else { return; };
        let (reply, receipt) = mpsc::channel();
        self.receipt = Some(receipt);
        self.failed = false;
        let album_query = self.tabs().and_then(|tabs| tabs.active.browse_option_index())
            .map_or_else(music::AlbumQuery::default, |index| self.category_queries[index].clone());
        fx.push(Fx::App(AppFx::Music { sid: self.sid, binding, listing, album_query, start, want_detail: self.parent_detail.is_none(), reply }));
        fx.invalidate(Provenance::Input);
    }

    fn refresh_playlist<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.changed { return; }
        let (Some(listing), Some(binding)) = (self.page.listing(), self.binding) else { return; };
        let (reply, receipt) = mpsc::channel();
        self.receipt = Some(receipt);
        self.refreshing_playlist = Some(crate::jf::playlists::audio_revision());
        self.failed = false;
        fx.push(Fx::App(AppFx::MusicRefreshPlaylist { sid: self.sid, binding, listing,
            loaded: self.rows.len(), want_detail: self.is_playlist_detail(), reply }));
        fx.invalidate(Provenance::Input);
    }

    fn request_suggestions<H: AppLike>(&mut self, shelf: music::SuggestionShelf, fx: &mut Effects<'_, H>) {
        if !self.suggestions.needs_request(shelf) { return; }
        let (Some(Listing::Category { library, category: Category::Suggestions }), Some(binding)) =
            (self.page.listing(), self.binding) else { return; };
        let (reply, receipt) = mpsc::channel();
        self.suggestions.requesting(shelf, receipt);
        fx.push(Fx::App(AppFx::MusicSuggestions { sid: self.sid, binding, library, shelf, reply }));
        fx.invalidate(Provenance::Input);
    }

    fn request_album_facets<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        let (Some(Listing::Category { library, category }), Some(binding)) =
            (self.page.listing(), self.binding) else { return; };
        let Some(index) = category.browse_option_index() else { return; };
        if !self.category_filters[index].needs_request() { return; }
        let (reply, receipt) = mpsc::channel();
        self.category_filters[index].requesting(receipt);
        fx.push(Fx::App(AppFx::MusicCategoryFacets { sid: self.sid, binding, library, category, reply }));
        fx.invalidate(Provenance::Input);
    }

    fn poll<H: AppLike>(&mut self, move_focus: bool, focus: Option<u32>, history_revision: u64, fx: &mut Effects<'_, H>) {
        if !self.changed && self.binding != music::binding(self.sid) {
            self.changed = true;
            self.album_menu = None;
            self.category_queries = Default::default();
            self.artist_views = Default::default();
            self.category_filters = Default::default();
            self.total = None;
            self.suggestions = Default::default();
            self.search_keyboard(false, fx);
            self.search = None;
            self.rows.clear();
            self.parent_detail = None;
            self.song_favorite = None;
            self.song_favorite_read = None;
            self.song_favorite_write = None;
            self.refreshing_playlist = None;
            self.album_more_open = false;
            self.favorite_receipt = None;
            self.favorite_failed = false;
            self.receipt = None;
            self.next = None;
            self.rebuild(Some(Action::Back), move_focus, fx);
        }
        if self.suggestions.poll(history_revision) {
            if let Some(elem) = focus.filter(|_| self.suggestions().is_some()) {
                self.suggestions.follow(elem);
            }
            fx.invalidate(Provenance::Input);
        }
        if self.suggestions().is_some() {
            for shelf in music::SuggestionShelf::ALL { self.request_suggestions(shelf, fx); }
        }
        for (filters, query) in self.category_filters.iter_mut().zip(&self.category_queries) {
            if filters.poll(query) { fx.invalidate(Provenance::Input); }
        }
        if let Some(receipt) = &self.song_favorite_read {
            match receipt.try_recv() {
                Ok(value) => { self.song_favorite = value; self.song_favorite_read = None; fx.invalidate(Provenance::Input); }
                Err(TryRecvError::Disconnected) => { self.song_favorite_read = None; fx.invalidate(Provenance::Input); }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some((id, receipt)) = &self.song_favorite_write {
            let result = match receipt.try_recv() {
                Ok(value) => Some(value),
                Err(TryRecvError::Disconnected) => Some(None),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                if let Some(favorite) = result {
                    if self.current_song.as_ref().is_some_and(|row| row.id == *id) { self.song_favorite = Some(favorite); }
                    fx.push(Fx::App(AppFx::MusicFavoritesChanged));
                }
                self.song_favorite_write = None;
                fx.invalidate(Provenance::Input);
            }
        }
        if let Some(receipt) = &self.favorite_receipt {
            let result = match receipt.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Disconnected) => Some(None),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.favorite_receipt = None;
                self.favorite_failed = result.is_none();
                if let (Some(favorite), Some(detail)) = (result, &mut self.parent_detail) {
                    detail.favorite = favorite;
                    fx.push(Fx::App(AppFx::MusicFavoritesChanged));
                }
                self.rebuild(self.form.selected_id().copied(), false, fx);
            }
        }
        let Some(receipt) = &self.receipt else { return; };
        let result = match receipt.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => return,
        };
        self.receipt = None;
        let refresh_revision = self.refreshing_playlist.take();
        let refreshing = refresh_revision.is_some();
        let previous = self.form.selected_id().copied();
        let playlist_selected = if refreshing {
            match previous {
                Some(Action::Item(index)) => self.rows.get(index).filter(|selected| {
                    !self.is_playlist_detail() || self.rows.iter().filter(|row| row.id == selected.id).count() == 1
                }).map(|row| row.id),
                _ => None,
            }
        } else { None };
        let mut prefer = previous;
        if let Some(reply) = result {
            if let Some(revision) = refresh_revision { self.playlist_revision = revision; }
            if let Some(detail) = reply.detail { self.parent_detail = Some(detail); }
            let page = reply.page;
            if refreshing { self.rows.clear(); }
            if !refreshing && !page.rows.is_empty() && (self.rows.is_empty() || previous == Some(Action::More)) {
                prefer = if self.rows.is_empty() && self.is_parent_detail() {
                    Some(Action::PlayTrackList)
                } else { Some(Action::Item(self.rows.len())) };
            }
            if self.rows.is_empty() && self.is_artist_detail() && self.parent_detail.is_some() && prefer.is_none() { prefer = Some(Action::PlayTrackList); }
            self.rows.extend(page.rows);
            if refreshing && self.is_playlist_detail() {
                if let Some(Action::Item(index)) = previous {
                    prefer = self.rows.len().checked_sub(1).map(|last| Action::Item(index.min(last)));
                }
            }
            if let Some(id) = playlist_selected {
                if let Some(index) = self.rows.iter().position(|row| row.id == id) { prefer = Some(Action::Item(index)); }
            }
            self.next = page.next;
            self.total = Some(page.total);
        } else {
            self.failed = true;
            if prefer.is_none() { prefer = Some(Action::More); }
        }
        self.rebuild(prefer, move_focus, fx);
    }

    fn request_search<H: AppLike>(&mut self, kind: music::SearchKind, fx: &mut Effects<'_, H>) {
        let (Some(search), Some(binding), Page::Search { library, .. }) =
            (&mut self.search, self.binding, &self.page) else { return; };
        let Some(start) = search.next(kind) else { return; };
        let term = search.term().to_owned();
        let (reply, receipt) = mpsc::channel();
        search.requesting(kind, receipt);
        fx.push(Fx::App(AppFx::MusicSearch { sid: self.sid, binding, library: *library, kind, start, term, reply }));
        fx.invalidate(Provenance::Input);
    }

    fn poll_search<H: AppLike>(&mut self, elapsed_us: u32, focus: Option<u32>, fx: &mut Effects<'_, H>) {
        let Some(search) = &mut self.search else { return; };
        let due = search.due(elapsed_us);
        let (changed, next_focus) = search.poll(focus);
        if let Some(elem) = next_focus { self.focus_on(elem, fx); }
        if changed { fx.invalidate(Provenance::Input); }
        if due {
            for kind in music::SearchKind::ALL { self.request_search(kind, fx); }
        }
    }

    fn search_keyboard<H: AppLike>(&mut self, up: bool, fx: &mut Effects<'_, H>) {
        let Some(search) = &mut self.search else { return; };
        if search.editing() == up { return; }
        search.set_editing(up);
        fx.push(Fx::Deliver(MachineId::Instance(self.instance), Delivery::Keyboard { up }));
        fx.invalidate(Provenance::Input);
    }

    fn search_input<H: AppLike>(&mut self, kind: &InputKind<u32>, fx: &mut Effects<'_, H>) -> bool {
        let Some(search) = &mut self.search else { return false; };
        let editing = search.editing();
        let edit = match kind {
            InputKind::SystemKeyboard(up) => {
                search.set_editing(*up);
                fx.invalidate(Provenance::Input);
                return true;
            }
            InputKind::Text(edit) if editing => edit.clone(),
            InputKind::Key { key, sym, edge, .. } if editing && *edge != Edge::Up => match (*key, *sym) {
                (Key::Left, _) => TextEdit::Left,
                (Key::Right, _) => TextEdit::Right,
                (_, consts::SDLK_BACKSPACE) => TextEdit::Backspace,
                (_, consts::SDLK_CLEAR) => TextEdit::Clear,
                (Key::Back | Key::Ok, _) => { self.search_keyboard(false, fx); return true; }
                (Key::Down, _) => {
                    let first = search.first();
                    self.search_keyboard(false, fx);
                    if let Some(key) = first { self.focus_on(key, fx); }
                    return true;
                }
                _ => return false,
            },
            _ => return false,
        };
        search.edit(&edit);
        fx.invalidate(Provenance::Input);
        true
    }

    fn open_search_hit(&self, kind: music::SearchKind, key: u32) -> Option<ContentReq> {
        let Page::Search { library, .. } = self.page else { return None; };
        let row = self.search.as_ref()?.row(kind, key)?;
        let listing = match kind {
            music::SearchKind::Playlists => Listing::PlaylistTracks(row.id),
            music::SearchKind::Albums => Listing::AlbumTracks(row.id),
            music::SearchKind::Artists => Listing::Albums { library, filter: AlbumFilter::Artist(row.id) },
            music::SearchKind::Songs => return Some(ContentReq::MusicPlaySelection { row: Box::new(row.clone()), mix: false }),
        };
        Some(ContentReq::Music(Page::List { library, listing, name: row.name.clone() }))
    }

    fn transport(&self, key: consts::Key) -> Option<ContentReq> {
        use consts::Key;
        match (&self.page, key) {
            (_, Key::Play | Key::PlayPause) if self.page.song_library().is_some()
                && self.album_menu.is_none() && self.form.table.list_focused => {
                let library = self.page.song_library()?;
                let Some(Action::Item(index)) = self.form.selected_id() else { return None; };
                let row = self.rows.get(*index)?;
                Some(ContentReq::MusicPlayLibrary { library, row: Box::new(row.clone()), query: self.category_queries[3].clone() })
            }
            (Page::Track { row, .. }, Key::Play | Key::PlayPause) =>
                Some(ContentReq::MusicPlay(row.clone())),
            (Page::Playing(_), Key::Left { alt: true }) => Some(ContentReq::MusicSeekRelative(crate::jf::store::current_skip_lengths().delta_ms(false))),
            (Page::Playing(_), Key::Right { alt: true }) => Some(ContentReq::MusicSeekRelative(crate::jf::store::current_skip_lengths().delta_ms(true))),
            (Page::Playing(_), Key::Stop) => Some(ContentReq::MusicStop),
            (Page::Playing(_), Key::Pause) => Some(ContentReq::MusicPause(Some(true))),
            (Page::Playing(row), Key::Play | Key::PlayPause) => {
                if self.playing.is_some_and(|state| matches!(state.phase, AudioPhase::Ended | AudioPhase::Failed(_))) {
                    Some(ContentReq::MusicPlay(row.clone()))
                } else {
                    let paused = if key == Key::Play { Some(false) } else { None };
                    Some(ContentReq::MusicPause(paused))
                }
            }
            _ => None,
        }
    }

    fn activate<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if let Some(search) = &self.search {
            use library_search::Command;
            let request = match search.command(elem) {
                Some(Command::Edit) => { self.search_keyboard(!search.editing(), fx); return; }
                Some(Command::Field) => { self.focus_on(library_search::FIELD, fx); return; }
                Some(Command::More(kind)) => { self.request_search(kind, fx); return; }
                Some(Command::Hit(kind, key)) => self.open_search_hit(kind, key),
                Some(Command::Back) => Some(ContentReq::Back),
                Some(Command::Home) => Some(ContentReq::MainTab(HomeTab::Home)),
                Some(Command::Profile) => Some(ContentReq::Account),
                Some(Command::Player) if self.player_available => Some(ContentReq::MusicShow),
                Some(Command::SyncPlay) if self.group_access => Some(ContentReq::SyncPlayOpen),
                Some(Command::Player | Command::SyncPlay) | None => None,
            };
            if let Some(request) = request {
                self.search_keyboard(false, fx);
                fx.push(Fx::App(AppFx::Content(request)));
            }
            return;
        }
        if self.is_parent_detail() && self.album_more_open {
            use album_detail::{MENU_ARTIST, MENU_EDIT, MENU_NEXT, MENU_QUEUE};
            if elem == BACK {
                self.album_more_open = false;
                self.focus_on(ALBUM_MORE, fx);
                return;
            }
            if self.detail_view().is_none_or(|view| !view.commands().any(|key| key == elem)) { return; }
            self.album_more_open = false;
            self.focus_on(ALBUM_MORE, fx);
            let request = match elem {
                MENU_QUEUE | MENU_NEXT => {
                    let Some(listing) = self.page.artist_source().or_else(|| self.page.listing()) else { return; };
                    ContentReq::MusicQueueTrackList { listing, next: elem == MENU_NEXT }
                }
                MENU_EDIT => {
                    let Some(detail) = &self.parent_detail else { return; };
                    if !self.is_playlist_detail() || !detail.can_edit { return; }
                    ContentReq::Music(Page::PlaylistEditor(crate::jf::playlists::AudioIntent::Edit {
                        playlist: detail.row.id, name: detail.row.name.clone(),
                    }))
                }
                MENU_ARTIST => {
                    let (Page::List { library, .. }, Some(detail)) = (&self.page, &self.parent_detail) else { return; };
                    let Some((id, name)) = &detail.artist else { return; };
                    ContentReq::Music(Page::List { library: *library, listing: Listing::ArtistAlbums(*id), name: name.clone() })
                }
                _ => return,
            };
            fx.push(Fx::App(AppFx::Content(request)));
            return;
        }
        if self.album_action(elem, fx) { return; }
        if self.now_playing().is_some() {
            if let Some((revision, index)) = self.queue_panel.selection(elem) {
                fx.push(Fx::App(AppFx::Content(ContentReq::MusicSelect { revision, index })));
                return;
            }
        }
        if self.tabs().is_some() {
            if let Some(category) = library_tabs::MusicTabs::category(elem) {
                self.select_category(category, fx);
                return;
            }
        }
        if self.suggestions().is_some() {
            let request = match self.suggestions.action(elem) {
                Some(suggestions::Action::Open(_, item)) if item.album => {
                    let Some(Listing::Category { library, .. }) = self.page.listing() else { return; };
                    Some(ContentReq::Music(Page::List {
                        library, listing: Listing::AlbumTracks(item.row.id), name: item.row.name.clone(),
                    }))
                }
                Some(suggestions::Action::Open(shelf, item)) => Some(ContentReq::MusicPlaySelection {
                    row: Box::new(item.row.clone()), mix: shelf != music::SuggestionShelf::Added,
                }),
                Some(suggestions::Action::Retry(shelf)) => {
                    self.suggestions.retry(shelf);
                    self.request_suggestions(shelf, fx);
                    if let Some(tabs) = self.tabs() { self.focus_on(tabs.active_key().elem, fx); }
                    return;
                }
                None => None,
            };
            if let Some(request) = request {
                fx.push(Fx::App(AppFx::Content(request)));
                return;
            }
        }
        let request = if self.tabs().is_some() && elem == library_tabs::SEARCH {
            let Some(Listing::Category { library, .. }) = self.page.listing() else { return; };
            ContentReq::Music(Page::Search { library, name: self.page.title().to_owned() })
        } else if (self.tabs().is_some() || self.is_parent_detail()) && elem == library_tabs::PLAYER && self.player_available {
            ContentReq::MusicShow
        } else if (self.tabs().is_some() || self.is_parent_detail()) && elem == library_tabs::SYNCPLAY && self.group_access {
            ContentReq::SyncPlayOpen
        } else if self.tabs().is_some() && elem == library_tabs::ACCOUNT {
            ContentReq::Account
        } else if self.tabs().is_some() && elem == library_tabs::BACK {
            ContentReq::Back
        } else if self.tabs().is_some() && elem == library_tabs::HOME {
            ContentReq::MainTab(HomeTab::Home)
        } else if self.root() && elem >= crate::ui::dispatch::STRIP_BASE {
            match HomeTab::from_strip_elem(elem) {
                Some(HomeTab::Music) => return,
                Some(tab) => ContentReq::MainTab(tab),
                None if elem == crate::ui::dispatch::STRIP_BASE + 4 => ContentReq::Account,
                None => return,
            }
        } else {
            let Some(index) = self.form.index_of_key(RowKey(elem)) else { return; };
            if self.form.activate(index).is_none() { return; }
            match self.form.id_at(index).copied() {
                Some(Action::Item(index)) => {
                    let Some(row) = self.rows.get(index) else { return; };
                    if let Some(library) = self.page.song_library() {
                        ContentReq::MusicPlayLibrary { library, row: Box::new(row.clone()), query: self.category_queries[3].clone() }
                    } else if self.is_track_list_detail() || self.page.listing() == Some(Listing::Favorites(MusicGroup::Songs)) {
                        ContentReq::MusicPlay(Box::new(row.clone()))
                    } else {
                        let Some(page) = self.page.open(row) else { return; };
                        ContentReq::Music(page)
                    }
                }
                Some(Action::More) => {
                    if self.failed && (self.is_playlist_detail() || (self.playlist_revision != crate::jf::playlists::audio_revision() && matches!(self.page.listing(),
                        Some(Listing::Category { category: Category::Playlists, .. } | Listing::Favorites(MusicGroup::Playlists))))) {
                        self.refresh_playlist(fx);
                    } else { self.request(fx); }
                    return;
                }
                Some(action @ (Action::PlayTrackList | Action::AlbumMix | Action::AlbumShuffle)) if self.is_artist_detail() => {
                    let Some(Listing::ArtistTracks { artist, .. }) = self.page.artist_source() else { return; };
                    let row = self.parent_detail.as_ref().map(|detail| detail.row.clone()).unwrap_or_else(|| music::Row {
                        id: artist, name: self.page.title().to_owned(), artwork: String::new(), artist: String::new(),
                        album: String::new(), duration_ms: 0, disc: None, track: None, position: 0,
                    });
                    use super::registry::MusicArtistPlay;
                    let mode = match action {
                        Action::AlbumMix => MusicArtistPlay::Mix,
                        Action::AlbumShuffle => MusicArtistPlay::Shuffle,
                        _ => MusicArtistPlay::All,
                    };
                    ContentReq::MusicPlayArtist { row: Box::new(row), mode }
                }
                Some(Action::PlayTrackList) => {
                    let Some(row) = self.rows.first() else { return; };
                    ContentReq::MusicPlay(Box::new(row.clone()))
                }
                Some(action @ (Action::AlbumMix | Action::AlbumShuffle)) => {
                    if self.is_playlist_detail() && action == Action::AlbumShuffle {
                        let Some(Listing::PlaylistTracks(playlist)) = self.page.listing() else { return; };
                        let Some(row) = self.rows.first() else { return; };
                        fx.push(Fx::App(AppFx::Content(ContentReq::MusicShufflePlaylist { playlist, row: Box::new(row.clone()) })));
                        return;
                    }
                    let Some(album) = self.page.album_root() else { return; };
                    let row = self.parent_detail.as_ref().map(|detail| detail.row.clone()).unwrap_or_else(|| music::Row {
                        id: album, name: self.page.title().to_owned(), artwork: String::new(), artist: String::new(),
                        album: String::new(), duration_ms: 0, disc: None, track: None, position: 0,
                    });
                    ContentReq::MusicPlayAlbumMix { row: Box::new(row), shuffle: action == Action::AlbumShuffle }
                }
                Some(Action::Play) => {
                    let (Page::Track { row, .. } | Page::Playing(row)) = &self.page else { return; };
                    ContentReq::MusicPlay(row.clone())
                }
                Some(Action::SongFavorite) => {
                    if self.song_favorite_write.is_some() || self.song_favorite_read.is_some() { return; }
                    let (Some(row), Some(binding)) = (&self.current_song, self.binding) else { return; };
                    let Some(favorite) = self.song_favorite else { self.read_song_favorite(fx); return; };
                    let (reply, receipt) = mpsc::channel();
                    self.song_favorite_write = Some((row.id, receipt));
                    fx.push(Fx::App(AppFx::MusicItemFavorite { sid: self.sid, binding, item: row.id, favorite: !favorite, reply }));
                    fx.invalidate(Provenance::Input);
                    return;
                }
                Some(Action::TrackListFavorite) => {
                    let (Some(detail), Some(binding)) = (&self.parent_detail, self.binding) else { return; };
                    if self.favorite_receipt.is_some() { return; }
                    let (reply, receipt) = mpsc::channel();
                    self.favorite_receipt = Some(receipt);
                    self.favorite_failed = false;
                    fx.push(Fx::App(AppFx::MusicItemFavorite {
                        sid: self.sid, binding, item: detail.row.id, favorite: !detail.favorite, reply,
                    }));
                    fx.invalidate(Provenance::Input);
                    return;
                }
                Some(Action::AlbumMore) => {
                    if let Some(first) = self.detail_view().and_then(|view| view.commands().next()) {
                        self.album_more_open = true;
                        self.focus_on(first, fx);
                    }
                    return;
                }
                Some(Action::Pause) => ContentReq::MusicPause(None),
                Some(Action::Stop) => ContentReq::MusicStop,
                Some(Action::OpenPlayer) => ContentReq::MusicShow,
                Some(Action::AddPlaylist) => {
                    let Page::Track { row, .. } = &self.page else { return; };
                    ContentReq::Music(Page::PlaylistEditor(crate::jf::playlists::AudioIntent::Add { song: row.id }))
                }
                Some(Action::Append) => {
                    let Page::Track { row, .. } = &self.page else { return; };
                    ContentReq::MusicAppend(row.clone())
                }
                Some(Action::Lyrics) => ContentReq::Music(Page::Lyrics),
                Some(Action::SaveQueue) => ContentReq::MusicSaveQueue,
                Some(Action::QueueMore) => ContentReq::Music(Page::QueueMenu),
                Some(Action::SeekBack) => ContentReq::MusicSeekRelative(crate::jf::store::current_skip_lengths().delta_ms(false)),
                Some(Action::SeekForward) => ContentReq::MusicSeekRelative(crate::jf::store::current_skip_lengths().delta_ms(true)),
                Some(Action::Previous) => ContentReq::MusicPrevious,
                Some(Action::Next) => ContentReq::MusicNext,
                Some(Action::Shuffle) => ContentReq::MusicShuffle,
                Some(Action::Repeat) => ContentReq::MusicRepeat,
                Some(Action::Home) => ContentReq::MainTab(HomeTab::Home),
                Some(Action::HeaderSearch) => ContentReq::MainTab(HomeTab::Search),
                Some(Action::HeaderAccount) => ContentReq::Account,
                Some(Action::Back) => ContentReq::Back,
                None => return,
            }
        };
        fx.push(Fx::App(AppFx::Content(request)));
    }
}

impl<H: PlayerLike> Machine<H> for MusicScreen {
    type Ev = ScreenEvent<H>;

    fn step(&mut self, ev: &Self::Ev, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) -> Handled {
        let (access,member)=H::music_group(cx);
        if (self.group_access,self.group_member)!=(access,member) { self.group_access=access; self.group_member=member; fx.invalidate(Provenance::Input); }
        match ev {
            ScreenEvent::Mount => {
                self.sync_player(cx, fx);
                self.request(fx);
                if self.search.is_some() { self.focus_on(library_search::FIELD, fx); }
                else { self.rebuild(None, false, fx); }
            }
            ScreenEvent::Uncover if self.is_playlist_detail() || (self.playlist_revision != crate::jf::playlists::audio_revision() && matches!(self.page.listing(),
                Some(Listing::Category { category: Category::Playlists, .. } | Listing::Favorites(MusicGroup::Playlists)))) => {
                self.refresh_playlist(fx);
            }
            ScreenEvent::WillLeave(_) | ScreenEvent::Unmount | ScreenEvent::Cover | ScreenEvent::Suspend
                if self.search.is_some() => self.search_keyboard(false, fx),
            ScreenEvent::Tick(t) => {
                let focus = cx.focus.current;
                let table = focus.is_none_or(|key| key.entry == self.entry
                    && key.elem < crate::ui::dispatch::STRIP_BASE
                    && (self.is_parent_detail() || !library_tabs::MusicTabs::contains(key.elem)) && !album_tools::AlbumTools::contains(key.elem));
                let revision = H::music_history(cx)
                    .filter(|stamp| stamp.sid == self.sid && Some(stamp.binding) == self.binding)
                    .map_or(0, |stamp| stamp.revision);
                let focused_elem = focus.filter(|key| key.entry == self.entry).map(|key| key.elem);
                self.poll(table, focused_elem, revision, fx);
                self.poll_search(t.dt_us, focused_elem, fx);
                self.sync_player(cx, fx);
                if self.search.is_none() && self.now_playing().is_none() && self.category_grid().is_none() && self.suggestions().is_none() && self.detail_view().is_none() {
                    let height = self.view().table.frame.h;
                    self.form.table.update(t.dt(), height);
                }
            }
            ScreenEvent::PressHold(_) => {
                let Some(key) = cx.focus.current.filter(|key| key.entry == self.entry) else { return Handled::No; };
                if self.album_menu.is_some() || self.album_more_open || (self.category_grid().is_none() && self.detail_view().is_none()) {
                    return Handled::No;
                }
                let Some(index) = self.form.index_of_key(RowKey(key.elem)) else { return Handled::No; };
                let Some(Action::Item(index)) = self.form.id_at(index) else { return Handled::No; };
                let Some(row) = self.rows.get(*index) else { return Handled::No; };
                let Some((group, source)) = self.page.item_menu(row) else { return Handled::No; };
                let Some(binding) = self.binding else { return Handled::No; };
                let query = if self.page.song_library().is_some() { self.category_queries[3].clone() }
                    else { music::AlbumQuery::default() };
                let playlist_track = if matches!(source, Listing::PlaylistTracks(_)) && group == crate::jf::favorites::MusicGroup::Songs {
                    self.total.map(|total| crate::jf::playlists::TrackSelection {
                        prefix: self.rows.iter().map(|row| row.id).collect(), position: row.position, total,
                    })
                } else { None };
                fx.push(Fx::App(AppFx::Content(ContentReq::MusicItemMenu { row: Box::new(row.clone()), binding, group, source, query, playlist_track })));
            }
            ScreenEvent::PressCommit(_) => {
                let Some(key) = cx.focus.current.filter(|key| key.entry == self.entry) else { return Handled::No; };
                self.activate(key.elem, fx);
            }
            ScreenEvent::Activate(key) => self.activate(*key, fx),
            ScreenEvent::Input(input) if matches!(&input.kind, InputKind::Click { x, y, .. }
                if *x >= PLAYER_METER.x && *x <= PLAYER_METER.x + PLAYER_METER.w && (*y - PLAYER_METER.cy()).abs() <= 20.0)
                && self.playing.is_some_and(|state| state.seekable) => {
                let InputKind::Click { x, .. } = &input.kind else { unreachable!() };
                if let Some(row) = self.now_playing().filter(|row| row.duration_ms > 0) {
                    let fraction = ((*x - PLAYER_METER.x) / PLAYER_METER.w).clamp(0.0, 1.0);
                    let target = (row.duration_ms as f64 * f64::from(fraction)) as u64;
                    fx.push(Fx::App(AppFx::Content(ContentReq::MusicSeekTo(target))));
                }
            }
            ScreenEvent::Input(input) if self.search_input(&input.kind, fx) => {},
            ScreenEvent::Input(input) if matches!(&input.kind, InputKind::Key {
                key: Key::Right, edge: Edge::Down, at_edge: true, ..
            }) => {
                if !self.album_more_open && self.album_menu.is_none() && matches!(self.form.selected_id(), Some(Action::Item(_))) {
                    if let Some(key) = cx.focus.current.filter(|key| key.entry == self.entry) {
                        if self.page.song_library().is_some() || self.is_album_detail() || self.is_playlist_detail() {
                            // The song lists start playback on OK; Right still opens the native
                            // song details and existing Add to Queue action for the focused row.
                            if let Some(index) = self.form.index_of_key(RowKey(key.elem)) {
                                if let Some(Action::Item(index)) = self.form.id_at(index) {
                                    if let Some(page) = self.rows.get(*index).and_then(|row| self.page.open(row)) {
                                        fx.push(Fx::App(AppFx::Content(ContentReq::Music(page))));
                                    }
                                }
                            }
                        } else { self.activate(key.elem, fx); }
                    }
                }
            }
            ScreenEvent::FocusMoved { to, .. } => {
                if let Some(search) = &mut self.search {
                    search.follow(to.elem);
                    if to.elem != library_search::FIELD { self.search_keyboard(false, fx); }
                } else if self.suggestions().is_some() {
                    self.suggestions.follow(to.elem);
                } else {
                    super::family::form_focus(&mut self.form, to.elem);
                }
                fx.invalidate(Provenance::Input);
            }
            ScreenEvent::Input(input) if matches!(&input.kind, InputKind::Key { key: Key::Back, edge: Edge::Down, .. }) => {
                if self.album_more_open { self.album_more_open = false; self.focus_on(ALBUM_MORE, fx); }
                else if let Some(menu) = self.album_menu.take() { self.focus_on(menu.opener(), fx); }
                else { fx.push(Fx::App(AppFx::Content(ContentReq::Back))); }
            }
            ScreenEvent::Input(input) => {
                let InputKind::Key { key, sym, wcode, edge: Edge::Down, .. } = &input.kind else {
                    return Handled::No;
                };
                let Some(request) = self.transport(consts::classify_input(*key, *sym, *wcode)) else {
                    return Handled::No;
                };
                fx.push(Fx::App(AppFx::Content(request)));
            }
            _ => return Handled::No,
        }
        Handled::Yes
    }
}

impl<H: AppLike> Focusable<H> for MusicScreen {
    fn groups(&self, cx: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        if let Some(view) = self.search_view() { view.groups(cx, out); return; }
        if let Some(view) = self.detail_view() { view.groups(cx, out); return; }
        if let Some(tools) = self.album_tools() {
            if tools.menu.is_some() { tools.groups(cx, out); return; }
        }
        if self.now_playing().is_some() {
            self.controls().groups(cx, out);
        } else {
            if let Some(tools) = self.album_tools() { tools.groups(cx, out); }
            if let Some(tabs) = self.tabs() { tabs.groups(cx, out); }
            if let Some(view) = self.suggestions() { view.groups(cx, out); }
            else if let Some(grid) = self.category_grid() { grid.groups(cx, out); }
            else { self.view().groups(cx, out); }
        }
    }
    fn group_of(&self, key: &u32, cx: &Cx<'_, H>) -> Option<GroupId> {
        if let Some(view) = self.search_view() { return view.group_of(key, cx); }
        if let Some(view) = self.detail_view() { return view.group_of(key, cx); }
        if let Some(tools) = self.album_tools() {
            let group = tools.group_of(key, cx);
            if tools.menu.is_some() || group.is_some() { return group; }
        }
        if self.now_playing().is_some() { return self.controls().group_of(key, cx); }
        self.tabs().and_then(|tabs| tabs.group_of(key, cx)).or_else(|| {
            if let Some(view) = self.suggestions() { view.group_of(key, cx) }
            else if let Some(grid) = self.category_grid() { grid.group_of(key, cx) }
            else { self.view().group_of(key, cx) }
        })
    }
    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, cx: &Cx<'_, H>) -> Step<u32> {
        if let Some(view) = self.search_view() { return view.neighbour(key, dir, cx); }
        if let Some(view) = self.detail_view() { return view.neighbour(key, dir, cx); }
        if let Some(tools) = self.album_tools().filter(|tools| tools.menu.is_some() || tools.group_of(&key.elem, cx).is_some()) {
            return tools.neighbour(key, dir, cx);
        }
        if self.now_playing().is_some() { return self.controls().neighbour(key, dir, cx); }
        if let Some(tabs) = self.tabs().filter(|tabs| tabs.group_of(&key.elem, cx).is_some()) {
            return tabs.neighbour(key, dir, cx);
        }
        if let Some(view) = self.suggestions() { view.neighbour(key, dir, cx) }
        else if let Some(grid) = self.category_grid() { grid.neighbour(key, dir, cx) }
        else { self.view().neighbour(key, dir, cx) }
    }
    fn place(&self, key: &u32, cx: &Cx<'_, H>, at: At) -> Option<Placed> {
        if let Some(view) = self.search_view() { return view.place(key, cx, at); }
        if let Some(view) = self.detail_view() { return view.place(key, cx, at); }
        if let Some(tools) = self.album_tools() {
            let placement = tools.place(key, cx, at);
            if tools.menu.is_some() || placement.is_some() { return placement; }
        }
        if self.now_playing().is_some() { return self.controls().place(key, cx, at); }
        self.tabs().and_then(|tabs| tabs.place(key, cx, at)).or_else(|| {
            if let Some(view) = self.suggestions() { view.place(key, cx, at) }
            else if let Some(grid) = self.category_grid() { grid.place(key, cx, at) }
            else { self.view().place(key, cx, at) }
        })
    }
    fn reconcile(&self, want: FocusKey<u32>, cx: &Cx<'_, H>) -> FocusKey<u32> {
        if let Some(view) = self.search_view() { return view.reconcile(want, cx); }
        if let Some(view) = self.detail_view() { return view.reconcile(want, cx); }
        if let Some(tools) = self.album_tools().filter(|tools| tools.menu.is_some() || tools.group_of(&want.elem, cx).is_some()) {
            return tools.reconcile(want, cx);
        }
        if self.now_playing().is_some() { return self.controls().reconcile(want, cx); }
        if let (Some(view), Some(tabs)) = (self.suggestions(), self.tabs()) {
            return if view.was_card(want.elem) { view.reconcile(want, cx) } else { tabs.reconcile(want, cx) };
        }
        if let Some(tabs) = self.tabs() {
            if tabs.group_of(&want.elem, cx).is_some() || self.form.index_of_key(RowKey(want.elem)).is_none() {
                return tabs.reconcile(want, cx);
            }
        }
        if let Some(grid) = self.category_grid() { grid.reconcile(want, cx) }
        else { self.view().reconcile(want, cx) }
    }
    fn seat(&self, group: GroupId, from: Placed, cx: &Cx<'_, H>) -> FocusKey<u32> {
        if let Some(view) = self.search_view() { return view.seat(group, from, cx); }
        if let Some(view) = self.detail_view() { return view.seat(group, from, cx); }
        if let Some(tools) = self.album_tools().filter(|tools| tools.menu.is_some()
            || matches!(group, album_tools::TOOLBAR | album_tools::RAIL)) {
            return tools.seat(group, from, cx);
        }
        if self.now_playing().is_some() { return self.controls().seat(group, from, cx); }
        if let Some(tabs) = self.tabs().filter(|_| matches!(group, library_tabs::GROUP | library_tabs::NAV | library_tabs::PROFILE)) {
            return tabs.seat(group, from, cx);
        }
        if let Some(view) = self.suggestions() { view.seat(group, from, cx) }
        else if let Some(grid) = self.category_grid() { grid.seat(group, from, cx) }
        else { self.view().seat(group, from, cx) }
    }
}

impl<H: PlayerLike> Screen<H> for MusicScreen {
    fn links(&self, out: &mut Vec<crate::ui::screen::Link>) {
        if let Some(view) = self.search_view() { view.links(out); return; }
        if let Some(view) = self.detail_view() { view.links(out); return; }
        if self.album_menu.is_some() { return; }
        if self.now_playing().is_some() {
            self.controls().links(out);
        } else if self.tabs().is_some() {
            use crate::ui::screen::Link;
            use library_tabs::{GROUP, NAV, PROFILE};
            out.push(Link { from: GROUP, dir: Dir::Left, to: NAV });
            out.push(Link { from: NAV, dir: Dir::Right, to: GROUP });
            out.push(Link { from: GROUP, dir: Dir::Right, to: PROFILE });
            out.push(Link { from: PROFILE, dir: Dir::Left, to: GROUP });
            let first_content_link = out.len();
            if let Some(view) = self.suggestions() {
                view.links(out, GROUP, NAV);
            } else if let Some(tools) = self.album_tools() {
                use album_tools::{TOOLBAR, RAIL};
                out.push(Link { from: GROUP, dir: Dir::Down, to: TOOLBAR });
                out.push(Link { from: NAV, dir: Dir::Down, to: TOOLBAR });
                out.push(Link { from: TOOLBAR, dir: Dir::Up, to: GROUP });
                if tools.category != Category::Tracks { out.push(Link { from: TOOLBAR, dir: Dir::Right, to: RAIL }); }
                if self.form.focusable_len() > 0 {
                    out.push(Link { from: TOOLBAR, dir: Dir::Down, to: GroupId(0) });
                    out.push(Link { from: GroupId(0), dir: Dir::Up, to: TOOLBAR });
                    if tools.category != Category::Tracks {
                        out.push(Link { from: GroupId(0), dir: Dir::Right, to: RAIL });
                        out.push(Link { from: RAIL, dir: Dir::Left, to: GroupId(0) });
                    }
                } else if tools.category != Category::Tracks {
                    out.push(Link { from: RAIL, dir: Dir::Left, to: TOOLBAR });
                }
            } else if self.form.focusable_len() > 0 {
                out.push(Link { from: GroupId(0), dir: Dir::Up, to: GROUP });
                out.push(Link { from: GROUP, dir: Dir::Down, to: GroupId(0) });
                out.push(Link { from: NAV, dir: Dir::Down, to: GroupId(0) });
            }
            if let Some(to) = out[first_content_link..].iter()
                .find(|link| link.from == GROUP && link.dir == Dir::Down).map(|link| link.to)
            {
                out.push(Link { from: PROFILE, dir: Dir::Down, to });
            }
        }
    }
    fn name(&self) -> &'static str { NAME }
    fn strip_reachable(&self) -> bool { self.root() }
    fn state(&self) -> &dyn LogicalState { self }
    fn crumb(&self, _: &Cx<'_, H>) -> Option<Cow<'_, str>> { None }
    fn prepare(&mut self, _: &mut Budget, _: &Cx<'_, H>) {}
    fn draw(&mut self, f: &mut DrawFrame<'_, '_, H>) {
        self.ground_ready = f.page_alpha >= 0.995;
        if let Some(view) = self.search_view() {
            let painter = f.painter.alpha(f.page_alpha);
            painter.rrect(Rect::FULL, 0.0, 0.0, theme::SURFACE_APP);
            view.draw(f, painter, self.sid, self.binding == music::binding(self.sid));
            return;
        }
        if let Some(view) = self.detail_view() {
            let painter = f.painter.alpha(f.page_alpha);
            painter.rrect(Rect::FULL, 0.0, 0.0, theme::SURFACE_APP);
            view.draw(f, painter, self.sid, self.binding == music::binding(self.sid), self.status(), H::music_chrome(f.cx));
            return;
        }
        if let Some(row) = self.now_playing() {
            f.painter.rrect(Rect::FULL, 0.0, 0.0, theme::SURFACE_APP);
            self.draw_now_playing(f, row);
            return;
        }
        if let (Some(view), Some(tabs)) = (self.suggestions(), self.tabs()) {
            let painter = f.painter.alpha(f.page_alpha);
            painter.rrect(Rect::FULL, 0.0, 0.0, theme::SURFACE_APP);
            if self.binding == music::binding(self.sid) { view.draw(f, painter, self.sid); }
            tabs.draw(f, painter, self.page.title(), H::music_chrome(f.cx));
            return;
        }
        if let (Some(grid), Some(tabs)) = (self.category_grid(), self.tabs()) {
            let painter = f.painter.alpha(f.page_alpha);
            painter.rrect(Rect::FULL, 0.0, 0.0, theme::SURFACE_APP);
            grid.draw(f, painter, self.sid, self.binding == music::binding(self.sid), self.status());
            tabs.draw(f, painter, self.page.title(), H::music_chrome(f.cx));
            if let Some(tools) = self.album_tools() { tools.draw(f, painter); }
            return;
        }
        self.ground.draw_default(f.painter);
        self.view().draw(f, Rect::FULL);
        if let Some(tabs) = self.tabs() {
            let painter = f.painter.alpha(f.page_alpha);
            tabs.draw(f, painter, self.page.title(), H::music_chrome(f.cx));
        }
        if let Some(key) = self.artwork().filter(|_| self.binding == music::binding(self.sid)) {
            let layout = self.layout();
            let size = 360.0;
            let cover = Rect::new(layout.narrative.x,
                layout.action.y - theme::space::XL - size, size, size);
            widgets::card(f.painter.alpha(f.page_alpha), cover, widgets::Art::Thumb { sid: self.sid.raw(), key, res: (360, 360) },
                theme::CARD_RING_RAD, false, 1.0, 0.0);
        }
    }
    fn ground_ready(&self) -> bool { self.ground_ready }
    fn render(&self) -> RenderStrategy { RenderStrategy::Page }
}

impl LogicalState for MusicScreen {
    fn probe(&self, out: &mut String) {
        use std::fmt::Write as _;
        out.push_str("page=");
        self.page.probe(out);
        let _ = write!(out, " rows={} selected={} busy={} queue_size={}", self.rows.len(),
            self.form.selected_key().map_or(0, |key| key.0), self.receipt.is_some(), self.queue_len);
        if let Some(tabs) = self.tabs().filter(|tabs| tabs.active.has_artist_options() || tabs.active == Category::Albums) {
            let index = tabs.active.browse_option_index().expect("artist category");
            let _ = write!(out, " artist_view={}", self.artist_views[index] as u8);
        }
        if self.is_parent_detail() {
            let kind = if self.is_playlist_detail() { "playlist_detail" } else if self.is_artist_detail() { "artist_detail" } else { "album_detail" };
            let _ = write!(out, " {kind}={}", usize::from(self.parent_detail.is_some()));
            if let Some(detail) = &self.parent_detail {
                let _ = write!(out, " favorite={} favorite_pending={}", detail.favorite, self.favorite_receipt.is_some());
            }
        }
        if let Some(search) = &self.search { search.probe(out); }
        if let Some(state) = self.playing {
            if let Some(favorite) = self.song_favorite {
                let _ = write!(out, " song_favorite={} song_favorite_pending={}", favorite,
                    self.song_favorite_read.is_some() || self.song_favorite_write.is_some());
            }
            let mode = match state.phase {
                AudioPhase::Opening => "opening",
                AudioPhase::Active(_) if state.paused => "paused",
                AudioPhase::Active(_) => "playing",
                AudioPhase::Ended => "ended",
                AudioPhase::Failed(_) => "failed",
            };
            let queue = state.queue;
            let _ = write!(out, " audio={mode} audio_ms={} queue={}/{} shuffle={} repeat={:?}",
                state.position_ms / 250 * 250, queue.index, queue.len, queue.shuffle, queue.repeat);
        }
    }

    fn write(&self, c: &mut Canon) {
        self.page.write(c);
        c.bool(self.group_access).bool(self.group_member).bool(self.receipt.is_some()).bool(self.failed).bool(self.changed)
            .u64(self.next.map_or(u64::MAX, |next| next as u64)).bool(self.total.is_some());
        if let Some(total) = self.total { c.u64(total as u64); }
        c.seq(self.rows.len());
        for row in &self.rows { write_row(c, row); }
        c.bool(self.player_available).u64(self.queue_len as u64).bool(self.current_song.is_some());
        if let Some(row) = &self.current_song { write_row(c, row); }
        c.option(self.song_favorite, |c, favorite| { c.bool(favorite); })
            .bool(self.song_favorite_read.is_some()).option(self.song_favorite_write.as_ref(),
                |c, (id, _)| { c.u64(*id as u64); });
        c.bool(self.playing.is_some());
        if let Some(snapshot) = self.playing {
            c.u8(phase_number(snapshot.phase)).bool(snapshot.paused).u64(snapshot.position_ms).bool(snapshot.seekable);
            if let AudioPhase::Active(spec) = snapshot.phase {
                c.str(spec.codec.label()).u32(spec.rate).u8(spec.channels).u8(spec.bits);
            }
            let queue = snapshot.queue;
            c.u64(queue.index as u64).u64(queue.len as u64).bool(queue.shuffle).u8(queue.repeat as u8)
                .bool(queue.loading).bool(queue.failed);
        }
        c.u32(self.form.selected_key().map_or(0, |key| key.0)).f32(self.form.table.scroll_pos());
        self.queue_panel.write(c);
        for query in &self.category_queries { write_query(c, query); }
        for view in self.artist_views { c.u8(view as u8); }
        c.u8(self.album_menu.map_or(0, |menu| menu as u8));
        for filters in &self.category_filters { filters.write(c); }
        self.suggestions.write(c);
        c.bool(self.parent_detail.is_some());
        if let Some(detail) = &self.parent_detail {
            write_row(c, &detail.row);
            c.bool(detail.aspect.is_some());
            if let Some(aspect) = detail.aspect { c.u64(aspect.to_bits()); }
            c.seq(detail.genres.len());
            for genre in &detail.genres { c.str(genre); }
            c.bool(detail.favorite).bool(detail.artist.is_some());
            if let Some((id, name)) = &detail.artist { c.u64(*id as u64).str(name); }
            c.bool(detail.can_edit);
        }
        c.option(self.refreshing_playlist, |c, revision| { c.u64(revision); });
        c.u64(self.playlist_revision).bool(self.album_more_open).bool(self.favorite_receipt.is_some()).bool(self.favorite_failed);
        c.bool(self.search.is_some());
        if let Some(search) = &self.search { search.write(c); }
        let skip = crate::jf::store::current_skip_lengths();
        c.u8(skip.forward as u8).u8(skip.back as u8);
    }
}

fn time(ms: u64) -> String {
    let seconds = ms / 1_000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn player_rows(state: Snapshot) -> (AudioPhase, bool, bool, crate::player::music::QueueView) {
    (state.phase, state.paused, state.seekable, state.queue)
}

fn phase_number(phase: AudioPhase) -> u8 {
    match phase {
        AudioPhase::Opening => 0,
        AudioPhase::Active(_) => 1,
        AudioPhase::Ended => 2,
        AudioPhase::Failed(error) => 3 + error as u8,
    }
}

fn playback_status(phase: AudioPhase) -> String {
    match phase {
        AudioPhase::Opening => msg::music_opening(),
        AudioPhase::Active(spec) => return msg::music_original(i64::from(spec.bits), spec.codec.label(), i64::from(spec.rate)),
        AudioPhase::Ended => msg::music_audio_ended(),
        AudioPhase::Failed(error) => match error {
            AudioError::Account => msg::music_changed(),
            AudioError::Network => msg::music_audio_network(),
            AudioError::Unsupported => msg::music_audio_unsupported(),
            AudioError::Decode => msg::music_audio_decode(),
            AudioError::OutputUnavailable => msg::music_audio_device(),
            AudioError::OutputFormat => msg::music_audio_format(),
        },
    }.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_music_maps_transport_buttons_without_moving_focus() {
        let row = Box::new(music::Row {
            id: 1, name: "Song".into(), artwork: String::new(), artist: String::new(),
            album: String::new(), duration_ms: 1000, disc: None, track: None, position: 0,
        });
        let screen = MusicScreen::new(EntryId(1), InstanceId(1), ServerId::UNSET, Page::Playing(row), None);
        assert!(matches!(screen.transport(consts::Key::Pause), Some(ContentReq::MusicPause(Some(true)))));
        assert!(matches!(screen.transport(consts::Key::Play), Some(ContentReq::MusicPause(Some(false)))));
        assert!(matches!(screen.transport(consts::Key::PlayPause), Some(ContentReq::MusicPause(None))));
        assert!(matches!(screen.transport(consts::Key::Stop), Some(ContentReq::MusicStop)));
        assert!(screen.transport(consts::Key::Up).is_none());
    }

    #[test]
    fn music_libraries_open_on_their_own_albums() {
        let page = Page::Categories { library: 1, name: "Library".into() };
        assert_eq!(page.listing(), Some(Listing::Category { library: 1, category: Category::Albums }));
        let row = music::Row { id: 2, position: 0, name: "Album".into(), artwork: String::new(),
            artist: String::new(), album: String::new(), duration_ms: 0, disc: None, track: None };
        assert_eq!(page.open(&row).unwrap().listing(), Some(Listing::AlbumTracks(2)));
    }
}
