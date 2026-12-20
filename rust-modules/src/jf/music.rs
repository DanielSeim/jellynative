//! Read-only, account-scoped browsing for Jellyfin music libraries.

use super::api::Q;
use super::favorites::{Group, MusicGroup};
use super::signed_in::SignedIn;
use crate::catalog::{self, ServerId};
use crate::http::Method;
use super::{ids, images, ticks};
use super::models::{BaseItemDto, QueryResult};

const PAGE_SIZE: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Category {
    Albums,
    Artists,
    AlbumArtists,
    Tracks,
    Playlists,
    Genres,
    Suggestions,
}

impl Category {
    pub(crate) fn has_artist_options(self) -> bool {
        matches!(self, Self::Artists | Self::AlbumArtists)
    }

    pub(crate) fn browse_option_index(self) -> Option<usize> {
        match self { Self::Albums => Some(0), Self::AlbumArtists => Some(1), Self::Artists => Some(2), Self::Tracks => Some(3), _ => None }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub(crate) enum AlbumSort {
    #[default]
    Name,
    Artist,
    CommunityRating,
    CriticRating,
    Added,
    Released,
    SongName,
    SongAlbum,
    SongAlbumArtist,
    SongArtist,
    SongPlayed,
    SongPlayCount,
    SongReleased,
    SongRuntime,
    SongRandom,
    AlbumRandom,
}

impl AlbumSort {
    pub(crate) const ALBUMS: [Self; 7] = [Self::Name, Self::Artist, Self::CommunityRating,
        Self::CriticRating, Self::Added, Self::Released, Self::AlbumRandom];
    pub(crate) const SONGS: [Self; 10] = [Self::SongName, Self::SongAlbum, Self::SongAlbumArtist,
        Self::SongArtist, Self::Added, Self::SongPlayed, Self::SongPlayCount, Self::SongReleased, Self::SongRuntime, Self::SongRandom];

    fn is_random(self) -> bool { matches!(self, Self::SongRandom | Self::AlbumRandom) }

    fn fields(self) -> &'static str {
        match self {
            Self::Name | Self::AlbumRandom => "SortName",
            Self::Artist => "AlbumArtist,SortName",
            Self::CommunityRating => "CommunityRating,SortName",
            Self::CriticRating => "CriticRating,SortName",
            Self::Added => "DateCreated,SortName",
            Self::Released => "ProductionYear,PremiereDate,SortName",
            Self::SongName => "Name",
            Self::SongAlbum => "Album,AlbumArtist,SortName",
            Self::SongAlbumArtist => "AlbumArtist,Album,SortName",
            Self::SongArtist => "Artist,Album,SortName",
            Self::SongPlayed => "DatePlayed,SortName",
            Self::SongPlayCount => "PlayCount,SortName",
            Self::SongReleased => "PremiereDate,AlbumArtist,Album,SortName",
            Self::SongRuntime => "Runtime,AlbumArtist,Album,SortName",
            Self::SongRandom => "Name",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum AlbumInitial {
    BeforeA,
    Letter(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum AlbumFacet { Genre, Rating, Tag, Year }

impl AlbumFacet {
    const ALL: [Self; 4] = [Self::Genre, Self::Rating, Self::Tag, Self::Year];

    fn query_key(self) -> (&'static str, &'static str) {
        match self {
            Self::Genre => ("Genres", "|"),
            Self::Rating => ("OfficialRatings", "|"),
            Self::Tag => ("Tags", "|"),
            Self::Year => ("Years", ","),
        }
    }
}

/// Values within one facet are alternatives and different facets are combined by Jellyfin.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct AlbumFacets([Vec<String>; 4]);

impl AlbumFacets {
    pub(crate) fn values(&self, facet: AlbumFacet) -> &[String] { &self.0[facet as usize] }

    pub(crate) fn active(&self) -> bool { self.0.iter().any(|values| !values.is_empty()) }

    /// A selected value may disappear from the server's facet catalog while an account is away.
    /// Keep it in the dialog alongside current choices so it can still be removed.
    pub(crate) fn include_selected(&mut self, selected: &Self) {
        for facet in AlbumFacet::ALL {
            let values = &mut self.0[facet as usize];
            values.extend_from_slice(selected.values(facet));
            values.sort_unstable();
            values.dedup();
        }
    }

    pub(crate) fn toggle(&mut self, facet: AlbumFacet, value: &str) {
        let values = &mut self.0[facet as usize];
        match values.binary_search_by(|entry| entry.as_str().cmp(value)) {
            Ok(index) => { values.remove(index); }
            Err(index) => values.insert(index, value.to_owned()),
        }
    }

    pub(crate) fn contains(&self, facet: AlbumFacet, value: &str) -> bool {
        self.values(facet).binary_search_by(|entry| entry.as_str().cmp(value)).is_ok()
    }

    pub(crate) fn write(&self, c: &mut nj_machine::machine::Canon) {
        for values in &self.0 {
            c.seq(values.len());
            for value in values { c.str(value); }
        }
    }

    pub(crate) fn apply(&self, mut query: Q) -> Q {
        for facet in AlbumFacet::ALL {
            let values = self.values(facet);
            if !values.is_empty() {
                let (key, separator) = facet.query_key();
                query = query.s(key, &values.join(separator));
            }
        }
        query
    }

    pub(crate) fn decode(bytes: &[u8]) -> Option<Self> {
        #[derive(Default, serde::Deserialize)]
        #[serde(default, rename_all = "PascalCase")]
        struct Reply {
            #[serde(alias = "genres")]
            genres: Vec<String>,
            #[serde(alias = "officialRatings")]
            official_ratings: Vec<String>,
            #[serde(alias = "tags")]
            tags: Vec<String>,
            #[serde(alias = "years")]
            years: Vec<u16>,
        }
        let reply: Reply = serde_json::from_slice(bytes).ok()?;
        let mut facets = Self([reply.genres, reply.official_ratings, reply.tags,
            reply.years.into_iter().map(|year| year.to_string()).collect()]);
        // The delimiter belongs to the server's query grammar. Do not present a single
        // metadata value as a choice if the server would interpret it as multiple values.
        for facet in AlbumFacet::ALL {
            let values = &mut facets.0[facet as usize];
            values.retain(|value| !value.trim().is_empty() && !value.contains(facet.query_key().1));
            values.sort_unstable();
            values.dedup();
        }
        Some(facets)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct AlbumQuery {
    pub(crate) sort: AlbumSort,
    pub(crate) descending: bool,
    pub(crate) favorites: bool,
    pub(crate) initial: Option<AlbumInitial>,
    pub(crate) facets: AlbumFacets,
    pub(crate) random_seed: u64,
}

impl AlbumQuery {
    pub(crate) fn choose_sort(&mut self, sort: AlbumSort) {
        use std::hash::{BuildHasher, RandomState};
        self.sort = sort;
        self.random_seed = if sort.is_random() { RandomState::new().hash_one(()) } else { 0 };
    }

    fn normalize(&mut self) {
        if !self.sort.is_random() { self.random_seed = 0; }
        if matches!(self.initial, Some(AlbumInitial::Letter(letter)) if !letter.is_ascii_uppercase()) {
            self.initial = None;
        }
        for facet in AlbumFacet::ALL {
            let values = &mut self.facets.0[facet as usize];
            values.retain(|value| !value.trim().is_empty() && !value.contains(facet.query_key().1));
            values.sort_unstable();
            values.dedup();
        }
    }

    fn apply(self, query: Q) -> Q {
        let fields = self.sort.fields();
        self.apply_fields(query, fields)
    }

    fn apply_songs(mut self, query: Q) -> Q {
        self.initial = None;
        let fields = if AlbumSort::SONGS.contains(&self.sort) { self.sort.fields() } else { "Album,SortName" };
        self.apply_fields(query, fields)
    }

    fn apply_fields(self, query: Q, fields: &str) -> Q {
        let query = query.s("SortBy", fields)
            .s("SortOrder", if self.descending { "Descending" } else { "Ascending" });
        let query = if self.favorites { query.s("Filters", "IsFavorite") } else { query };
        let query = self.facets.apply(query);
        match self.initial {
            Some(AlbumInitial::BeforeA) => query.s("NameLessThan", "A"),
            Some(AlbumInitial::Letter(letter)) => query.s("NameStartsWith", &letter.to_string()),
            None => query,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AlbumFilter {
    Artist(i64),
    AlbumArtist(i64),
    Genre(i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Listing {
    Libraries,
    Category { library: i64, category: Category },
    Albums { library: i64, filter: AlbumFilter },
    AlbumTracks(i64),
    PlaylistTracks(i64),
    Favorites(MusicGroup),
    ArtistAlbums(i64),
    InstantMix,
    ArtistTracks { artist: i64, library: Option<i64>, album_artist: bool },
}

impl Listing {
    pub(crate) fn is_track_list(self) -> bool {
        matches!(self, Self::AlbumTracks(_) | Self::PlaylistTracks(_)
            | Self::Category { category: Category::Tracks, .. } | Self::Favorites(MusicGroup::Songs) | Self::InstantMix | Self::ArtistTracks { .. })
    }

    pub(crate) fn uses_instant_mix(self) -> bool {
        matches!(self, Self::InstantMix | Self::Favorites(MusicGroup::Songs))
    }

    fn query(self, album_query: AlbumQuery) -> Option<Q> {
        match self {
            Self::Libraries => Some(Q::new("/UserViews")),
            Self::Category { library, category } => {
                let library = ids::guid_of(library)?;
                let query = match category {
                    Category::Suggestions => return None,
                    Category::Albums => return Some(album_query.apply(items("MusicAlbum").s("ParentId", &library))),
                    Category::Artists => return Some(album_query.apply(Q::new("/Artists").s("ParentId", &library)
                        .s("IncludeItemTypes", "Audio"))),
                    Category::AlbumArtists => return Some(album_query.apply(Q::new("/Artists/AlbumArtists").s("ParentId", &library)
                        .s("IncludeItemTypes", "MusicAlbum"))),
                    Category::Tracks => return Some(album_query.apply_songs(items("Audio").s("ParentId", &library))),
                    // Audio playlists belong to the viewer and may span several music libraries.
                    Category::Playlists => items("Playlist").s("MediaTypes", "Audio"),
                    Category::Genres => Q::new("/MusicGenres").s("ParentId", &library)
                        .s("IncludeItemTypes", "Audio"),
                };
                Some(query.s("SortBy", "SortName").s("SortOrder", "Ascending"))
            }
            Self::Albums { library, filter } => {
                let (key, id) = match filter {
                    AlbumFilter::Artist(id) => ("ArtistIds", id),
                    AlbumFilter::AlbumArtist(id) => ("AlbumArtistIds", id),
                    AlbumFilter::Genre(id) => ("GenreIds", id),
                };
                Some(items("MusicAlbum").s("ParentId", &ids::guid_of(library)?)
                    .s(key, &ids::guid_of(id)?).s("SortBy", "SortName").s("SortOrder", "Ascending"))
            }
            Self::ArtistAlbums(artist) => Some(items("MusicAlbum").s("ArtistIds", &ids::guid_of(artist)?)
                .s("SortBy", "SortName").s("SortOrder", "Ascending")),
            Self::Favorites(group) => Some(Group::Music(group).browse_query()),
            Self::InstantMix => None,
            Self::ArtistTracks { artist, library, album_artist } => {
                let key = if album_artist { "AlbumArtistIds" } else { "ArtistIds" };
                let mut query = items("Audio").s(key, &ids::guid_of(artist)?)
                    .s("SortBy", "Album,ParentIndexNumber,IndexNumber,SortName").s("SortOrder", "Ascending");
                if let Some(library) = library { query = query.s("ParentId", &ids::guid_of(library)?); }
                Some(query)
            },
            Self::AlbumTracks(album) => Some(items("Audio").s("ParentId", &ids::guid_of(album)?)
                .s("SortBy", "ParentIndexNumber,IndexNumber,SortName").s("SortOrder", "Ascending")),
            Self::PlaylistTracks(playlist) => Some(Q::new(format!("/Playlists/{}/Items", ids::guid_of(playlist)?))),
        }
    }

    fn accepts(self, item: &BaseItemDto) -> bool {
        match self {
            Self::Libraries => item.collection_type.as_deref() == Some("music"),
            Self::Category { category: Category::Albums, .. } | Self::Albums { .. } | Self::ArtistAlbums(_) => item.kind == "MusicAlbum",
            Self::Category { category: Category::Artists | Category::AlbumArtists, .. } => item.kind == "MusicArtist",
            Self::Category { category: Category::Tracks, .. } | Self::AlbumTracks(_) | Self::PlaylistTracks(_) | Self::ArtistTracks { .. } => item.kind == "Audio",
            Self::Category { category: Category::Playlists, .. } => item.kind == "Playlist"
                && item.media_type.as_deref().is_none_or(|kind| kind == "Audio"),
            Self::Category { category: Category::Genres, .. } => matches!(item.kind.as_str(), "MusicGenre" | "Genre"),
            Self::Favorites(group) => Group::Music(group).accepts(item),
            Self::InstantMix | Self::Category { category: Category::Suggestions, .. } => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum SuggestionShelf { Added, Recent, Frequent }

impl SuggestionShelf {
    pub(crate) const ALL: [Self; 3] = [Self::Added, Self::Recent, Self::Frequent];

    // The TV shows six cards per row and allows three rows' worth on the Latest rail.
    fn limit(self) -> usize {
        match self { Self::Added => 18, Self::Recent | Self::Frequent => 6 }
    }

    fn read(self, library: i64, user: &str, send: impl FnOnce(&str) -> Option<Vec<u8>>)
        -> Option<Vec<Suggestion>> {
        let parent = ids::guid_of(library)?;
        let query = match self {
            Self::Added => Q::new("/Items/Latest").s("IncludeItemTypes", "Audio").b("GroupItems", true),
            Self::Recent => items("Audio").s("SortBy", "DatePlayed")
                .s("SortOrder", "Descending").s("Filters", "IsPlayed"),
            Self::Frequent => items("Audio").s("SortBy", "PlayCount")
                .s("SortOrder", "Descending").s("Filters", "IsPlayed"),
        };
        let query = query.s("ParentId", &parent).s("userId", user).i("Limit", self.limit() as i64)
            .s("ImageTypeLimit", "1").s("EnableImageTypes", "Primary").b("EnableTotalRecordCount", false);
        let bytes = send(&query.build())?;
        let items: Vec<BaseItemDto> = if self == Self::Added {
            serde_json::from_slice(&bytes).ok()?
        } else {
            serde_json::from_slice::<QueryResult<BaseItemDto>>(&bytes).ok()?.items
        };
        Some(items.into_iter().enumerate().take(self.limit()).filter_map(|(position, item)| {
            let album = item.kind == "MusicAlbum";
            if !(item.kind == "Audio" || album && self == Self::Added) { return None; }
            Some(Suggestion { album, row: Row::from_item(item, position)? })
        }).collect())
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Suggestion {
    pub(crate) album: bool,
    pub(crate) row: Row,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum SearchKind { Playlists, Artists, Albums, Songs }

impl SearchKind {
    pub(crate) const ALL: [Self; 4] = [Self::Playlists, Self::Artists, Self::Albums, Self::Songs];

    fn listing(self, library: i64) -> Listing {
        let category = match self {
            Self::Playlists => Category::Playlists,
            Self::Artists => Category::Artists,
            Self::Albums => Category::Albums,
            Self::Songs => Category::Tracks,
        };
        Listing::Category { library, category }
    }

    fn read(self, library: i64, start: usize, user: &str, term: &str,
        send: impl FnOnce(&str) -> Option<Vec<u8>>,
    ) -> Option<Page<SearchRow>> {
        let term = term.trim();
        if term.is_empty() { return None; }
        let listing = self.listing(library);
        let mut query = listing.query(AlbumQuery::default())?.s("SearchTerm", term)
            .s("Fields", "PrimaryImageAspectRatio");
        // The Playlists tab can span libraries. Search follows the selected library's scope.
        if self == Self::Playlists { query = query.s("ParentId", &ids::guid_of(library)?); }
        read_items(listing, start, user, query, send, |item, position| {
            let aspect = item.primary_image_aspect_ratio.filter(|ratio| ratio.is_finite() && *ratio > 0.0);
            let year = item.production_year.filter(|year| *year > 0);
            Row::from_item(item, position).map(|row| SearchRow { row, aspect, year })
        })
    }
}

fn items(kind: &str) -> Q { Q::new("/Items").b("Recursive", true).s("IncludeItemTypes", kind) }

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Row {
    pub(crate) id: i64,
    pub(crate) name: String,
    pub(crate) artwork: String,
    pub(crate) artist: String,
    pub(crate) album: String,
    pub(crate) duration_ms: i64,
    pub(crate) disc: Option<i64>,
    pub(crate) track: Option<i64>,
    /// The absolute position distinguishes repeated occurrences in a playlist.
    pub(crate) position: usize,
}

impl Row {
    pub(crate) fn from_item(item: BaseItemDto, position: usize) -> Option<Self> {
        let id = ids::intern(&item.id);
        if id == 0 { return None; }
        let mut artwork = images::primary(&item);
        if artwork.is_empty() {
            if let Some(album_id) = &item.album_id {
                artwork = images::art_path(album_id, "thumb", item.album_primary_image_tag.as_deref());
            }
        }
        let artists = item.artists.unwrap_or_default();
        let artist = if artists.is_empty() {
            item.album_artist.unwrap_or_default()
        } else { artists.join(", ") };
        Some(Self { id, name: item.name, artwork, artist,
            album: item.album.unwrap_or_default(),
            duration_ms: ticks::to_ms(item.run_time_ticks.unwrap_or(0)),
            disc: item.parent_index_number, track: item.index_number, position })
    }
}

#[derive(Debug)]
pub(crate) struct SearchRow {
    pub(crate) row: Row,
    pub(crate) aspect: Option<f64>,
    pub(crate) year: Option<i64>,
}

/// Account-bound metadata for an album, audio playlist or music artist.
#[derive(Debug)]
pub(crate) struct MusicParentDetail {
    pub(crate) row: Row,
    pub(crate) aspect: Option<f64>,
    pub(crate) genres: Vec<String>,
    pub(crate) favorite: bool,
    pub(crate) artist: Option<(i64, String)>,
    pub(crate) can_edit: bool,
}

impl MusicParentDetail {
    fn decode(parent: i64, kind: &str, data: &[u8]) -> Option<Self> {
        let item: BaseItemDto = serde_json::from_slice(data).ok()?;
        if (item.kind != kind && !(kind == "Audio" && item.kind == "AudioBook")) || ids::guid_of(parent)? != item.id { return None; }
        if kind == "Playlist" && item.media_type.as_deref().is_some_and(|media| media != "Audio") { return None; }
        let aspect = item.primary_image_aspect_ratio.filter(|ratio| ratio.is_finite() && *ratio > 0.0);
        let genres = item.genres.clone();
        let favorite = item.user_data.as_ref().is_some_and(|data| data.is_favorite);
        let artist = item.album_artists.first().and_then(|artist| {
            let id = ids::intern(&artist.id);
            (id != 0 && !artist.name.is_empty()).then(|| (id, artist.name.clone()))
        });
        Some(Self { row: Row::from_item(item, 0)?, aspect, genres, favorite, artist, can_edit: false })
    }
}

/// A browse reply with optional parent metadata. A detail failure does not hide
/// an otherwise usable song list, and a subsequent page can retry the metadata.
pub(crate) struct BrowseReply {
    pub(crate) page: Page,
    pub(crate) detail: Option<MusicParentDetail>,
}

#[derive(Debug)]
pub(crate) struct Page<T = Row> {
    pub(crate) rows: Vec<T>,
    pub(crate) next: Option<usize>,
    pub(crate) total: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub(crate) enum ArtistView { List = 0, #[default] Poster = 1, PosterCard = 2 }

impl ArtistView {
    pub(crate) const ALL: [Self; 3] = [Self::List, Self::Poster, Self::PosterCard];
}

/// Local query and display choices indexed by Albums, Album Artists and Artists in that order.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct BrowsePreferences {
    pub(crate) queries: [AlbumQuery; 3],
    pub(crate) artist_views: [ArtistView; 3],
    pub(crate) songs: AlbumQuery,
}

impl BrowsePreferences {
    pub(crate) fn normalize(&mut self) {
        for query in &mut self.queries { query.normalize(); }
        if !AlbumSort::ALBUMS.contains(&self.queries[0].sort) {
            self.queries[0].choose_sort(AlbumSort::Name);
        }
        self.songs.normalize();
        self.songs.initial = None;
        if !AlbumSort::SONGS.contains(&self.songs.sort) { self.songs.choose_sort(AlbumSort::Name); }
        for query in &mut self.queries[1..] {
            query.choose_sort(AlbumSort::Name);
            query.descending = false;
        }
    }
}

/// Reads only the live user's retained local library settings. No network or disk IO here.
pub(crate) fn browse_preferences(sid: ServerId, binding: Binding, library: i64) -> BrowsePreferences {
    let Some(session) = Session::capture(sid, binding) else { return BrowsePreferences::default(); };
    let Some(guid) = ids::guid_of(library) else { return BrowsePreferences::default(); };
    let Some(client) = catalog::client_for(sid) else { return BrowsePreferences::default(); };
    if !session.0.is_current() { return BrowsePreferences::default(); }
    super::store::music_preferences(&client.origin().server_url(), &session.0.user, &guid)
}

/// Updates the retained roster on the application loop, before another screen can reopen the
/// library. The caller schedules persistence through the existing storage worker.
pub(crate) fn remember_browse_preferences(sid: ServerId, binding: Binding, library: i64,
    category: Category, query: AlbumQuery, view: ArtistView) -> bool {
    let (Some(session), Some(guid), Some(client)) =
        (Session::capture(sid, binding), ids::guid_of(library), catalog::client_for(sid)) else { return false; };
    if !session.0.is_current() { return false; }
    super::store::update_music_preferences(&client.origin().server_url(), &session.0.user, &guid, category, query, view)
}

/// Lets a mounted screen discard all rows as soon as its sign-in changes.
pub(crate) type Binding = (u32, u32);

pub(crate) fn binding(sid: ServerId) -> Option<Binding> {
    if catalog::current_server() != sid { return None; }
    let client = catalog::client_for(sid)?;
    Some((client.instance_gen(), client.token_gen()))
}

/// Request the original bytes with Jellyfin's static audio route. The origin
/// and API prefix come from the same signed-in server as the track.
pub(crate) fn original_audio(sid: ServerId, binding: Binding, track: i64) -> Option<catalog::StreamUrl> {
    let session = SignedIn::capture(sid).ok()?;
    if session.binding() != binding || !session.is_current() { return None; }
    let jf = catalog::client_for(sid)?.jf()?;
    let id = ids::guid_of(track)?;
    let path = super::url::with_api_key(&format!("/Audio/{id}/stream?static=true"), &jf.token());
    if !session.is_current() { return None; }
    let origin = jf.origin();
    Some(catalog::StreamUrl { origin: origin.root(), path: origin.api(origin.relative(&path)) })
}

#[derive(Clone, Copy)]
pub(crate) enum PlaybackEvent { Started, Progress, Stopped }

#[derive(Clone, Debug)]
pub(crate) struct LyricLine {
    pub(crate) text: String,
    pub(crate) start_ms: Option<u64>,
}

pub(crate) struct Session(SignedIn);

impl Session {
    pub(crate) fn capture(sid: ServerId, binding: Binding) -> Option<Self> {
        let session = SignedIn::capture(sid).ok()?;
        (session.binding() == binding).then_some(Self(session))
    }

    /// Fetch a queue from the same raw playlist or album order as browsing.
    /// Stop at each page boundary when the caller retires the queue.
    #[cfg(test)]
    pub(crate) fn queue(&self, listing: Listing, wanted: &Row, cancelled: impl Fn() -> bool) -> Option<(Vec<Row>, usize)> {
        self.queue_with_options(listing, wanted, AlbumQuery::default(), cancelled)
    }

    pub(crate) fn queue_with_options(&self, listing: Listing, wanted: &Row, query: AlbumQuery,
        cancelled: impl Fn() -> bool) -> Option<(Vec<Row>, usize)> {
        if !listing.is_track_list() { return None; }
        if query.sort == AlbumSort::SongRandom {
            let page = self.random_music(listing, query, &cancelled)?;
            let cursor = page.rows.iter().position(|row| row.id == wanted.id)?;
            return Some((page.rows, cursor));
        }
        let mut start = 0;
        let mut rows = Vec::new();
        loop {
            if cancelled() { return None; }
            let page = self.browse(listing, start, query.clone())?;
            rows.extend(page.rows);
            let Some(next) = page.next else { break; };
            start = next;
        }
        let cursor = rows.iter().position(|row| row.id == wanted.id && row.position == wanted.position)
            .or_else(|| rows.iter().position(|row| row.id == wanted.id))?;
        Some((rows, cursor))
    }

    /// Resolve the selected occurrence in the exact ordered listing and keep its suffix.
    pub(crate) fn queue_suffix(&self, listing: Listing, wanted: &Row, query: AlbumQuery,
        cancelled: impl Fn() -> bool) -> Option<(Vec<Row>, usize)> {
        let (mut rows, cursor) = self.queue_with_options(listing, wanted, query, cancelled)?;
        let selected = rows.get(cursor)?;
        if selected.position != wanted.position && rows.iter().filter(|row| row.id == wanted.id).count() != 1 {
            return None;
        }
        Some((rows.split_off(cursor), 0))
    }

    /// Jellyfin Web uses the generic item mix endpoint and starts at the server's first result.
    pub(crate) fn instant_mix(&self, seed: i64) -> Option<Vec<Row>> {
        let id = ids::guid_of(seed)?;
        let path = Q::new(format!("/Items/{id}/InstantMix")).s("userId", &self.0.user)
            .i("Limit", 200).s("ImageTypeLimit", "1").s("EnableImageTypes", "Primary").build();
        let bytes = self.0.send(Method::Get, &path, None).ok()?;
        let result: QueryResult<BaseItemDto> = serde_json::from_slice(&bytes).ok()?;
        let rows: Vec<_> = result.items.into_iter().enumerate()
            .filter(|(_, item)| item.kind == "Audio")
            .filter_map(|(position, item)| Row::from_item(item, position)).collect();
        (!rows.is_empty()).then_some(rows)
    }

    #[cfg(test)]
    pub(crate) fn read(&self, listing: Listing, start: usize) -> Option<Page> {
        self.browse(listing, start, AlbumQuery::default())
    }

    pub(crate) fn search(&self, library: i64, kind: SearchKind, start: usize, term: &str) -> Option<Page<SearchRow>> {
        kind.read(library, start, &self.0.user, term, |path| self.0.send(Method::Get, path, None).ok())
    }

    pub(crate) fn report_playback(&self, event: PlaybackEvent, report: &super::models::PlaybackReport) -> bool {
        let endpoint = match event {
            PlaybackEvent::Started => "/Sessions/Playing",
            PlaybackEvent::Progress => "/Sessions/Playing/Progress",
            PlaybackEvent::Stopped => "/Sessions/Playing/Stopped",
        };
        serde_json::to_vec(report).is_ok_and(|body| self.0.send(Method::Post, endpoint, Some(&body)).is_ok())
    }

    pub(crate) fn suggestions(&self, library: i64, shelf: SuggestionShelf) -> Option<Vec<Suggestion>> {
        shelf.read(library, &self.0.user, |path| self.0.send(Method::Get, path, None).ok())
    }

    pub(crate) fn category_facets(&self, library: i64, category: Category) -> Option<AlbumFacets> {
        let query = Q::new("/Items/Filters").s("userId", &self.0.user)
            .s("ParentId", &ids::guid_of(library)?);
        let query = match category {
            Category::Albums => query.s("IncludeItemTypes", "MusicAlbum"),
            Category::Tracks => query.s("IncludeItemTypes", "Audio"),
            Category::Artists | Category::AlbumArtists => query,
            _ => return None,
        };
        AlbumFacets::decode(&self.0.send(Method::Get, &query.build(), None).ok()?)
    }

    pub(crate) fn complete_listing(&self, listing: Listing, cancelled: impl Fn() -> bool) -> Option<(Vec<Row>, usize)> {
        if !matches!(listing, Listing::Category { category: Category::Tracks, .. } | Listing::AlbumTracks(_) | Listing::PlaylistTracks(_) | Listing::ArtistTracks { .. }) { return None; }
        let rows = complete_music_rows(listing, AlbumQuery::default(), &self.0.user, &cancelled,
            |path| self.0.send(Method::Get, path, None).ok())?;
        (!rows.is_empty()).then_some((rows, 0))
    }

    fn random_music(&self, listing: Listing, query: AlbumQuery, cancelled: &impl Fn() -> bool) -> Option<Page> {
        random_music_page(listing, query, &self.0.user, cancelled,
            |path| self.0.send(Method::Get, path, None).ok())
    }

    pub(crate) fn browse_with_parent(&self, listing: Listing, start: usize, query: AlbumQuery, want_detail: bool) -> Option<BrowseReply> {
        let page = self.browse(listing, start, query)?;
        let detail = match listing {
            Listing::AlbumTracks(album) if want_detail => self.parent_detail(album, "MusicAlbum"),
            Listing::PlaylistTracks(playlist) if want_detail => self.parent_detail(playlist, "Playlist"),
            Listing::ArtistAlbums(artist)
            | Listing::Albums { filter: AlbumFilter::Artist(artist) | AlbumFilter::AlbumArtist(artist), .. } if want_detail =>
                self.parent_detail(artist, "MusicArtist"),
            _ => None,
        };
        Some(BrowseReply { page, detail })
    }

    /// Refresh the already-loaded prefix after a playlist mutation without losing a far-down card.
    pub(crate) fn refresh_playlist_prefix(&self, listing: Listing, loaded: usize, want_detail: bool) -> Option<BrowseReply> {
        if !matches!(listing, Listing::Category { category: Category::Playlists, .. } | Listing::Favorites(MusicGroup::Playlists) | Listing::PlaylistTracks(_)) {
            return None;
        }
        let mut reply = self.browse_with_parent(listing, 0, AlbumQuery::default(), want_detail)?;
        while reply.page.rows.len() < loaded {
            let Some(start) = reply.page.next else { break; };
            let page = self.browse(listing, start, AlbumQuery::default())?;
            if page.next.is_some_and(|next| next <= start) { return None; }
            reply.page.rows.extend(page.rows);
            reply.page.total = page.total;
            reply.page.next = page.next;
        }
        Some(reply)
    }

    pub(crate) fn album_of_song(&self, song: i64) -> Option<(i64, String)> {
        let id = ids::guid_of(song)?;
        let path = Q::new(format!("/Items/{id}")).s("userId", &self.0.user).build();
        let bytes = self.0.send(Method::Get, &path, None).ok()?;
        let item: BaseItemDto = serde_json::from_slice(&bytes).ok()?;
        if item.kind != "Audio" || item.id != id { return None; }
        let album = ids::intern(item.album_id.as_deref()?);
        let name = item.album.filter(|name| !name.is_empty())?;
        (album != 0).then_some((album, name))
    }

    pub(crate) fn album_artist_of_item(&self, item: i64, album: bool) -> Option<(i64, String)> {
        self.parent_detail(item, if album { "MusicAlbum" } else { "Audio" })?.artist
    }

    pub(crate) fn lyrics(&self, song: i64) -> Option<Vec<LyricLine>> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Response { lyrics: Vec<Line> }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Line { text: String, start: Option<i64> }

        let id = ids::guid_of(song)?;
        let bytes = self.0.send(Method::Get, &format!("/Audio/{id}/Lyrics"), None).ok()?;
        let response: Response = serde_json::from_slice(&bytes).ok()?;
        Some(response.lyrics.into_iter().map(|line| LyricLine {
            text: line.text,
            start_ms: line.start.and_then(|ticks| u64::try_from(ticks::to_ms(ticks)).ok()),
        }).collect())
    }

    pub(crate) fn song_favorite(&self, song: i64) -> Option<bool> {
        let id = ids::guid_of(song)?;
        let path = Q::new(format!("/Items/{id}")).s("userId", &self.0.user).build();
        let data = self.0.send(Method::Get, &path, None).ok()?;
        let item: BaseItemDto = serde_json::from_slice(&data).ok()?;
        if item.kind != "Audio" || item.id != id { return None; }
        Some(item.user_data.is_some_and(|data| data.is_favorite))
    }

    pub(crate) fn set_item_favorite(&self, item: i64, favorite: bool) -> Option<bool> {
        let id = ids::guid_of(item)?;
        let path = Q::new(format!("/UserFavoriteItems/{id}")).s("userId", &self.0.user).build();
        self.0.send(if favorite { Method::Post } else { Method::Delete }, &path, None).ok()?;
        Some(favorite)
    }

    fn parent_detail(&self, item: i64, kind: &str) -> Option<MusicParentDetail> {
        let id = ids::guid_of(item)?;
        let path = Q::new(format!("/Items/{id}")).s("userId", &self.0.user)
            .s("Fields", "Genres,PrimaryImageAspectRatio").build();
        let bytes = self.0.send(Method::Get, &path, None).ok()?;
        let mut detail = MusicParentDetail::decode(item, kind, &bytes)?;
        if kind == "Playlist" {
            detail.can_edit = super::playlists::can_edit(&id, &self.0.user, &mut |method, path, payload| {
                let body = payload.map(|value| value.to_string());
                Ok(self.0.send(method, path, body.as_deref().map(str::as_bytes))?)
            });
        }
        Some(detail)
    }

    pub(crate) fn browse(&self, listing: Listing, start: usize, album_query: AlbumQuery) -> Option<Page> {
        if album_query.sort.is_random() {
            if start != 0 { return None; }
            return self.random_music(listing, album_query, &|| false);
        }
        read_page_with_options(listing, start, &self.0.user, album_query,
            |path| self.0.send(Method::Get, path, None).ok())
    }
}

/// Jellyfin's Random ordering is evaluated independently per request. Fetch the filtered
/// library in a stable order and assign one seeded permutation, then publish the whole
/// result so the UI and queue never concatenate independently shuffled server pages.
fn random_music_page(listing: Listing, mut query: AlbumQuery, user: &str, cancelled: &impl Fn() -> bool,
    send: impl FnMut(&str) -> Option<Vec<u8>>) -> Option<Page> {
    let seed = query.random_seed;
    let descending = query.descending;
    let stable = match (listing, query.sort) {
        (Listing::Category { category: Category::Tracks, .. }, AlbumSort::SongRandom) => AlbumSort::SongName,
        (Listing::Category { category: Category::Albums, .. }, AlbumSort::AlbumRandom) => AlbumSort::Name,
        _ => return None,
    };
    query.choose_sort(stable);
    query.descending = false;
    let mut rows = complete_music_rows(listing, query, user, cancelled, send)?;
    use std::hash::{DefaultHasher, Hash, Hasher};
    rows.sort_by_cached_key(|row| {
        let mut hash = DefaultHasher::new();
        (seed, row.id).hash(&mut hash);
        (hash.finish(), row.id)
    });
    if descending { rows.reverse(); }
    for (position, row) in rows.iter_mut().enumerate() { row.position = position; }
    Some(Page { total: rows.len(), rows, next: None })
}

fn complete_music_rows(listing: Listing, query: AlbumQuery, user: &str, cancelled: &impl Fn() -> bool,
    mut send: impl FnMut(&str) -> Option<Vec<u8>>) -> Option<Vec<Row>> {
    if !matches!(listing, Listing::Category { category: Category::Albums | Category::Tracks, .. } | Listing::AlbumTracks(_) | Listing::PlaylistTracks(_) | Listing::ArtistTracks { .. }) { return None; }
    let mut start = 0;
    let mut rows = Vec::new();
    let mut seen = std::collections::HashSet::new();
    loop {
        if cancelled() { return None; }
        let page = read_page_with_options(listing, start, user, query.clone(), &mut send)?;
        for row in page.rows {
            // A playlist can contain the same recording more than once. Its ordered
            // occurrences have distinct positions and must all reach the queue.
            if !matches!(listing, Listing::PlaylistTracks(_)) && !seen.insert(row.id) { return None; }
            rows.push(row);
        }
        let Some(next) = page.next else {
            if rows.len() != page.total { return None; }
            break;
        };
        start = next;
    }
    Some(rows)
}

#[cfg(test)]
fn read_page(listing: Listing, start: usize, user: &str, send: impl FnOnce(&str) -> Option<Vec<u8>>) -> Option<Page> {
    read_page_with_options(listing, start, user, AlbumQuery::default(), send)
}

fn read_page_with_options(listing: Listing, start: usize, user: &str, album_query: AlbumQuery,
    send: impl FnOnce(&str) -> Option<Vec<u8>>,
) -> Option<Page> {
    read_items(listing, start, user, listing.query(album_query)?, send, Row::from_item)
}

fn read_items<T>(listing: Listing, start: usize, user: &str, query: Q,
    send: impl FnOnce(&str) -> Option<Vec<u8>>,
    convert: impl Fn(BaseItemDto, usize) -> Option<T>,
) -> Option<Page<T>> {
    let mut query = query.s("userId", user).s("ImageTypeLimit", "1").s("EnableImageTypes", "Primary");
    if listing != Listing::Libraries {
        query = query.i("StartIndex", i64::try_from(start).ok()?)
            .i("Limit", PAGE_SIZE as i64).b("EnableTotalRecordCount", true);
    }
    let reply: QueryResult<BaseItemDto> = serde_json::from_slice(&send(&query.build())?).ok()?;
    let (items, total) = if listing == Listing::Libraries {
        let libraries: Vec<_> = reply.items.into_iter().filter(|item| listing.accepts(item)).collect();
        let total = libraries.len();
        (libraries.into_iter().skip(start).take(PAGE_SIZE).collect::<Vec<_>>(), total)
    } else {
        (reply.items, usize::try_from(reply.total_record_count).unwrap_or(0))
    };
    let end = start.checked_add(items.len())?;
    let next = (!items.is_empty() && end < total).then_some(end);
    let rows = items.into_iter().enumerate().filter(|(_, item)| listing.accepts(item))
        .filter_map(|(index, item)| convert(item, start + index)).collect();
    Some(Page { rows, next, total })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn searching_music_keeps_scope_kind_and_term_on_later_pages() {
        let guid = "d311100000000000000000000000099";
        let library = ids::intern(guid);
        for (kind, path, wanted, item_type) in [
            (SearchKind::Playlists, "/Items?", "Playlist", "Playlist"),
            (SearchKind::Artists, "/Artists?", "Audio", "MusicArtist"),
            (SearchKind::Albums, "/Items?", "MusicAlbum", "MusicAlbum"),
            (SearchKind::Songs, "/Items?", "Audio", "Audio"),
        ] {
            let page = kind.read(library, 60, "listener", "  Écho & son  ", |url| {
                assert!(url.starts_with(path), "{url}");
                for param in [format!("ParentId={guid}"), format!("IncludeItemTypes={wanted}"),
                    "userId=listener".into(), "StartIndex=60".into(), "SearchTerm=%C3%89cho%20%26%20son".into(),
                    "Fields=PrimaryImageAspectRatio".into()] {
                    assert!(url.contains(&param), "{url} missing {param}");
                }
                if kind == SearchKind::Playlists { assert!(url.contains("MediaTypes=Audio"), "{url}"); }
                serde_json::to_vec(&json!({"Items":[
                    {"Id":"92b6231248dc43d5856992538a3d287b", "Type":item_type, "Name":"Écho",
                        "PrimaryImageAspectRatio":0.67, "ProductionYear":2026},
                    {"Id":"2020882ef3c0462da4390b9a2c39da0c", "Type":"Movie", "Name":"Écho"}
                ], "TotalRecordCount":80})).ok()
            }).expect("scoped music results");
            assert_eq!(page.rows.len(), 1);
            assert_eq!(page.rows[0].row.position, 60);
            assert_eq!(page.rows[0].aspect, Some(0.67));
            assert_eq!(page.rows[0].year, Some(2026));
            assert_eq!(page.next, Some(62));
        }
    }

    #[test]
    fn suggestions_use_grouped_latest_and_account_scoped_play_history() {
        let guid = "d311100000000000000000000000099";
        let library = ids::intern(guid);
        let album = json!({"Id":"92b6231248dc43d5856992538a3d287b", "Type":"MusicAlbum", "Name":"Album"});
        let audio = json!({"Id":"2020882ef3c0462da4390b9a2c39da0c", "Type":"Audio", "Name":"Track"});
        for shelf in SuggestionShelf::ALL {
            let rows = shelf.read(library, "listener", |path| {
                for param in [format!("ParentId={guid}"), "IncludeItemTypes=Audio".into(), "userId=listener".into()] {
                    assert!(path.contains(&param), "{path} missing {param}");
                }
                let fixture = if shelf == SuggestionShelf::Added {
                    assert!(path.starts_with("/Items/Latest?") && path.contains("GroupItems=true"));
                    json!([album, audio])
                } else {
                    let sort = if shelf == SuggestionShelf::Recent { "DatePlayed" } else { "PlayCount" };
                    assert!(path.starts_with("/Items?") && path.contains("Filters=IsPlayed"));
                    assert!(path.contains(&format!("SortBy={sort}")) && path.contains("SortOrder=Descending"));
                    json!({"Items":[audio, album]})
                };
                serde_json::to_vec(&fixture).ok()
            }).expect("suggestions response");
            let labels: Vec<_> = rows.iter().map(|item| (item.album, item.row.name.as_str())).collect();
            if shelf == SuggestionShelf::Added {
                assert_eq!(labels, [(true, "Album"), (false, "Track")]);
            } else {
                assert_eq!(labels, [(false, "Track")]);
            }
        }
    }

    #[test]
    fn album_detail_links_the_first_album_artist_and_ignores_absent_identity() {
        let album = "f1a11222333344445555666677778888";
        let artist = "f1b11222333344445555666677778888";
        let id = ids::intern(album);
        let mut item = serde_json::json!({
            "Id": album, "Name": "Album", "Type": "MusicAlbum",
            "AlbumArtists": [{"Id": artist, "Name": "Artist"}, {"Id": "f1c11222333344445555666677778888", "Name": "Second"}]
        });
        let detail = MusicParentDetail::decode(id, "MusicAlbum", &serde_json::to_vec(&item).unwrap()).unwrap();
        assert_eq!(detail.artist, Some((ids::intern(artist), "Artist".into())));
        item["AlbumArtists"] = serde_json::json!([{"Id": "", "Name": "Unknown"}]);
        let detail = MusicParentDetail::decode(id, "MusicAlbum", &serde_json::to_vec(&item).unwrap()).unwrap();
        assert!(detail.artist.is_none());
    }

    #[test]
    fn album_options_are_scoped_to_the_library_and_stay_on_later_pages() {
        let guid = "d311100000000000000000000000099";
        let listing = Listing::Category { library: ids::intern(guid), category: Category::Albums };
        let options = AlbumQuery { sort: AlbumSort::Released, descending: true,
            favorites: true, initial: Some(AlbumInitial::BeforeA), ..Default::default() };
        let page = read_page_with_options(listing, 60, "listener", options, |path| {
            assert!(path.starts_with("/Items?"));
            for value in [format!("ParentId={guid}"), "IncludeItemTypes=MusicAlbum".into(),
                "SortBy=ProductionYear%2CPremiereDate%2CSortName".into(), "SortOrder=Descending".into(),
                "Filters=IsFavorite".into(), "NameLessThan=A".into(),
                "userId=listener".into(), "StartIndex=60".into()] {
                assert!(path.contains(&value), "{path} missing {value}");
            }
            Some(br#"{"Items":[],"TotalRecordCount":60}"#.to_vec())
        }).expect("filtered page");
        assert!(page.rows.is_empty() && page.next.is_none());
    }

    #[test]
    fn song_library_uses_album_sort_for_every_page() {
        let guid = "d311100000000000000000000000099";
        let listing = Listing::Category { library: ids::intern(guid), category: Category::Tracks };
        for start in [0, 60] {
            let page = read_page(listing, start, "listener", |path| {
                for value in [format!("ParentId={guid}"), "IncludeItemTypes=Audio".into(),
                    "SortBy=Album%2CSortName".into(), "SortOrder=Ascending".into(),
                    format!("StartIndex={start}")] {
                    assert!(path.contains(&value), "{path} missing {value}");
                }
                Some(br#"{"Items":[],"TotalRecordCount":60}"#.to_vec())
            }).expect("song page");
            assert!(page.rows.is_empty());
        }
    }

    #[test]
    fn song_sort_and_filter_options_are_applied_to_every_page() {
        let guid = "d311100000000000000000000000099";
        let listing = Listing::Category { library: ids::intern(guid), category: Category::Tracks };
        let mut facets = AlbumFacets::default();
        facets.toggle(AlbumFacet::Genre, "Jazz");
        let fields = ["Name", "Album%2CAlbumArtist%2CSortName", "AlbumArtist%2CAlbum%2CSortName",
            "Artist%2CAlbum%2CSortName", "DateCreated%2CSortName", "DatePlayed%2CSortName",
            "PlayCount%2CSortName", "PremiereDate%2CAlbumArtist%2CAlbum%2CSortName", "Runtime%2CAlbumArtist%2CAlbum%2CSortName"];
        for (sort, fields) in AlbumSort::SONGS.into_iter().zip(fields) {
            let query = AlbumQuery { sort, descending: true, favorites: true, facets: facets.clone(), ..Default::default() };
            let page = read_page_with_options(listing, 60, "listener", query, |path| {
                for value in [format!("ParentId={guid}"), format!("SortBy={fields}"),
                    "IncludeItemTypes=Audio".into(), "SortOrder=Descending".into(), "Genres=Jazz".into(),
                    "Filters=IsFavorite".into(), "StartIndex=60".into()] {
                    assert!(path.contains(&value), "{path} missing {value}");
                }
                Some(br#"{"Items":[],"TotalRecordCount":60}"#.to_vec())
            }).expect("filtered song page");
            assert!(page.rows.is_empty());
        }
    }

    #[test]
    fn random_album_and_song_order_is_seeded_across_all_filtered_pages() {
        for (category, sort, field, kind) in [(Category::Tracks, AlbumSort::SongRandom, "Name", "Audio"),
            (Category::Albums, AlbumSort::AlbumRandom, "SortName", "MusicAlbum")] {
            let listing = Listing::Category { library: ids::intern("d311100000000000000000000000099"), category };
            let mut facets = AlbumFacets::default();
            facets.toggle(AlbumFacet::Genre, "Jazz");
            let query = AlbumQuery { sort, random_seed: 123, facets, ..Default::default() };
            let mut calls = Vec::new();
            let mut send = |path: &str| {
                assert!(path.contains("Genres=Jazz") && path.contains(&format!("SortBy={field}")) && path.contains("SortOrder=Ascending"));
                let start = if path.contains("StartIndex=60") { 60 } else { 0 };
                calls.push(start);
                let items: Vec<_> = (start..(start + 60).min(63)).map(|index| serde_json::json!({
                    "Id": format!("{:013x}0000000000000000000", index + 1), "Name": format!("Song {index}"), "Type": kind
                })).collect();
                serde_json::to_vec(&serde_json::json!({"Items":items,"TotalRecordCount":63})).ok()
            };
            let first = random_music_page(listing, query.clone(), "listener", &|| false, &mut send).unwrap();
            let second = random_music_page(listing, query.clone(), "listener", &|| false, &mut send).unwrap();
            let reversed = random_music_page(listing, AlbumQuery { descending: true, ..query }, "listener", &|| false, &mut send).unwrap();
            assert_eq!(calls, [0, 60, 0, 60, 0, 60]);
            assert_eq!(first.rows, second.rows);
            assert_eq!(first.total, 63);
            assert!(first.next.is_none());
            assert_eq!(first.rows.iter().map(|row| row.position).collect::<Vec<_>>(), (0..63).collect::<Vec<_>>());
            assert_eq!(first.rows.iter().map(|row| row.id).collect::<Vec<_>>(), reversed.rows.iter().rev().map(|row| row.id).collect::<Vec<_>>());
            assert_eq!(first.rows.iter().map(|row| row.id).collect::<std::collections::HashSet<_>>().len(), 63);
        }
    }

    #[test]
    fn artist_filters_and_initial_use_their_own_library_endpoint_on_every_page() {
        let guid = "d311100000000000000000000000099";
        let mut facets = AlbumFacets::default();
        facets.toggle(AlbumFacet::Genre, "Jazz");
        let query = AlbumQuery { favorites: true, initial: Some(AlbumInitial::Letter('S')),
            facets, ..Default::default() };
        for (category, endpoint, kind) in [(Category::Artists, "/Artists?", "Audio"),
            (Category::AlbumArtists, "/Artists/AlbumArtists?", "MusicAlbum")] {
            let listing = Listing::Category { library: ids::intern(guid), category };
            let page = read_page_with_options(listing, 60, "listener", query.clone(), |path| {
                assert!(path.starts_with(endpoint), "{path}");
                for value in [format!("ParentId={guid}"), format!("IncludeItemTypes={kind}"),
                    "Filters=IsFavorite".into(), "NameStartsWith=S".into(), "Genres=Jazz".into(),
                    "userId=listener".into(), "StartIndex=60".into()] {
                    assert!(path.contains(&value), "{path} missing {value}");
                }
                Some(br#"{"Items":[],"TotalRecordCount":60}"#.to_vec())
            }).expect("filtered artist page");
            assert!(page.rows.is_empty() && page.next.is_none());
            assert_eq!(page.total, 60);
        }
    }

    #[test]
    fn album_facets_keep_distinct_values_and_combine_on_every_page() {
        let catalog = AlbumFacets::decode(br#"{"Genres":["Jazz","Rhythm & Blues","Jazz","a|b"],
            "OfficialRatings":["PG"],"Tags":["A & B",""],"Years":[2001,1999,2001]}"#).unwrap();
        assert_eq!(catalog.values(AlbumFacet::Genre), ["Jazz", "Rhythm & Blues"]);
        assert_eq!(catalog.values(AlbumFacet::Year), ["1999", "2001"]);
        let mut facets = AlbumFacets::default();
        facets.toggle(AlbumFacet::Genre, "Rhythm & Blues");
        facets.toggle(AlbumFacet::Genre, "Jazz");
        facets.toggle(AlbumFacet::Rating, "PG");
        facets.toggle(AlbumFacet::Tag, "A & B");
        facets.toggle(AlbumFacet::Year, "2001");
        facets.toggle(AlbumFacet::Year, "1999");
        let listing = Listing::Category { library: ids::intern("d311100000000000000000000000098"), category: Category::Albums };
        let query = AlbumQuery { facets: facets.clone(), ..Default::default() };
        read_page_with_options(listing, 60, "listener", query, |path| {
            for value in ["Genres=Jazz%7CRhythm%20%26%20Blues", "OfficialRatings=PG",
                "Tags=A%20%26%20B", "Years=1999%2C2001", "StartIndex=60"] {
                assert!(path.contains(value), "{path} missing {value}");
            }
            Some(br#"{"Items":[]}"#.to_vec())
        }).expect("faceted album page");
        facets.toggle(AlbumFacet::Genre, "Jazz");
        assert_eq!(facets.values(AlbumFacet::Genre), ["Rhythm & Blues"]);
    }

    #[test]
    fn libraries_exclude_video_and_are_scoped_to_the_viewer() {
        let page = read_page(Listing::Libraries, 0, "listener", |path| {
            assert!(path.starts_with("/UserViews?"));
            assert!(path.contains("userId=listener"));
            Some(json!({
                "Items": [
                    {"Id":"d311100000000000000000000000001","Name":"Record collection","CollectionType":"music","Type":"CollectionFolder"},
                    {"Id":"d311100000000000000000000000002","Name":"Films","CollectionType":"movies","Type":"CollectionFolder"}
                ],
                "TotalRecordCount": 2
            }).to_string().into_bytes())
        }).expect("music libraries");
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].name, "Record collection");
        assert_eq!(page.next, None);
    }

    #[test]
    fn playlist_paging_counts_filtered_rows_and_keeps_repeated_occurrences() {
        let playlist = ids::intern("d311100000000000000000000000003");
        let page = read_page(Listing::PlaylistTracks(playlist), 60, "listener", |path| {
            assert!(path.starts_with("/Playlists/d311100000000000000000000000003/Items?"));
            assert!(path.contains("StartIndex=60"));
            assert!(path.contains("Limit=60"));
            assert!(path.contains("userId=listener"));
            let song = json!({"Id":"d311100000000000000000000000004","Name":"Song","Type":"Audio","Artists":["Artist"],
                "ParentIndexNumber":2,"IndexNumber":3,"Album":"Record","AlbumId":"d311100000000000000000000000006",
                "AlbumPrimaryImageTag":"cover","RunTimeTicks":1200000000_i64});
            Some(json!({
                "Items": [song.clone(), {"Id":"d311100000000000000000000000005", "Type":"Movie"}, song],
                "TotalRecordCount": 75
            }).to_string().into_bytes())
        }).expect("playlist page");
        assert_eq!(page.next, Some(63));
        assert_eq!(page.rows.len(), 2);
        let [first, second] = page.rows.as_slice() else { panic!("two occurrences"); };
        assert_eq!(first.id, second.id);
        assert_eq!((first.position, second.position), (60, 62));
        assert_eq!((first.disc, first.track), (Some(2), Some(3)));
        assert_eq!(first.duration_ms, 120_000);
        assert_eq!((&*first.artist, &*first.album), ("Artist", "Record"));
        assert!(first.artwork.contains("d311100000000000000000000000006"));
    }

    #[test]
    fn complete_audio_playlist_preserves_duplicate_occurrences_across_pages() {
        let playlist = ids::intern("d311100000000000000000000000003");
        let song = json!({"Id":"d311100000000000000000000000004","Name":"Song","Type":"Audio"});
        let mut offsets = Vec::new();
        let rows = complete_music_rows(Listing::PlaylistTracks(playlist), AlbumQuery::default(), "listener", &|| false, |path| {
            let count = if path.contains("StartIndex=0") { offsets.push(0); 60 }
                else if path.contains("StartIndex=60") { offsets.push(60); 2 }
                else { panic!("unexpected playlist page: {path}"); };
            Some(json!({"Items":vec![song.clone(); count],"TotalRecordCount":62}).to_string().into_bytes())
        }).expect("complete ordered audio playlist");
        assert_eq!(offsets, [0, 60]);
        assert_eq!(rows.len(), 62);
        assert!(rows.iter().enumerate().all(|(index, row)| row.id == rows[0].id && row.position == index));
    }

    #[test]
    fn artist_track_queue_uses_the_same_scope_and_filter_as_the_album_shelf() {
        let library = ids::intern("d311100000000000000000000000007");
        let artist = ids::intern("d311100000000000000000000000008");
        for (album_artist, expected) in [(false, "ArtistIds="), (true, "AlbumArtistIds=")] {
            let listing = Listing::ArtistTracks { artist, library: Some(library), album_artist };
            let query = listing.query(AlbumQuery::default()).unwrap().build();
            assert!(query.contains("ParentId=d311100000000000000000000000007"));
            assert!(query.contains(&format!("{expected}d311100000000000000000000000008")));
            assert!(query.contains("IncludeItemTypes=Audio"));
            assert!(listing.is_track_list());
        }
    }

    #[test]
    fn artist_and_album_artist_filters_are_distinct_and_library_scoped() {
        let library = ids::intern("d311100000000000000000000000007");
        let id = ids::intern("d311100000000000000000000000008");
        for (filter, query) in [
            (AlbumFilter::Artist(id), "ArtistIds=d311100000000000000000000000008"),
            (AlbumFilter::AlbumArtist(id), "AlbumArtistIds=d311100000000000000000000000008"),
            (AlbumFilter::Genre(id), "GenreIds=d311100000000000000000000000008"),
        ] {
            let listing = Listing::Albums { library, filter };
            let path = listing.query(AlbumQuery::default()).unwrap().build();
            assert!(path.starts_with("/Items?"));
            assert!(path.contains("ParentId=d311100000000000000000000000007"));
            assert!(path.contains("IncludeItemTypes=MusicAlbum"));
            assert!(path.split(['?', '&']).any(|parameter| parameter == query));
        }
    }
}
