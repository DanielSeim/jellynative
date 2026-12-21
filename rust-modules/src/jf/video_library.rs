//! Account-bound stock television library tabs. The same captured credential applies to every
//! page, facet, and alphabet lookup, so a change of viewer cannot publish another seat's rows.
use super::{api::{Q, LIST_FIELDS, PLAYABLE_FIELDS}, ids, models::{BaseItemDto, QueryResult}, signed_in::SignedIn};
use crate::{catalog::{Metadata, ServerId}, http::Method};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Library {
    pub sid: ServerId,
    pub section: i64,
    pub binding: (u32, u32),
    pub name: String,
    pub series: bool,
}

impl Library {
    pub(crate) fn write(&self, c: &mut nj_machine::machine::Canon) {
        c.u32(self.sid.raw().into()).u64(self.section as u64).str(&self.name).bool(self.series);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Tab { Items, Suggestions, Favorites, Collections, Genres, Upcoming, Networks, Episodes }

impl Tab {
    pub(crate) fn for_library(series: bool) -> &'static [Self] {
        if series { &[Self::Items, Self::Suggestions, Self::Upcoming, Self::Genres, Self::Networks, Self::Episodes] }
        else { &[Self::Items, Self::Suggestions, Self::Favorites, Self::Collections, Self::Genres] }
    }

    pub(crate) fn facet(self) -> bool { matches!(self, Self::Genres | Self::Networks) }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Sort {
    #[default] Name, DateAdded, PremiereDate, Rating, Runtime,
    Random, Critics, DatePlayed, ParentalRating, PlayCount, EpisodeAdded,
}

impl Sort {
    pub(crate) const MOVIES: [Self; 10] = [Self::Name, Self::Random, Self::Rating,
        Self::Critics, Self::DateAdded, Self::DatePlayed, Self::ParentalRating, Self::PlayCount,
        Self::PremiereDate, Self::Runtime];
    pub(crate) const SERIES: [Self; 8] = [Self::Name, Self::Random, Self::Rating,
        Self::DateAdded, Self::EpisodeAdded, Self::DatePlayed, Self::ParentalRating, Self::PremiereDate];

    pub(crate) fn field(self, series: bool) -> &'static str {
        match (self, series) {
            (Self::Name | Self::Random, true) => "SortName",
            (Self::Name | Self::Random, false) => "SortName,ProductionYear",
            (Self::Rating, true) => "CommunityRating,SortName",
            (Self::Rating, false) => "CommunityRating,SortName,ProductionYear",
            (Self::Critics, _) => "CriticRating,SortName,ProductionYear",
            (Self::DateAdded, true) => "DateCreated,SortName",
            (Self::DateAdded, false) => "DateCreated,SortName,ProductionYear",
            (Self::EpisodeAdded, _) => "DateLastContentAdded,SortName",
            (Self::DatePlayed, true) => "SeriesDatePlayed,SortName",
            (Self::DatePlayed, false) => "DatePlayed,SortName,ProductionYear",
            (Self::ParentalRating, true) => "OfficialRating,SortName",
            (Self::ParentalRating, false) => "OfficialRating,SortName,ProductionYear",
            (Self::PlayCount, _) => "PlayCount,SortName,ProductionYear",
            (Self::PremiereDate, true) => "PremiereDate,SortName",
            (Self::PremiereDate, false) => "PremiereDate,SortName,ProductionYear",
            (Self::Runtime, _) => "Runtime,SortName,ProductionYear",
        }
    }
}

/// Static choices from Jellyfin Web's movie, series and episode filter dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Filter {
    Played, Unplayed, Resumable, Favorite, Continuing, Ended, Unreleased,
    Subtitles, Trailer, SpecialFeatures, ThemeSong, ThemeVideo,
    Bluray, Dvd, Hd, FourK, Sd, ThreeD, SpecialEpisode, MissingEpisode, FutureEpisode,
}

impl Filter {
    pub(crate) const GENERAL: [Self; 4] = [Self::Played, Self::Unplayed, Self::Resumable, Self::Favorite];
    pub(crate) const EPISODES: [Self; 7] = [Self::Played, Self::Unplayed, Self::Resumable, Self::Favorite,
        Self::SpecialEpisode, Self::MissingEpisode, Self::FutureEpisode];
    pub(crate) const STATUS: [Self; 3] = [Self::Continuing, Self::Ended, Self::Unreleased];
    pub(crate) const FEATURES: [Self; 5] = [Self::Subtitles, Self::Trailer, Self::SpecialFeatures, Self::ThemeSong, Self::ThemeVideo];
    pub(crate) const VIDEO: [Self; 6] = [Self::Bluray, Self::Dvd, Self::Hd, Self::FourK, Self::Sd, Self::ThreeD];

    fn bit(self) -> u32 { 1 << self as u8 }

    pub(crate) fn label(self) -> &'static str {
        use nj_platform::i18n::msg;
        match self {
            Self::Played => msg::jellyfin_library_filter_played(),
            Self::Unplayed => msg::jellyfin_library_filter_unplayed(),
            Self::Resumable => msg::jellyfin_library_filter_resumable(),
            Self::Favorite => msg::browse_favorites_title(),
            Self::Continuing => msg::jellyfin_library_filter_continuing(),
            Self::Ended => msg::jellyfin_library_filter_ended(),
            Self::Unreleased => msg::jellyfin_library_filter_unreleased(),
            Self::Subtitles => msg::jellyfin_library_filter_subtitles(),
            Self::Trailer => msg::browse_detail_trailer(),
            Self::SpecialFeatures => msg::jellyfin_library_filter_special_features(),
            Self::ThemeSong => msg::jellyfin_library_filter_theme_song(),
            Self::ThemeVideo => msg::jellyfin_library_filter_theme_video(),
            Self::Bluray => "BD", Self::Dvd => "DVD", Self::Hd => "HD", Self::FourK => "4K", Self::Sd => "SD", Self::ThreeD => "3D",
            Self::SpecialEpisode => msg::jellyfin_library_filter_special_episode(),
            Self::MissingEpisode => msg::jellyfin_library_filter_missing_episode(),
            Self::FutureEpisode => msg::jellyfin_library_filter_future_episode(),
        }
    }
}

/// The stock dynamic facets are identical for music and video. Share their delimiter checks,
/// sorted choices and query encoding rather than introducing a second parser.
pub(crate) use super::music::{AlbumFacet as Facet, AlbumFacets as Facets};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Filters {
    flags: u32,
    pub(crate) facets: Facets,
}

impl Filters {
    pub(crate) fn contains(&self, choice: Filter) -> bool { self.flags & choice.bit() != 0 }

    pub(crate) fn toggle(&mut self, choice: Filter) {
        self.flags ^= choice.bit();
        if self.contains(choice) {
            match choice {
                Filter::Hd => self.flags &= !Filter::Sd.bit(),
                Filter::Sd => self.flags &= !Filter::Hd.bit(),
                _ => {}
            }
        }
    }

    pub(crate) fn active(&self) -> bool { self.flags != 0 || self.facets.active() }

    fn normalize(&mut self) {
        self.flags &= (Filter::FutureEpisode.bit() << 1) - 1;
        if self.contains(Filter::Hd) { self.flags &= !Filter::Sd.bit(); }
        self.facets.normalize();
    }

    fn for_library(&mut self, library: &Library, tab: Tab) {
        let kind = primary(library, tab);
        let mut allowed = Filter::GENERAL.iter().fold(0, |flags, choice| flags | choice.bit());
        if kind == "Series" { allowed |= Filter::STATUS.iter().fold(0, |flags, choice| flags | choice.bit()); }
        if kind == "Movie" || kind == "Episode" { allowed |= Filter::VIDEO.iter().fold(0, |flags, choice| flags | choice.bit()); }
        if kind == "Episode" { allowed |= Filter::EPISODES.iter().fold(0, |flags, choice| flags | choice.bit()); }
        if kind != "BoxSet" { allowed |= Filter::FEATURES.iter().fold(0, |flags, choice| flags | choice.bit()); }
        else { self.facets = Facets::default(); }
        self.flags &= allowed;
    }

    pub(crate) fn write(&self, canon: &mut nj_machine::machine::Canon) {
        canon.u32(self.flags);
        self.facets.write(canon);
    }

    fn apply(&self, mut query: Q) -> Q {
        for (key, choices) in [
            ("Filters", &[(Filter::Played, "IsPlayed"), (Filter::Unplayed, "IsUnPlayed"),
                (Filter::Resumable, "IsResumable"), (Filter::Favorite, "IsFavorite")][..]),
            ("SeriesStatus", &[(Filter::Continuing, "Continuing"), (Filter::Ended, "Ended"),
                (Filter::Unreleased, "Unreleased")][..]),
            ("VideoTypes", &[(Filter::Bluray, "Bluray"), (Filter::Dvd, "Dvd")][..]),
        ] {
            let mut values = String::new();
            for &(choice, value) in choices {
                if self.contains(choice) {
                    if !values.is_empty() { values.push(','); }
                    values.push_str(value);
                }
            }
            if !values.is_empty() { query = query.s(key, &values); }
        }
        for (choice, key) in [(Filter::Subtitles, "HasSubtitles"), (Filter::Trailer, "HasTrailer"),
            (Filter::SpecialFeatures, "HasSpecialFeature"), (Filter::ThemeSong, "HasThemeSong"),
            (Filter::ThemeVideo, "HasThemeVideo"), (Filter::FourK, "Is4K"), (Filter::ThreeD, "Is3D"),
            (Filter::MissingEpisode, "IsMissing"), (Filter::FutureEpisode, "IsUnaired")] {
            if self.contains(choice) { query = query.b(key, true); }
        }
        if self.contains(Filter::Hd) { query = query.b("IsHD", true); }
        if self.contains(Filter::Sd) { query = query.b("IsHD", false); }
        if self.contains(Filter::SpecialEpisode) { query = query.i("ParentIndexNumber", 0); }
        self.facets.apply(query)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub(crate) enum ViewMode { Banner, List, #[default] Poster, PosterCard, Thumb, ThumbCard }

impl ViewMode {
    pub(crate) const ALL: [Self; 6] = [Self::Banner, Self::List, Self::Poster, Self::PosterCard, Self::Thumb, Self::ThumbCard];

    pub(crate) fn label(self) -> &'static str {
        use nj_platform::i18n::msg;
        match self {
            Self::Banner => msg::jellyfin_library_view_banner(), Self::List => msg::jellyfin_library_list(),
            Self::Poster => msg::music_artist_view_poster(), Self::PosterCard => msg::music_artist_view_card(),
            Self::Thumb => msg::jellyfin_library_view_thumb(), Self::ThumbCard => msg::jellyfin_library_view_thumb_card(),
        }
    }
}

/// The stock viewer's per-library, per-tab display choices. A retired or malformed local
/// entry never invalidates the signed-in account or changes an unrelated media library.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct BrowsePreferences {
    pub(crate) view: ViewMode,
    pub(crate) sort: Sort,
    pub(crate) descending: bool,
    pub(crate) random_seed: u64,
    pub(crate) filters: Filters,
}

impl BrowsePreferences {
    pub(crate) fn defaults(tab: Tab) -> Self {
        Self { view: if matches!(tab, Tab::Episodes | Tab::Upcoming) { ViewMode::Thumb } else { ViewMode::Poster }, ..Default::default() }
    }

    pub(crate) fn normalize(&mut self) {
        if self.sort != Sort::Random { self.random_seed = 0; }
        self.filters.normalize();
    }

    pub(crate) fn current(library: &Library, tab: Tab) -> Self {
        let mut preferences = Self::defaults(tab);
        if let Ok(seat) = SignedIn::capture(library.sid) {
            if seat.binding() == library.binding && seat.is_current() {
                if let (Some(client), Some(guid)) = (crate::catalog::client_for(library.sid), ids::guid_of(library.section)) {
                    preferences = super::store::video_browse(&client.origin().server_url(), &seat.user, &guid, tab);
                }
            }
        }
        let sorts = if primary(library, tab) == "Series" { &Sort::SERIES[..] } else { &Sort::MOVIES[..] };
        if !sorts.contains(&preferences.sort) { preferences.sort = Sort::Name; preferences.random_seed = 0; }
        preferences.filters.for_library(library, tab);
        preferences
    }

    pub(crate) fn save(self, library: &Library, tab: Tab) -> bool {
        let Ok(seat) = SignedIn::capture(library.sid) else { return false; };
        if seat.binding() != library.binding || !seat.is_current() { return false; }
        let (Some(client), Some(guid)) = (crate::catalog::client_for(library.sid), ids::guid_of(library.section)) else { return false; };
        super::store::set_video_browse(&client.origin().server_url(), &seat.user, &guid, tab, self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Query {
    pub tab: Tab,
    pub sort: Sort,
    pub descending: bool,
    pub random_seed: u64,
    pub filters: Filters,
    pub facet: Option<(Tab, String)>,
    pub initial: Option<char>,
}

impl Default for Query {
    fn default() -> Self { Self { tab: Tab::Items, sort: Sort::Name, descending: false, random_seed: 0, filters: Filters::default(), facet: None, initial: None } }
}

impl Query {
    pub(crate) fn choose_sort(&mut self, sort: Sort) {
        use std::hash::{BuildHasher, RandomState};
        if sort == self.sort { return; }
        self.sort = sort;
        self.random_seed = if sort == Sort::Random { RandomState::new().hash_one(()) } else { 0 };
    }
}

pub(crate) const PAGE_SIZE: usize = 60;

#[derive(Default)]
pub(crate) struct LibraryArtwork {
    pub(crate) banner: String,
    pub(crate) landscape: String,
    pub(crate) has_subtitles: bool,
}

pub(crate) struct Page {
    pub rows: Vec<Metadata>,
    pub(crate) artwork: std::collections::HashMap<String, LibraryArtwork>,
    pub total: usize,
    pub next: Option<usize>,
}

fn primary(library: &Library, tab: Tab) -> &'static str {
    match tab { Tab::Episodes | Tab::Upcoming => "Episode", Tab::Collections => "BoxSet",
        _ if library.series => "Series", _ => "Movie" }
}

pub(crate) fn filter_facets(library: &Library, tab: Tab) -> Option<Facets> {
    let seat = SignedIn::capture(library.sid).ok()?;
    if seat.binding() != library.binding || !seat.is_current() { return None; }
    let kind = primary(library, tab);
    if !matches!(kind, "Movie" | "Series" | "Episode") { return Some(Facets::default()); }
    let parent = ids::guid_of(library.section)?;
    let path = Q::new("/Items/Filters").s("UserId", &seat.user).s("ParentId", &parent)
        .s("IncludeItemTypes", kind).build();
    let facets = Facets::decode(&seat.send(Method::Get, &path, None).ok()?)?;
    seat.is_current().then_some(facets)
}

pub(crate) fn page(library: &Library, query: &Query, start: usize) -> Option<Page> {
    if query.sort == Sort::Random && !matches!(query.tab, Tab::Suggestions | Tab::Upcoming)
        && (!query.tab.facet() || query.facet.is_some()) {
        if start != 0 { return None; }
        return random_page(library, query);
    }
    page_limited(library, query, start, PAGE_SIZE)
}

fn page_limited(library: &Library, query: &Query, start: usize, limit: usize) -> Option<Page> {
    if !(1..=usize::from(super::preferences::DisplayPreferences::MAX_PAGE_SIZE)).contains(&limit) { return None; }
    let seat = SignedIn::capture(library.sid).ok()?;
    if seat.binding() != library.binding || !seat.is_current() { return None; }
    let parent = ids::guid_of(library.section)?;
    let item_type = primary(library, query.tab);
    let facet_grid = query.tab.facet() && query.facet.is_none();
    let endpoint = match (query.tab, facet_grid) {
        (Tab::Genres, true) => "/Genres", (Tab::Networks, true) => "/Studios",
        (Tab::Upcoming, _) => "/Shows/Upcoming", _ => "/Items",
    };
    let mut request = Q::new(endpoint).s("UserId", &seat.user).b("EnableTotalRecordCount", true)
        .i("StartIndex", start as i64).i("Limit", limit as i64);
    if query.tab != Tab::Collections { request = request.s("ParentId", &parent); }
    if query.tab != Tab::Upcoming { request = request.s("IncludeItemTypes", item_type).b("Recursive", true); }
    if !facet_grid {
        request = request.s("Fields", if item_type == "Episode" { PLAYABLE_FIELDS } else { LIST_FIELDS })
            .s("EnableImageTypes", "Primary,Backdrop,Thumb,Banner").s("ImageTypeLimit", "1");
    }
    if query.tab != Tab::Upcoming {
        request = request.s("SortBy", if query.tab == Tab::Suggestions { "DateCreated" } else { query.sort.field(item_type == "Series") })
            .s("SortOrder", if query.descending || query.tab == Tab::Suggestions { "Descending" } else { "Ascending" });
    }
    if query.tab == Tab::Favorites { request = request.b("IsFavorite", true); }
    if !facet_grid { request = query.filters.apply(request); }
    if let Some((kind, ref facet)) = query.facet {
        request = request.s(if kind == Tab::Genres { "GenreIds" } else { "StudioIds" }, &ids::guid_of_key(facet)?);
    }
    if let Some(initial) = query.initial { request = request.s("NameStartsWithOrGreater", &initial.to_string()); }
    let result: QueryResult<BaseItemDto> = serde_json::from_slice(&seat.send(Method::Get, &request.build(), None).ok()?).ok()?;
    let total = usize::try_from(result.total_record_count).ok()?;
    if result.start_index != start as i64 || result.items.len() > limit || result.items.len() > total.saturating_sub(start) { return None; }
    let len = result.items.len();
    if len == 0 && start < total { return None; }
    let rows: Vec<_> = result.items.iter().map(|item| super::convert::item(item, library.section)).collect();
    let mut artwork = std::collections::HashMap::new();
    if !facet_grid {
        for (item, row) in result.items.iter().zip(&rows) {
            let banner = super::images::art_path(&item.id, "banner", item.image_tags.get("Banner").map(String::as_str));
            let landscape = super::images::home_playback_image(item);
            let landscape = if landscape == row.thumb { String::new() } else { landscape };
            let has_subtitles = item.has_subtitles.unwrap_or(false);
            if !banner.is_empty() || !landscape.is_empty() || has_subtitles {
                artwork.insert(row.rating_key.clone(), LibraryArtwork { banner, landscape, has_subtitles });
            }
        }
    }
    if !seat.is_current() { return None; }
    Some(Page { rows, artwork, total, next: (start + len < total).then_some(start + len) })
}


/// Random ordering on Jellyfin changes for every request. Read a complete stable listing
/// once, then order the unique item IDs with the captured seed used by both UI and Play All.
fn random_page(library: &Library, query: &Query) -> Option<Page> {
    use std::collections::HashSet;
    let stable = Query { sort: Sort::Name, descending: false, random_seed: 0, ..query.clone() };
    let mut rows = Vec::new();
    let mut artwork = std::collections::HashMap::new();
    let mut keys = HashSet::new();
    let mut total = None;
    loop {
        let answer = page(library, &stable, rows.len())?;
        if total.is_some_and(|count| count != answer.total) { return None; }
        total = Some(answer.total);
        artwork.extend(answer.artwork);
        for row in answer.rows {
            if row.rating_key.is_empty() || !keys.insert(row.rating_key.clone()) { return None; }
            rows.push(row);
        }
        let Some(next) = answer.next else { break; };
        if next != rows.len() { return None; }
    }
    if rows.len() != total? || super::favorites::binding(library.sid) != Some(library.binding) { return None; }
    super::video_queue::permute_rows(&mut rows, query.random_seed, |row| &row.rating_key);
    if query.descending { rows.reverse(); }
    Some(Page { total: rows.len(), rows, artwork, next: None })
}

pub(crate) fn playable(library: &Library, query: &Query) -> bool {
    if query.tab.facet() && query.facet.is_none() { return false; }
    matches!(primary(library, query.tab), "Movie" | "Episode")
}

/// The toolbar's Play All and Shuffle use the full server-scoped listing, not the visible page.
pub(crate) fn complete_queue(library: &Library, query: &Query, shuffle: Option<u64>) -> Option<Vec<crate::catalog::QueueRow>> {
    if !playable(library, query) { return None; }
    let mut rows = Vec::new();
    let mut total = None;
    let mut keys = std::collections::HashSet::new();
    loop {
        let answer = page(library, query, rows.len())?;
        if total.is_some_and(|count| count != answer.total) { return None; }
        total = Some(answer.total);
        for item in answer.rows {
            if !matches!(item.kind.as_str(), "movie" | "episode") || item.rating_key.is_empty() || !keys.insert(item.rating_key.clone()) { return None; }
            rows.push(crate::catalog::QueueRow::of(item, library.sid));
        }
        if answer.next.is_none() { break; }
        if answer.next != Some(rows.len()) { return None; }
    }
    if rows.is_empty() || rows.len() != total? || super::favorites::binding(library.sid) != Some(library.binding) { return None; }
    if let Some(seed) = shuffle { super::video_queue::permute(&mut rows, seed); }
    else { super::video_queue::number(&mut rows); }
    Some(rows)
}


pub(crate) struct Shelf {
    pub name: String,
    pub facet: Option<(Tab, String)>,
    pub landscape: bool,
    pub rows: Vec<Metadata>,
}

pub(crate) struct VisualPage {
    pub page: Page,
    pub shelves: Vec<Shelf>,
}

/// The stock TV Suggestions and facet tabs are shelves of actual library items. A facet page
/// is loaded in small batches; its offset counts facets, independently of the visible posters.
pub(crate) fn visual_page(library: &Library, query: &Query, start: usize, limit: Option<usize>) -> Option<VisualPage> {
    if query.tab.facet() && query.facet.is_none() {
        let answer = page(library, query, start)?;
        let total = answer.total;
        let mut shelves = Vec::new();
        let count = answer.rows.len().min(8);
        for facet in answer.rows.into_iter().take(count) {
            let scope = (query.tab, facet.rating_key);
            let members = page(library, &Query { facet: Some(scope.clone()), ..query.clone() }, 0)?;
            if !members.rows.is_empty() {
                shelves.push(Shelf { name: facet.title, facet: Some(scope), landscape: false, rows: members.rows.into_iter().take(6).collect() });
            }
        }
        let next = (start + count < total).then_some(start + count);
        return Some(VisualPage { page: Page { rows: Vec::new(), artwork: Default::default(), total, next }, shelves });
    }
    if query.tab == Tab::Suggestions {
        let seat = SignedIn::capture(library.sid).ok()?;
        if seat.binding() != library.binding || !seat.is_current() { return None; }
        let parent = ids::guid_of(library.section)?;
        let kind = if library.series { "Episode" } else { "Movie" };
        let request = Q::new("/Items/Latest").s("UserId", &seat.user).s("ParentId", &parent).s("IncludeItemTypes", kind)
            .s("Fields", PLAYABLE_FIELDS).b("GroupItems", false).i("Limit", 12).build();
        let latest: Vec<BaseItemDto> = serde_json::from_slice(&seat.send(Method::Get, &request, None).ok()?).ok()?;
        let mut shelves = Vec::new();
        if !latest.is_empty() {
            let name = if library.series { nj_platform::i18n::msg::jellyfin_library_recent_episodes() } else { nj_platform::i18n::msg::jellyfin_library_recent_movies() };
            shelves.push(Shelf { name: name.into(), facet: None, landscape: library.series, rows: latest.iter().map(|item| super::convert::item(item, library.section)).take(6).collect() });
        }
        if !library.series {
            #[derive(serde::Deserialize)]
            #[serde(rename_all = "PascalCase")]
            struct Recommendation { baseline_item_name: String, recommendation_type: String, items: Vec<BaseItemDto> }
            let request = Q::new("/Movies/Recommendations").s("UserId", &seat.user).s("ParentId", &parent).i("CategoryLimit", 5).i("ItemLimit", 6).build();
            if let Some(recommendations) = seat.send(Method::Get, &request, None).ok().and_then(|bytes| serde_json::from_slice::<Vec<Recommendation>>(&bytes).ok()) {
                for recommendation in recommendations.into_iter().filter(|row| !row.items.is_empty()) {
                    let name = match recommendation.recommendation_type.as_str() {
                        "SimilarToRecentlyPlayed" => nj_platform::i18n::msg::jellyfin_library_because_watched(&recommendation.baseline_item_name),
                        _ => nj_platform::i18n::msg::jellyfin_library_because_liked(&recommendation.baseline_item_name),
                    };
                    shelves.push(Shelf { name, facet: None, landscape: false, rows: recommendation.items.iter().map(|item| super::convert::item(item, library.section)).collect() });
                }
            }
        }
        if !seat.is_current() { return None; }
        let total = shelves.len();
        return Some(VisualPage { page: Page { rows: Vec::new(), artwork: Default::default(), total, next: None }, shelves });
    }
    let page = if let Some(limit) = limit {
        if query.sort == Sort::Random {
            let mut answer = random_page(library, query)?;
            if start > answer.total { return None; }
            let rows = answer.rows.into_iter().skip(start).take(limit).collect::<Vec<_>>();
            let artwork = rows.iter().filter_map(|row| answer.artwork.remove(&row.rating_key).map(|art| (row.rating_key.clone(), art))).collect();
            let end = start + rows.len();
            Page { rows, artwork, total: answer.total, next: (end < answer.total).then_some(end) }
        } else { page_limited(library, query, start, limit)? }
    } else { page(library, query, start)? };
    Some(VisualPage { page, shelves: Vec::new() })
}
