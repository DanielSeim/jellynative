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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tab { Items, Suggestions, Favorites, Collections, Genres, Upcoming, Networks, Episodes }

impl Tab {
    pub(crate) fn for_library(series: bool) -> &'static [Self] {
        if series { &[Self::Items, Self::Suggestions, Self::Upcoming, Self::Genres, Self::Networks, Self::Episodes] }
        else { &[Self::Items, Self::Suggestions, Self::Favorites, Self::Collections, Self::Genres] }
    }

    pub(crate) fn facet(self) -> bool { matches!(self, Self::Genres | Self::Networks) }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Sort { #[default] Name, DateAdded, PremiereDate, Rating, Runtime }

impl Sort {
    pub(crate) fn field(self) -> &'static str {
        match self { Self::Name => "SortName", Self::DateAdded => "DateCreated", Self::PremiereDate => "PremiereDate", Self::Rating => "CommunityRating", Self::Runtime => "Runtime" }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Query {
    pub tab: Tab,
    pub sort: Sort,
    pub descending: bool,
    pub unwatched: bool,
    pub facet: Option<(Tab, String)>,
    pub initial: Option<char>,
}

impl Default for Query {
    fn default() -> Self { Self { tab: Tab::Items, sort: Sort::Name, descending: false, unwatched: false, facet: None, initial: None } }
}

pub(crate) const PAGE_SIZE: usize = 60;

pub(crate) struct Page {
    pub rows: Vec<Metadata>,
    pub total: usize,
    pub next: Option<usize>,
}

fn primary(library: &Library, tab: Tab) -> &'static str {
    match tab { Tab::Episodes | Tab::Upcoming => "Episode", Tab::Collections => "BoxSet",
        _ if library.series => "Series", _ => "Movie" }
}

pub(crate) fn page(library: &Library, query: &Query, start: usize) -> Option<Page> {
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
        .i("StartIndex", start as i64).i("Limit", PAGE_SIZE as i64);
    if query.tab != Tab::Collections { request = request.s("ParentId", &parent); }
    if query.tab != Tab::Upcoming { request = request.s("IncludeItemTypes", item_type).b("Recursive", true); }
    if !facet_grid {
        request = request.s("Fields", if item_type == "Episode" { PLAYABLE_FIELDS } else { LIST_FIELDS })
            .s("EnableImageTypes", "Primary,Backdrop,Thumb").s("ImageTypeLimit", "1");
    }
    if query.tab != Tab::Upcoming {
        request = request.s("SortBy", if query.tab == Tab::Suggestions { "DateCreated" } else { query.sort.field() })
            .s("SortOrder", if query.descending || query.tab == Tab::Suggestions { "Descending" } else { "Ascending" });
    }
    if query.tab == Tab::Favorites { request = request.b("IsFavorite", true); }
    if query.unwatched && !facet_grid { request = request.b("IsPlayed", false); }
    if let Some((kind, ref facet)) = query.facet {
        request = request.s(if kind == Tab::Genres { "GenreIds" } else { "StudioIds" }, &ids::guid_of_key(facet)?);
    }
    if let Some(initial) = query.initial { request = request.s("NameStartsWithOrGreater", &initial.to_string()); }
    let result: QueryResult<BaseItemDto> = serde_json::from_slice(&seat.send(Method::Get, &request.build(), None).ok()?).ok()?;
    let total = usize::try_from(result.total_record_count).ok()?;
    if result.start_index != start as i64 || result.items.len() > total.saturating_sub(start) { return None; }
    let len = result.items.len();
    if len == 0 && start < total { return None; }
    let rows = result.items.iter().map(|item| super::convert::item(item, library.section)).collect();
    if !seat.is_current() { return None; }
    Some(Page { rows, total, next: (start + len < total).then_some(start + len) })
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
