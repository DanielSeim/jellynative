//! The stock backdrop screensaver requests a bounded, random set of signed-in library artwork.
use super::{api::Q, images, models::{BaseItemDto, QueryResult}, signed_in::SignedIn};
use crate::{catalog::ServerId, http::Method};
use std::hash::{BuildHasher, RandomState};

pub(crate) fn backdrops(sid: ServerId, binding: (u32, u32)) -> Option<Vec<String>> {
    let session = SignedIn::capture(sid).ok()?;
    if session.binding() != binding { return None; }
    let query = Q::new("/Items").s("UserId", &session.user)
        .s("ImageTypes", "Backdrop").s("EnableImageTypes", "Backdrop")
        .s("IncludeItemTypes", "Movie,Series,MusicArtist").s("SortBy", "Random")
        .b("Recursive", true).s("Fields", "Taglines").i("ImageTypeLimit", 10)
        .i("StartIndex", 0).i("Limit", 200);
    let bytes = session.send(Method::Get, &query.build(), None).ok()?;
    let page: QueryResult<BaseItemDto> = serde_json::from_slice(&bytes).ok()?;
    let random = RandomState::new();
    Some(page.items.into_iter().filter_map(|item| {
        let count = item.backdrop_image_tags.len();
        if count == 0 { return None; }
        let index = (random.hash_one(&item.id) % count as u64) as usize;
        let path = images::indexed_backdrop(&item,index);
        (!path.is_empty()).then_some(path)
    }).collect())
}
