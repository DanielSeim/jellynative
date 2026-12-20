//! Read the signed-in viewer's favorite video and music groups using the Jellyfin TV shelf queries.
use super::{api::Q, models::{BaseItemDto, QueryResult}, signed_in::{RequestError, SignedIn}};
use crate::{catalog::ServerId, http::Method};

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum Group {
    Movies, Series, Seasons, Episodes, Videos, MusicVideos, Collections, Music(MusicGroup),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub(crate) enum MusicGroup { Artists, Albums, Songs, Playlists }

impl Group {
    const ALL: [Self; 11] = [Self::Movies, Self::Series, Self::Seasons, Self::Episodes,
        Self::Videos, Self::MusicVideos, Self::Collections, Self::Music(MusicGroup::Playlists),
        Self::Music(MusicGroup::Artists), Self::Music(MusicGroup::Albums), Self::Music(MusicGroup::Songs)];

    pub(crate) fn browse_query(self) -> Q {
        let query = if self == Self::Music(MusicGroup::Artists) { Q::new("/Artists") }
            else { Q::new("/Items").s("IncludeItemTypes", self.kind()) };
        let query = if self == Self::Music(MusicGroup::Playlists) { query.s("MediaTypes", "Audio") }
            else { query };
        query.s("Filters", "IsFavorite")
            .s("SortBy", "SeriesSortName,SortName").s("SortOrder", "Ascending")
            .s("ExcludeLocationTypes", "Virtual").b("Recursive", true)
            .b("CollapseBoxSetItems", false).s("Fields", "PrimaryImageAspectRatio")
    }

    pub(crate) fn accepts(self, item: &BaseItemDto) -> bool {
        item.kind == self.kind() && (self != Self::Music(MusicGroup::Playlists)
            || item.media_type.as_deref().is_none_or(|kind| kind == "Audio"))
    }

    pub(crate) fn from_shelf(shelf: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|group| group.shelf() == shelf)
    }

    fn kind(self) -> &'static str {
        match self {
            Self::Movies => "Movie", Self::Series => "Series", Self::Seasons => "Season",
            Self::Episodes => "Episode", Self::Videos => "Video", Self::MusicVideos => "MusicVideo",
            Self::Collections => "BoxSet",
            Self::Music(MusicGroup::Artists) => "MusicArtist",
            Self::Music(MusicGroup::Albums) => "MusicAlbum",
            Self::Music(MusicGroup::Songs) => "Audio",
            Self::Music(MusicGroup::Playlists) => "Playlist",
        }
    }

    pub(crate) fn shelf(self) -> &'static str {
        match self {
            Self::Movies => "favorite.movies", Self::Series => "favorite.series",
            Self::Seasons => "favorite.seasons", Self::Episodes => "favorite.episodes",
            Self::Videos => "favorite.videos", Self::MusicVideos => "favorite.musicvideos",
            Self::Collections => "favorite.collections",
            Self::Music(MusicGroup::Artists) => "favorite.artists",
            Self::Music(MusicGroup::Albums) => "favorite.albums",
            Self::Music(MusicGroup::Songs) => "favorite.songs",
            Self::Music(MusicGroup::Playlists) => "favorite.playlists",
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

pub(crate) struct Batch {
    pub(crate) shelves: Shelves,
    pub(crate) complete: bool,
}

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
    let path = group.browse_query().s("userId", &seat.user).b("EnableTotalRecordCount", count)
        .i("StartIndex", start as i64).i("Limit", limit as i64).build();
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
    let items = reply.items.into_iter().filter(|item| group.accepts(item)).collect();
    Ok((items, got, total))
}

/// Admit an item mutation on the current account before spawning the worker.
pub(crate) fn begin_write(sid: ServerId, rk: &str, favorite: bool)
    -> Option<(Binding, std::sync::mpsc::Receiver<bool>)> {
    let seat = SignedIn::capture(sid).ok()?;
    if !seat.is_current() { return None; }
    let id = super::ids::guid_of(rk.parse().ok()?)?;
    let binding = seat.binding();
    let (send, receive) = std::sync::mpsc::channel();
    let spawned = nj_base::task::spawn_small("jf-item-favorite", move || {
        let path = Q::new(format!("/UserFavoriteItems/{id}")).s("userId", &seat.user).build();
        let result = seat.send(if favorite { Method::Post } else { Method::Delete }, &path, None).is_ok();
        let _ = send.send(result);
        nj_machine::idle::invalidate();
    });
    spawned.then_some((binding, receive))
}

pub(crate) fn binding(sid: ServerId) -> Option<Binding> {
    if crate::catalog::current_server() != sid { return None; }
    let client = crate::catalog::client_for(sid)?;
    Some((client.instance_gen(), client.token_gen()))
}

pub(crate) fn fetch(sid: ServerId, binding: Binding) -> Option<Batch> {
    let seat = SignedIn::capture(sid).ok()?;
    if seat.binding() != binding { return None; }
    std::thread::scope(|scope| {
        let asks: Vec<_> = Group::ALL.into_iter().map(|group| {
            let seat = &seat;
            (group, nj_base::task::beside(scope, "jf-favorite-shelf", move || {
                let reply = query(seat, group, 0, PREVIEW_SIZE + 1, false).ok()?;
                let more = reply.items.len() > PREVIEW_SIZE;
                let items = reply.items.into_iter().take(PREVIEW_SIZE)
                    .filter(|item| group.accepts(item)).collect();
                Some(Preview { items, more })
            }))
        }).collect();
        let shelves: Shelves = asks.into_iter()
            .filter_map(|(group, ask)| ask.finish().map(|preview| (group, preview))).collect();
        if shelves.is_empty() || !seat.is_current() { return None; }
        let complete = shelves.len() == Group::ALL.len();
        Some(Batch { shelves, complete })
    })
}
