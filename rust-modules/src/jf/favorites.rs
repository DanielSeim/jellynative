//! Read the signed-in viewer's favorite videos and collections using the Jellyfin TV shelf queries.
use super::{models::{BaseItemDto, QueryResult}, signed_in::SignedIn, url::Q};
use crate::{catalog::ServerId, http::Method};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Group { Movies, Series, Seasons, Episodes, Videos, MusicVideos, Collections }

impl Group {
    const ALL: [Self; 7] = [Self::Movies, Self::Series, Self::Seasons, Self::Episodes,
        Self::Videos, Self::MusicVideos, Self::Collections];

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
pub(crate) type Shelves = Vec<(Group, Vec<BaseItemDto>)>;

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
                let path = Q::new("/Items").s("userId", &seat.user)
                    .s("IncludeItemTypes", group.kind()).s("Filters", "IsFavorite")
                    .s("SortBy", "SeriesSortName,SortName").s("SortOrder", "Ascending")
                    .s("ExcludeLocationTypes", "Virtual").b("Recursive", true)
                    .b("CollapseBoxSetItems", false).b("EnableTotalRecordCount", false)
                    .i("Limit", 20).s("Fields", "PrimaryImageAspectRatio").build();
                let reply = seat.send(Method::Get, &path, None).ok()?;
                let reply: QueryResult<BaseItemDto> = serde_json::from_slice(&reply).ok()?;
                Some(reply.items.into_iter().filter(|item| item.kind == group.kind()).collect())
            }))
        }).collect();
        asks.into_iter().map(|(group, ask)| Some((group, ask.finish()?))).collect()
    })
}
