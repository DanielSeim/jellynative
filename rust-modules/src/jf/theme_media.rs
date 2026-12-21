//! Signed theme-media lookups for the stock detail-page background experience.
use super::{
    api::Q,
    convert, ids,
    models::BaseItemDto,
    music::{Binding, Row},
    preferences::ThemeMediaPreferences,
    signed_in::SignedIn,
};
use crate::{catalog::ServerId, http::Method};
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct ThemeResult {
    owner_id: Option<String>,
    items: Vec<BaseItemDto>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct ThemeResponse {
    theme_songs_result: Option<ThemeResult>,
    theme_videos_result: Option<ThemeResult>,
}

impl ThemeResponse {
    fn select(self, choices: ThemeMediaPreferences) -> Option<(ThemeResult, bool)> {
        if choices.videos {
            if let Some(videos) = self
                .theme_videos_result
                .filter(|result| !result.items.is_empty())
            {
                return Some((videos, true));
            }
        }
        if choices.songs {
            self.theme_songs_result.map(|songs| (songs, false))
        } else {
            None
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Video {
    pub rk: String,
    pub part: String,
    pub vcodec: String,
    pub acodec: String,
    pub title: String,
}

pub(crate) enum Media {
    Songs(Vec<Row>),
    Videos(Vec<Video>),
}

pub(crate) struct ThemeMedia {
    pub owner: String,
    pub media: Media,
}

fn get<T: serde::de::DeserializeOwned>(signed: &SignedIn, path: String) -> Option<T> {
    let body = signed.send(Method::Get, &path, None).ok()?;
    serde_json::from_slice(&body).ok()
}

fn video(signed: &SignedIn, item: BaseItemDto) -> Option<Video> {
    if item.media_type.as_deref() != Some("Video") {
        return None;
    }
    let rk = ids::rating_key(&item.id);
    if rk.is_empty() {
        return None;
    }
    let detail: BaseItemDto = get(
        signed,
        Q::new(format!("/Items/{}", ids::normalize(&item.id)))
            .s("UserId", &signed.user)
            .s("Fields", "MediaSources")
            .build(),
    )?;
    if ids::normalize(&detail.id) != ids::normalize(&item.id) {
        return None;
    }
    let source = detail
        .media_sources
        .first()
        .filter(|source| !source.id.is_empty())?;
    let (vcodec, acodec) = convert::primary_codecs(source);
    Some(Video {
        rk,
        part: convert::part_key(&detail.id, source),
        vcodec,
        acodec,
        title: detail.name,
    })
}

/// The stock TV checks the item, requests inherited theme media in random server order, and
/// prefers actual theme videos when they exist. A changed sign-in invalidates every response.
pub(crate) fn load(
    sid: ServerId,
    binding: Binding,
    rk: &str,
    choices: ThemeMediaPreferences,
) -> Option<ThemeMedia> {
    if !choices.songs && !choices.videos {
        return None;
    }
    let signed = SignedIn::capture(sid).ok()?;
    if signed.binding() != binding || !signed.is_current() {
        return None;
    }
    let guid = ids::guid_of(rk.parse().ok()?)?;
    let item: BaseItemDto = get(
        &signed,
        Q::new(format!("/Items/{guid}"))
            .s("UserId", &signed.user)
            .build(),
    )?;
    if ids::normalize(&item.id) != ids::normalize(&guid)
        || item.collection_type.is_some()
        || !matches!(
            item.kind.as_str(),
            "Movie" | "Series" | "Season" | "Episode" | "Video" | "MusicVideo"
        )
    {
        return None;
    }
    let answer: ThemeResponse = get(
        &signed,
        Q::new(format!("/Items/{guid}/ThemeMedia"))
            .s("UserId", &signed.user)
            .b("InheritFromParent", true)
            .s("SortBy", "Random")
            .build(),
    )?;
    let (result, videos) = answer.select(choices)?;
    let owner = ids::normalize(result.owner_id.as_deref()?);
    if owner.len() != 32 {
        return None;
    }
    let media = if videos {
        let rows: Vec<_> = result
            .items
            .into_iter()
            .filter_map(|item| video(&signed, item))
            .collect();
        if rows.is_empty() {
            return None;
        }
        Media::Videos(rows)
    } else {
        let rows: Vec<_> = result
            .items
            .into_iter()
            .filter(|item| item.media_type.as_deref() == Some("Audio"))
            .enumerate()
            .filter_map(|(index, item)| Row::from_item(item, index))
            .collect();
        if rows.is_empty() {
            return None;
        }
        Media::Songs(rows)
    };
    signed.is_current().then_some(ThemeMedia { owner, media })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_theme_video_precedence_and_song_fallback_follow_the_enabled_types() {
        let response = || {
            serde_json::from_str::<ThemeResponse>(r#"{"ThemeSongsResult":{"OwnerId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","Items":[{"Id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","MediaType":"Audio"}]},"ThemeVideosResult":{"OwnerId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","Items":[{"Id":"cccccccccccccccccccccccccccccccc","MediaType":"Video"}]}}"#).unwrap()
        };
        assert!(response()
            .select(ThemeMediaPreferences::default())
            .is_none());
        assert!(
            !response()
                .select(ThemeMediaPreferences {
                    songs: true,
                    videos: false
                })
                .unwrap()
                .1
        );
        assert!(
            response()
                .select(ThemeMediaPreferences {
                    songs: true,
                    videos: true
                })
                .unwrap()
                .1
        );
        let mut no_videos = response();
        no_videos
            .theme_videos_result
            .as_mut()
            .unwrap()
            .items
            .clear();
        assert!(
            !no_videos
                .select(ThemeMediaPreferences {
                    songs: true,
                    videos: true
                })
                .unwrap()
                .1
        );
    }
}
