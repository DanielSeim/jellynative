//! Destructive media requests retain the exact signed viewer and recheck the selected item.
use crate::catalog::ServerId;
use crate::http::Method;

use super::api::Q;
use super::ids;
use super::models::BaseItemDto;
use super::music::Binding;
use super::signed_in::SignedIn;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Outcome {
    Removed,
    Refused,
    Unavailable,
}

/// The ordinary TV details page deletes only video leaves. The server remains the authority
/// for whether the signed viewer can delete the exact item at the time of confirmation.
pub(crate) fn delete(sid: ServerId, binding: Binding, key: &str) -> Outcome {
    let Ok(seat) = SignedIn::capture(sid) else {
        return Outcome::Refused;
    };
    if seat.binding() != binding {
        return Outcome::Refused;
    }
    let Some(id) = ids::guid_of_key(key) else {
        return Outcome::Refused;
    };
    let path = Q::new(format!("/Items/{id}"))
        .s("userId", &seat.user)
        .s("Fields", "CanDelete")
        .build();
    let Ok(reply) = seat.exchange(Method::Get, &path, None) else {
        return Outcome::Unavailable;
    };
    match reply.status {
        404 => return Outcome::Removed,
        401 | 403 => return Outcome::Refused,
        200 => {}
        _ => return Outcome::Unavailable,
    }
    let Ok(item) = serde_json::from_slice::<BaseItemDto>(&reply.body) else {
        return Outcome::Unavailable;
    };
    if ids::normalize(&item.id) != ids::normalize(&id)
        || item.can_delete != Some(true)
        || item.is_folder
        || !matches!(
            item.kind.as_str(),
            "Movie" | "Episode" | "Video" | "Recording"
        )
    {
        return Outcome::Refused;
    }
    let Ok(reply) = seat.exchange(Method::Delete, &format!("/Items/{id}"), None) else {
        return Outcome::Unavailable;
    };
    if reply.status == 401 || reply.status == 403 {
        return Outcome::Refused;
    }
    if !(200..300).contains(&reply.status) && reply.status != 404 {
        return Outcome::Unavailable;
    }
    // Deletion can complete asynchronously. Do not send another mutation if verification is
    // delayed; only re-read the exact target until the server confirms it has disappeared.
    for _ in 0..15 {
        let Ok(reply) = seat.exchange(Method::Get, &path, None) else {
            return Outcome::Unavailable;
        };
        if reply.status == 404 {
            return Outcome::Removed;
        }
        if reply.status != 200 {
            return Outcome::Unavailable;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    Outcome::Unavailable
}
