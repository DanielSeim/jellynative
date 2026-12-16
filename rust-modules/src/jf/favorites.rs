//! Read the signed-in viewer's favorite videos and collections using the Jellyfin TV shelf queries.
use super::{api::Q, models::{BaseItemDto, QueryResult}, signed_in::{RequestError, SignedIn}};
use crate::{catalog::ServerId, http::Method};

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum Group { Movies, Series, Seasons, Episodes, Videos, MusicVideos, Collections }

impl Group {
    const ALL: [Self; 7] = [Self::Movies, Self::Series, Self::Seasons, Self::Episodes,
        Self::Videos, Self::MusicVideos, Self::Collections];

    pub(crate) fn from_shelf(shelf: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|group| group.shelf() == shelf)
    }

    fn kind(self) -> &'static str {
        match self {
            Self::Movies => "Movie", Self::Series => "Series", Self::Seasons => "Season",
            Self::Episodes => "Episode", Self::Videos => "Video", Self::MusicVideos => "MusicVideo",
            Self::Collections => "BoxSet",
        }
    }

    pub(crate) fn shelf(self) -> &'static str {
        match self {
            Self::Movies => "favorite.movies", Self::Series => "favorite.series",
            Self::Seasons => "favorite.seasons", Self::Episodes => "favorite.episodes",
            Self::Videos => "favorite.videos", Self::MusicVideos => "favorite.musicvideos",
            Self::Collections => "favorite.collections",
        }
    }
}

pub(crate) type Binding = (u32, u32);
const PREVIEW_SIZE: usize = 20;

pub(crate) struct Preview {
    pub(crate) items: Vec<BaseItemDto>,
    pub(crate) more: bool,
}

pub(crate) type Shelves = Vec<(Group, Preview)>;

/// A favorite grid belongs to the same signed-in viewer that loaded its Home preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FavoriteGroupRef {
    pub(crate) sid: ServerId,
    pub(crate) group: Group,
    pub(crate) binding: Binding,
    pub(crate) name: String,
}

impl FavoriteGroupRef {
    pub(crate) fn same_group(&self, other: &Self) -> bool {
        self.sid == other.sid && self.group == other.group && self.binding == other.binding
    }

    pub(crate) fn write(&self, c: &mut nj_machine::machine::Canon) {
        c.u32(self.sid.raw().into()).str(self.group.shelf())
            .u32(self.binding.0).u32(self.binding.1).str(&self.name);
    }
}

#[derive(Debug)]
pub(crate) enum PageError { Changed, Denied, Transport }

impl From<RequestError> for PageError {
    fn from(error: RequestError) -> Self {
        match error {
            RequestError::Changed => Self::Changed,
            RequestError::Refused => Self::Denied,
            RequestError::Unavailable => Self::Transport,
        }
    }
}

fn query(seat: &SignedIn, group: Group, start: usize, limit: usize, count: bool)
    -> Result<QueryResult<BaseItemDto>, PageError> {
    let path = Q::new("/Items").s("userId", &seat.user)
        .s("IncludeItemTypes", group.kind()).s("Filters", "IsFavorite")
        .s("SortBy", "SeriesSortName,SortName").s("SortOrder", "Ascending")
        .s("ExcludeLocationTypes", "Virtual").b("Recursive", true)
        .b("CollapseBoxSetItems", false).b("EnableTotalRecordCount", count)
        .i("StartIndex", start as i64).i("Limit", limit as i64)
        .s("Fields", "PrimaryImageAspectRatio").build();
    let reply = seat.send(Method::Get, &path, None)?;
    serde_json::from_slice(&reply).map_err(|_| PageError::Transport)
}

pub(crate) fn page(sid: ServerId, binding: Binding, group: Group, start: usize, limit: usize)
    -> Result<(Vec<BaseItemDto>, usize, usize), PageError> {
    let seat = SignedIn::capture(sid)?;
    if seat.binding() != binding { return Err(PageError::Changed); }
    let reply = query(&seat, group, start, limit, true)?;
    // The next offset advances by server slots even if some rows could not become cards.
    let got = reply.items.len();
    let total = reply.total_record_count.max(0) as usize;
    let items = reply.items.into_iter().filter(|item| item.kind == group.kind()).collect();
    Ok((items, got, total))
}

pub(crate) fn binding(sid: ServerId) -> Option<Binding> {
    if crate::catalog::current_server() != sid { return None; }
    let client = crate::catalog::client_for(sid)?;
    Some((client.instance_gen(), client.token_gen()))
}

pub(crate) fn fetch(sid: ServerId, binding: Binding) -> Option<Shelves> {
    let seat = SignedIn::capture(sid).ok()?;
    if seat.binding() != binding { return None; }
    std::thread::scope(|scope| {
        let asks: Vec<_> = Group::ALL.into_iter().map(|group| {
            let seat = &seat;
            (group, nj_base::task::beside(scope, "jf-favorite-shelf", move || {
                let reply = query(seat, group, 0, PREVIEW_SIZE + 1, false).ok()?;
                let more = reply.items.len() > PREVIEW_SIZE;
                let items = reply.items.into_iter().take(PREVIEW_SIZE)
                    .filter(|item| item.kind == group.kind()).collect();
                Some(Preview { items, more })
            }))
        }).collect();
        asks.into_iter().map(|(group, ask)| Some((group, ask.finish()?))).collect()
    })
}
