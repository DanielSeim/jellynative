//! Account-scoped television search. A response belongs to the viewer and exact query that
//! started it. The native screen discards responses from superseded requests.
use super::{
    api::{LIST_FIELDS, Q},
    ids, images,
    models::{BaseItemDto, QueryResult},
    music,
    signed_in::SignedIn,
};
use crate::{catalog::ServerId, http::Method};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Scope {
    pub(crate) sid: ServerId,
    pub(crate) binding: (u32, u32),
}

impl Scope {
    pub(crate) fn write(&self, canon: &mut nj_machine::machine::Canon) {
        canon.u32(self.sid.raw().into());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    Movie,
    Series,
    Episode,
    Person,
    Playlist,
    Artist,
    Album,
    Song,
    Video,
    Collection,
}

impl Kind {
    /// Order is the stock NativeShell search section order for the supported media types.
    pub(crate) const ALL: [Self; 10] = [
        Self::Movie,
        Self::Series,
        Self::Episode,
        Self::Person,
        Self::Playlist,
        Self::Artist,
        Self::Album,
        Self::Song,
        Self::Video,
        Self::Collection,
    ];

    fn of(item: &BaseItemDto) -> Option<Self> {
        Some(match item.kind.as_str() {
            "Movie" => Self::Movie,
            "Series" => Self::Series,
            "Episode" => Self::Episode,
            "Person" => Self::Person,
            "Playlist" => Self::Playlist,
            "MusicArtist" => Self::Artist,
            "MusicAlbum" => Self::Album,
            "Audio" => Self::Song,
            "Video" | "MusicVideo" => Self::Video,
            "BoxSet" => Self::Collection,
            _ => return None,
        })
    }

    pub(crate) fn square(self) -> bool {
        matches!(
            self,
            Self::Playlist | Self::Artist | Self::Album | Self::Song
        )
    }

    pub(crate) fn landscape(self) -> bool {
        matches!(self, Self::Episode | Self::Video)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Hit {
    pub(crate) key: String,
    pub(crate) guid: String,
    pub(crate) title: String,
    pub(crate) subtitle: String,
    pub(crate) image: String,
    pub(crate) kind: Kind,
    pub(crate) audio: Option<music::Row>,
}

impl Hit {
    fn from_item(item: BaseItemDto, position: usize) -> Option<Self> {
        let kind = Kind::of(&item)?;
        let key = ids::rating_key(&item.id);
        if key.is_empty() || key == "0" {
            return None;
        }
        let audio = (matches!(kind, Kind::Artist | Kind::Album | Kind::Song)
            || kind == Kind::Playlist && item.media_type.as_deref() != Some("Video"))
        .then(|| music::Row::from_item(item.clone(), position))
        .flatten();
        let image = audio
            .as_ref()
            .map(|row| row.artwork.clone())
            .unwrap_or_else(|| {
                if kind.landscape() {
                    images::thumb(&item)
                } else {
                    images::primary(&item)
                }
            });
        let subtitle = match kind {
            Kind::Episode => item.series_name.clone().unwrap_or_default(),
            Kind::Song => audio
                .as_ref()
                .map(|row| row.artist.clone())
                .unwrap_or_default(),
            Kind::Movie | Kind::Series | Kind::Album => item
                .production_year
                .map(|year| year.to_string())
                .unwrap_or_default(),
            _ => String::new(),
        };
        Some(Self {
            key,
            guid: item.id,
            title: item.name,
            subtitle,
            image,
            kind,
            audio,
        })
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Results {
    pub(crate) shelves: Vec<(Kind, Vec<Hit>)>,
    pub(crate) suggestions: Vec<Hit>,
    pub(crate) partial: bool,
}

fn request(
    seat: &SignedIn,
    endpoint: &str,
    kinds: Option<&str>,
    term: &str,
) -> Option<Vec<BaseItemDto>> {
    let mut query = Q::new(endpoint)
        .s("UserId", &seat.user)
        .s("SearchTerm", term)
        .b("Recursive", true)
        .b("EnableTotalRecordCount", false)
        .i("Limit", 800)
        .s("Fields", LIST_FIELDS)
        .s("EnableImageTypes", "Primary,Thumb,Backdrop")
        .i("ImageTypeLimit", 1);
    if let Some(kinds) = kinds {
        query = query.s("IncludeItemTypes", kinds).b("IsMissing", false);
    }
    let bytes = seat.send(Method::Get, &query.build(), None).ok()?;
    serde_json::from_slice::<QueryResult<BaseItemDto>>(&bytes)
        .ok()
        .map(|result| result.items)
}

pub(crate) fn fetch(scope: &Scope, term: &str) -> Option<Results> {
    let seat = SignedIn::capture(scope.sid).ok()?;
    if seat.binding() != scope.binding || !seat.is_current() {
        return None;
    }
    let term = term.trim();
    if term.chars().count() > 40 {
        return None;
    }
    if term.is_empty() {
        let path = Q::new("/Items")
            .s("UserId", &seat.user)
            .s("SortBy", "IsFavoriteOrLiked,Random")
            .s("IncludeItemTypes", "Movie,Series,MusicArtist")
            .i("Limit", 20)
            .b("Recursive", true)
            .b("EnableImages", false)
            .i("ImageTypeLimit", 0)
            .b("EnableTotalRecordCount", false)
            .build();
        let data = seat.send(Method::Get, &path, None).ok()?;
        let items = serde_json::from_slice::<QueryResult<BaseItemDto>>(&data)
            .ok()?
            .items;
        let suggestions = items
            .into_iter()
            .enumerate()
            .filter_map(|(index, item)| Hit::from_item(item, index))
            .collect();
        return Some(Results {
            shelves: Vec::new(),
            suggestions,
            partial: false,
        });
    }
    let responses = std::thread::scope(|threads| {
        let items = nj_base::task::beside(threads, "global-search-items", || {
            request(
                &seat,
                "/Items",
                Some("Movie,Series,Episode,Playlist,MusicAlbum,Audio,Video,MusicVideo,BoxSet"),
                term,
            )
        });
        let artists = nj_base::task::beside(threads, "global-search-artists", || {
            request(&seat, "/Artists", None, term)
        });
        let people = request(&seat, "/Persons", None, term);
        [items.finish(), artists.finish(), people]
    });
    if !seat.is_current() || responses.iter().all(Option::is_none) {
        return None;
    }
    let partial = responses.iter().any(Option::is_none);
    let mut shelves: Vec<_> = Kind::ALL
        .into_iter()
        .map(|kind| (kind, Vec::new()))
        .collect();
    for item in responses.into_iter().flatten().flatten() {
        let Some(kind) = Kind::of(&item) else {
            continue;
        };
        let row = &mut shelves[kind as usize].1;
        if let Some(hit) = Hit::from_item(item, row.len()) {
            row.push(hit);
        }
    }
    shelves.retain(|(_, rows)| !rows.is_empty());
    Some(Results {
        shelves,
        suggestions: Vec::new(),
        partial,
    })
}
