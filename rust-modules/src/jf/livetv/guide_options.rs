//! Stock Guide settings and signed channel ordering. Visual choices belong to the viewer;
//! programme categories are scoped to one open guide, like the stock client's category options.
use super::{capture, Error, Page};
use crate::catalog::ServerId;
use crate::http::Method;
use crate::jf::{api::Q, ids};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub recent: bool,
    pub favourite_first: bool,
    pub hd: bool,
    pub live: bool,
    pub new: bool,
    pub premiere: bool,
    pub repeat: bool,
    pub colors: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            recent: false,
            favourite_first: true,
            hd: false,
            live: true,
            new: false,
            premiere: true,
            repeat: false,
            colors: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Categories {
    pub movies: bool,
    pub sports: bool,
    pub kids: bool,
    pub news: bool,
}
impl Default for Categories {
    fn default() -> Self {
        Self {
            movies: true,
            sports: true,
            kids: true,
            news: true,
        }
    }
}
impl Categories {
    pub(crate) fn all(self) -> bool {
        self.movies && self.sports && self.kids && self.news
    }

    pub(crate) fn contains(self, kind: Category) -> bool {
        match kind {
            Category::Movie => self.movies,
            Category::Sports => self.sports,
            Category::Kids => self.kids,
            Category::News => self.news,
            Category::Series | Category::Other => self.all(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Category {
    #[default]
    Other,
    Movie,
    Sports,
    Kids,
    News,
    Series,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flags {
    pub category: Category,
    pub hd: bool,
    pub live: bool,
    pub premiere: bool,
    pub repeat: bool,
    pub series: bool,
}
impl Flags {
    pub(super) fn from_item(item: &crate::jf::models::BaseItemDto) -> Self {
        let category = if item.is_kids.unwrap_or(false) {
            Category::Kids
        } else if item.is_sports.unwrap_or(false) {
            Category::Sports
        } else if item.is_news.unwrap_or(false) {
            Category::News
        } else if item.is_movie.unwrap_or(false) {
            Category::Movie
        } else if item.is_series.unwrap_or(false) {
            Category::Series
        } else {
            Category::Other
        };
        Self {
            category,
            hd: item.is_hd.unwrap_or(false),
            live: item.is_live.unwrap_or(false),
            premiere: item.is_premiere.unwrap_or(false),
            repeat: item.is_repeat.unwrap_or(false),
            series: item.is_series.unwrap_or(false),
        }
    }
}

pub(crate) fn current(sid: ServerId, binding: Option<(u32, u32)>) -> Settings {
    if binding.is_none() || super::super::music::binding(sid) != binding {
        return Settings::default();
    }
    super::super::store::current_live_guide()
}

pub(crate) fn save(sid: ServerId, binding: (u32, u32), settings: Settings) -> bool {
    let Ok(session) = capture(sid, binding) else {
        return false;
    };
    if !session.is_current() {
        return false;
    }
    let Some(client) = crate::catalog::client_for(sid) else {
        return false;
    };
    super::super::store::set_live_guide(&client.origin().server_url(), &session.user, settings)
}

/// The stock server owns the recently watched and favourite sort, and category channel filtering.
/// Keep the returned order, including an authoritative empty lineup.
pub(crate) fn channels(
    sid: ServerId,
    binding: (u32, u32),
    settings: Settings,
    categories: Categories,
) -> Result<Vec<String>, Error> {
    let session = capture(sid, binding)?;
    let mut query = Q::new("/LiveTv/Channels")
        .s("userId", &session.user)
        .b("EnableFavoriteSorting", settings.favourite_first)
        .b("AddCurrentProgram", false)
        .b("EnableUserData", false)
        .s("EnableImageTypes", "Primary");
    if settings.recent {
        query = query.s("SortBy", "DatePlayed").s("SortOrder", "Descending");
    }
    if !categories.all() {
        for (enabled, key) in [
            (categories.movies, "IsMovie"),
            (categories.sports, "IsSports"),
            (categories.kids, "IsKids"),
            (categories.news, "IsNews"),
        ] {
            if enabled {
                query = query.b(key, true);
            }
        }
    }
    let body = session.send(Method::Get, &query.build(), None)?;
    let page: Page = serde_json::from_slice(&body).map_err(|_| Error::Failed)?;
    Ok(page
        .items
        .into_iter()
        .map(|item| ids::normalize(&item.id))
        .filter(|id| !id.is_empty())
        .collect())
}
