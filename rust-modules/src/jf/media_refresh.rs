//! Queue metadata refresh for the exact signed-in administrator and media item.
use super::{
    api::Q,
    ids,
    models::{BaseItemDto, UserDto},
    music::Binding,
    signed_in::{RequestError, SignedIn},
};
use crate::catalog::ServerId;
use crate::http::Method;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Scan,
    Missing,
    All,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Options {
    pub mode: Mode,
    pub replace_images: bool,
    pub regenerate_trickplay: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Queued,
    Refused,
    Unavailable,
}

pub(super) fn administrator(user: &str, body: &[u8]) -> bool {
    serde_json::from_slice::<UserDto>(body).is_ok_and(|dto| {
        ids::normalize(&dto.id) == ids::normalize(user)
            && dto.policy.is_administrator
            && !dto.policy.is_disabled
    })
}

/// The menu offers refresh only for the viewer who owns the current signed detail.
pub(crate) fn access(sid: ServerId) -> Option<Binding> {
    let seat = SignedIn::capture(sid).ok()?;
    let body = seat.send(Method::Get, "/Users/Me", None).ok()?;
    administrator(&seat.user, &body).then(|| seat.binding())
}

fn path(item: &str, options: Options) -> String {
    let full = options.mode != Mode::Scan;
    let mode = if full { "FullRefresh" } else { "Default" };
    Q::new(format!("/Items/{item}/Refresh"))
        .b("Recursive", true)
        .s("ImageRefreshMode", mode)
        .s("MetadataRefreshMode", mode)
        .b("ReplaceAllImages", full && options.replace_images)
        .b("RegenerateTrickplay", full && options.regenerate_trickplay)
        .b("ReplaceAllMetadata", options.mode == Mode::All)
        .build()
}

fn run(
    item: &str,
    user: &str,
    options: Options,
    mut send: impl FnMut(Method, &str) -> Result<Vec<u8>, RequestError>,
) -> Result<(), RequestError> {
    let me = send(Method::Get, "/Users/Me")?;
    if !administrator(user, &me) {
        return Err(RequestError::Refused);
    }
    let body = send(
        Method::Get,
        &Q::new(format!("/Items/{item}")).s("userId", user).build(),
    )?;
    let dto: BaseItemDto = serde_json::from_slice(&body).map_err(|_| RequestError::Unavailable)?;
    if ids::normalize(&dto.id) != ids::normalize(item)
        || !matches!(dto.kind.as_str(), "Movie" | "Episode")
    {
        return Err(RequestError::Refused);
    }
    send(Method::Post, &path(item, options))?;
    Ok(())
}

pub(crate) fn refresh(sid: ServerId, binding: Binding, key: &str, options: Options) -> Outcome {
    let Ok(seat) = SignedIn::capture(sid) else {
        return Outcome::Refused;
    };
    if seat.binding() != binding {
        return Outcome::Refused;
    }
    let Some(item) = ids::guid_of_key(key) else {
        return Outcome::Refused;
    };
    match run(&item, &seat.user, options, |method, path| {
        seat.send(method, path, None)
    }) {
        Ok(()) => Outcome::Queued,
        Err(RequestError::Refused | RequestError::Changed) => Outcome::Refused,
        Err(RequestError::Unavailable) => Outcome::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const USER: &str = "0123456789abcdef0123456789abcdef";
    const ITEM: &str = "1123456789abcdef0123456789abcdef";
    fn profile(admin: bool) -> Vec<u8> {
        serde_json::json!({"Id":USER,"Policy":{"IsAdministrator":admin}})
            .to_string()
            .into_bytes()
    }

    #[test]
    fn stock_mode_only_replaces_images_and_trickplay_on_a_full_refresh() {
        for (mode, refresh, replace) in [
            (Mode::Scan, "Default", false),
            (Mode::Missing, "FullRefresh", false),
            (Mode::All, "FullRefresh", true),
        ] {
            let query = path(
                ITEM,
                Options {
                    mode,
                    replace_images: true,
                    regenerate_trickplay: true,
                },
            );
            assert!(query.contains(&format!("ImageRefreshMode={refresh}")));
            assert!(query.contains(&format!("MetadataRefreshMode={refresh}")));
            assert!(query.contains(&format!("ReplaceAllMetadata={replace}")));
            assert!(query.contains(&format!("ReplaceAllImages={}", mode != Mode::Scan)));
            assert!(query.contains(&format!("RegenerateTrickplay={}", mode != Mode::Scan)));
        }
    }

    #[test]
    fn ineligible_or_reassigned_viewer_cannot_submit() {
        for me in [
            profile(false),
            serde_json::json!({"Id":ITEM,"Policy":{"IsAdministrator":true}})
                .to_string()
                .into_bytes(),
        ] {
            let mut requests = 0;
            let result = run(ITEM, USER, Options::default(), |method, path| {
                requests += 1;
                assert_eq!(method, Method::Get);
                assert_eq!(path, "/Users/Me");
                Ok(me.clone())
            });
            assert!(matches!(result, Err(RequestError::Refused)));
            assert_eq!(requests, 1);
        }
    }

    #[test]
    fn refresh_checks_the_item_before_the_single_queued_mutation() {
        let mut requests = 0;
        let result = run(ITEM, USER, Options::default(), |method, url| {
            requests += 1;
            match requests {
                1 => {
                    assert_eq!(url, "/Users/Me");
                    Ok(profile(true))
                }
                2 => {
                    assert_eq!(method, Method::Get);
                    assert!(url.starts_with(&format!("/Items/{ITEM}?")));
                    Ok(serde_json::json!({"Id":ITEM,"Type":"Movie"})
                        .to_string()
                        .into_bytes())
                }
                3 => {
                    assert_eq!(method, Method::Post);
                    assert_eq!(url, path(ITEM, Options::default()));
                    Ok(Vec::new())
                }
                _ => panic!("duplicate metadata refresh"),
            }
        });
        assert!(result.is_ok());
        assert_eq!(requests, 3);
    }
}
