//! Destructive media requests retain the exact signed viewer and recheck the selected item.
use crate::catalog::ServerId;
use crate::http::{Method, Reply};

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
    execute(&id, &seat.user, |method, path| {
        seat.exchange(method, path, None).ok()
    })
}

fn execute(id: &str, user: &str, mut send: impl FnMut(Method, &str) -> Option<Reply>) -> Outcome {
    let path = Q::new(format!("/Items/{id}"))
        .s("userId", user)
        .s("Fields", "CanDelete")
        .build();
    let Some(reply) = send(Method::Get, &path) else {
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
    if ids::normalize(&item.id) != ids::normalize(id)
        || item.can_delete != Some(true)
        || item.is_folder
        || !matches!(
            item.kind.as_str(),
            "Movie" | "Episode" | "Video" | "Recording"
        )
    {
        return Outcome::Refused;
    }
    let Some(reply) = send(Method::Delete, &format!("/Items/{id}")) else {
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
        let Some(reply) = send(Method::Get, &path) else {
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

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: &str = "11223344556677889900aabbccddeeff";
    fn reply(status: i32, body: serde_json::Value) -> Reply {
        Reply {
            status,
            body: serde_json::to_vec(&body).unwrap(),
            peer_pin: None,
        }
    }

    #[test]
    fn current_permission_and_identity_must_admit_the_exact_video_leaf() {
        for item in [
            serde_json::json!({"Id": ITEM, "Type":"Movie", "CanDelete":false}),
            serde_json::json!({"Id": ITEM, "Type":"Movie"}),
            serde_json::json!({"Id":"aabbccddeeff00112233445566778899", "Type":"Movie", "CanDelete":true}),
            serde_json::json!({"Id": ITEM, "Type":"Movie", "IsFolder":true, "CanDelete":true}),
            serde_json::json!({"Id": ITEM, "Type":"MusicAlbum", "CanDelete":true}),
        ] {
            let mut reads = 0;
            let result = execute(ITEM, "fixture-viewer", |method, _| {
                assert_eq!(
                    method,
                    Method::Get,
                    "unapproved target must never receive DELETE"
                );
                reads += 1;
                Some(reply(200, item.clone()))
            });
            assert_eq!(result, Outcome::Refused);
            assert_eq!(reads, 1);
        }
    }

    #[test]
    fn one_signed_delete_is_followed_by_an_exact_absence_read() {
        let mut steps = 0;
        let outcome = execute(ITEM, "fixture-viewer", |method, path| {
            steps += 1;
            match steps {
                1 => {
                    assert_eq!(method, Method::Get);
                    assert!(path.starts_with(&format!("/Items/{ITEM}?")));
                    Some(reply(
                        200,
                        serde_json::json!({"Id": ITEM, "Type":"Movie", "CanDelete":true}),
                    ))
                }
                2 => {
                    assert_eq!(method, Method::Delete);
                    assert_eq!(path, format!("/Items/{ITEM}"));
                    Some(reply(204, serde_json::Value::Null))
                }
                3 => {
                    assert_eq!(method, Method::Get);
                    assert!(path.starts_with(&format!("/Items/{ITEM}?")));
                    Some(reply(404, serde_json::Value::Null))
                }
                _ => panic!("duplicate request after authoritative absence"),
            }
        });
        assert_eq!(outcome, Outcome::Removed);
        assert_eq!(steps, 3);
    }
}
