//! Jellyfin artwork addressing: which image an item draws, and the request that fetches it.
//!
//! An item's artwork is held as `/library/metadata/{key}/{thumb|art|clearLogo}/{guid}-{tag}`, the
//! path shape the poster store keys its memo, disk cache and cold-open Home cache by; the GUID
//! rides in the tag segment so a path persisted by an earlier run still resolves. [`jf_image_path`]
//! turns one into `/Items/{id}/Images/{Primary|Backdrop|Logo}` at request time.
use super::ids;
use super::models::BaseItemDto;
use crate::catalog::{HexColor, UltraBlurColors};
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};

/// Which item's Logo image stands for an interned key — an episode or season has none of its own
/// and borrows its series', which `/library/metadata/{rk}/clearLogo` (built by the poster store
/// from a key alone) cannot say.
fn logo_owners() -> &'static Mutex<HashMap<i64, String>> {
    static T: OnceLock<Mutex<HashMap<i64, String>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn logo_owner(rk: i64) -> Option<String> {
    logo_owners().lock().ok()?.get(&rk).cloned()
}

fn note_logo_owner(rk: i64, owner: &str) {
    if rk == 0 || owner.is_empty() {
        return;
    }
    if let Ok(mut t) = logo_owners().lock() {
        t.insert(rk, ids::normalize(owner));
    }
}

/// Record whose Logo `it`'s key draws: its own, else its parent's or series'.
pub fn note_logo(it: &BaseItemDto) {
    let rk = ids::intern(&it.id);
    if it.image_tags.contains_key("Logo") {
        note_logo_owner(rk, &it.id);
    } else if let Some(owner) = it.parent_logo_item_id.as_deref().or(it.series_id.as_deref()) {
        note_logo_owner(rk, owner);
    }
}

/// `/library/metadata/{rk}/{slot}/{guid}-{tag}` for `guid`'s image, `""` without a tag.
pub fn art_path(guid: &str, slot: &str, tag: Option<&str>) -> String {
    match (ids::intern(guid), tag) {
        (rk, Some(tag)) if rk != 0 && !tag.is_empty() => {
            format!("/library/metadata/{rk}/{slot}/{}-{tag}", ids::normalize(guid))
        }
        _ => String::new(),
    }
}

const BLURHASH_METADATA_CAP: usize = 4096;

#[derive(Default)]
struct BlurMetadata {
    values: HashMap<String, String>,
    order: VecDeque<String>,
}

fn blur_metadata() -> &'static Mutex<BlurMetadata> {
    static CACHE: OnceLock<Mutex<BlurMetadata>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BlurMetadata::default()))
}

fn remember_blurhash(item: &BaseItemDto, path: &str, image_type: &str, tag: Option<&str>) {
    if path.is_empty() { return; }
    let Some(hash) = tag.and_then(|tag| item.image_blur_hashes.get(image_type)?.get(tag)) else { return; };
    if !(6..=166).contains(&hash.len()) { return; }
    let mut cache = blur_metadata().lock().unwrap_or_else(|error| error.into_inner());
    if cache.values.contains_key(path) { return; }
    if cache.values.len() >= BLURHASH_METADATA_CAP {
        if let Some(old) = cache.order.pop_front() { cache.values.remove(&old); }
    }
    cache.order.push_back(path.to_owned());
    cache.values.insert(path.to_owned(), hash.clone());
}

fn art_with_blurhash(item: &BaseItemDto, guid: &str, slot: &str, tag: Option<&str>) -> String {
    let path = art_path(guid, slot, tag);
    let image_type = match slot {
        "thumb" => "Primary",
        "thumbLand" => "Thumb",
        "art" => "Backdrop",
        "banner" => "Banner",
        _ if slot.starts_with("art-") => "Backdrop",
        _ => return path,
    };
    remember_blurhash(item,&path,image_type,tag);
    path
}

/// The exact hash for the tagged artwork path a signed metadata response supplied.
pub(crate) fn blurhash_for(path: &str) -> Option<String> {
    blur_metadata().lock().unwrap_or_else(|error| error.into_inner()).values.get(path).cloned()
}

/// The item's own Primary image, `""` when it has none.
pub fn primary(it: &BaseItemDto) -> String {
    art_with_blurhash(it,&it.id, "thumb", it.image_tags.get("Primary").map(String::as_str))
}

/// The series' Primary image an episode or season carries, `""` when there is none.
pub fn series_primary(it: &BaseItemDto) -> String {
    art_with_blurhash(it,it.series_id.as_deref().unwrap_or(""), "thumb", it.series_primary_image_tag.as_deref())
}

/// The poster an item wears as itself: its own Primary, or a season without one its series'.
pub fn thumb(it: &BaseItemDto) -> String {
    let own = primary(it);
    if own.is_empty() && it.kind == "Season" { series_primary(it) } else { own }
}

/// Artwork for a library or playlist card. Episode cards wear the series poster and
/// retain the episode's own still for landscape tiles.
pub fn poster_and_still(it: &BaseItemDto) -> (String, String) {
    if it.kind != "Episode" {
        return (thumb(it), String::new());
    }
    let still = primary(it);
    let series = series_primary(it);
    let poster = if series.is_empty() { still.clone() } else { series };
    (poster, still)
}

/// The item's backdrop, else the one it inherits from its parent (an episode's series).
pub fn backdrop(it: &BaseItemDto) -> String {
    match it.backdrop_image_tags.first() {
        Some(tag) => art_with_blurhash(it,&it.id, "art", Some(tag)),
        None => match (&it.parent_backdrop_item_id, it.parent_backdrop_image_tags.first()) {
            (Some(owner), Some(tag)) => art_with_blurhash(it,owner, "art", Some(tag)),
            _ => String::new(),
        },
    }
}

/// A particular original backdrop, including its index in the cache key and request.
pub(crate) fn indexed_backdrop(it: &BaseItemDto, index: usize) -> String {
    let Some(tag) = it.backdrop_image_tags.get(index) else { return String::new(); };
    if index == 0 { return art_with_blurhash(it,&it.id, "art", Some(tag)); }
    art_with_blurhash(it,&it.id, &format!("art-{index}"), Some(tag))
}

/// Thumbnail selection for the TV playback rows, with inherited episode images enabled.
pub fn home_playback_image(it: &BaseItemDto) -> String {
    home_playback_image_with_episode(it, false)
}

/// The stock Home preference disables inherited thumbs/backdrops when showing episode images.
pub(crate) fn home_playback_image_with_episode(it: &BaseItemDto, episode_images: bool) -> String {
    let inherit = !episode_images || it.kind != "Episode";
    let picks = [
        (Some(it.id.as_str()), "thumbLand", it.image_tags.get("Thumb").map(String::as_str)),
        (it.series_id.as_deref().filter(|_| inherit), "thumbLand", it.series_thumb_image_tag.as_deref()),
        (it.parent_thumb_item_id.as_deref().filter(|_| inherit), "thumbLand", it.parent_thumb_image_tag.as_deref()),
        (Some(it.id.as_str()), "art", it.backdrop_image_tags.first().map(String::as_str)),
        (it.parent_backdrop_item_id.as_deref().filter(|_| inherit && it.kind == "Episode"), "art",
            it.parent_backdrop_image_tags.first().map(String::as_str)),
        (Some(it.id.as_str()), "thumb", it.image_tags.get("Primary").map(String::as_str)),
        (it.series_id.as_deref(), "thumb", it.series_primary_image_tag.as_deref()),
    ];
    picks.into_iter().find_map(|(id, slot, tag)| {
        let tag = tag.filter(|tag| !tag.is_empty())?;
        let key = art_with_blurhash(it,id?, slot, Some(tag));
        (!key.is_empty()).then_some(key)
    }).unwrap_or_default()
}

#[cfg(test)]
#[test]
fn playback_thumbnail_keeps_the_jellyfin_owner_and_image_type() {
    let mut item: BaseItemDto = serde_json::from_str(r#"{
        "Id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "Type":"Episode",
        "SeriesId":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "SeriesThumbImageTag":"series-tag",
        "ParentBackdropItemId":"cccccccccccccccccccccccccccccccc",
        "ParentBackdropImageTags":["parent"], "ImageTags":{"Primary":"still"}
    }"#).unwrap();
    let request = |item: &BaseItemDto| jf_image_path(&home_playback_image(item), 420, 236, false).unwrap();
    assert!(request(&item).starts_with("/Items/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb/Images/Thumb?"));
    let episode = jf_image_path(&home_playback_image_with_episode(&item, true), 420, 236, false).unwrap();
    assert!(episode.starts_with("/Items/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/Images/Primary?"));
    item.image_tags.insert("Thumb".into(), "own-tag".into());
    assert!(request(&item).starts_with("/Items/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/Images/Thumb?"));
    item.image_tags.remove("Thumb");
    item.series_thumb_image_tag = None;
    assert!(request(&item).starts_with("/Items/cccccccccccccccccccccccccccccccc/Images/Backdrop?"));
    item.parent_backdrop_item_id = None;
    assert!(request(&item).starts_with("/Items/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/Images/Primary?"));
}

/// A person's portrait as a search hit carries it: keyed by the person's interned id alone.
pub fn person_thumb(p: &BaseItemDto) -> String {
    let Some(tag) = p.image_tags.get("Primary") else { return String::new(); };
    let key = format!("/library/metadata/{}/thumb/{tag}", ids::intern(&p.id));
    remember_blurhash(p,&key,"Primary",Some(tag));
    key
}

/// The artwork slot a Jellyfin USER's picture is held under — a user is not an item, so its
/// request is `/UserImage`, not `/Items/{id}/Images`.
const USER_SLOT: &str = "userImage";

/// A Jellyfin user's own picture as an artwork path, `""` without a tag (no picture). Held in the
/// same shape as an item's art so the poster store memoizes, caches and evicts it like any other
/// image; [`jf_image_path`] turns it into `/UserImage?userId=…`. The tag rides in the path, so a
/// picture changed on the server is a new key rather than a stale cached one.
pub fn user_image(user_id: &str, tag: &str) -> String {
    art_path(user_id, USER_SLOT, Some(tag))
}

/// `{guid}-{tag}` → (`guid`, `tag`); a bare tag (an app-built path) → (`None`, `tag`).
pub(crate) fn split_art_tag(seg: &str) -> (Option<&str>, &str) {
    match seg.split_at_checked(32) {
        Some((g, rest)) if rest.starts_with('-') && g.bytes().all(|b| b.is_ascii_hexdigit()) => (Some(g), &rest[1..]),
        _ => (None, seg),
    }
}

/// The Jellyfin image request for an artwork path, or `None` when `src` is not one.
/// Anonymous on every supported server (measured: 200 with no credential on 12.0), so no token.
pub fn jf_image_path(src: &str, w: i64, h: i64, png: bool) -> Option<String> {
    let rest = src.strip_prefix("/library/metadata/")?;
    let mut parts = rest.splitn(3, '/');
    let rk: i64 = parts.next()?.parse().ok()?;
    let slot = parts.next()?;
    let (carried, tag) = match parts.next().filter(|t| !t.is_empty()).map(split_art_tag) {
        Some((g, t)) => (g.map(str::to_string), Some(t).filter(|t| !t.is_empty())),
        None => (None, None),
    };
    let mut q = if slot == USER_SLOT {
        let user = carried.or_else(|| ids::guid_of(rk))?;
        format!("/UserImage?userId={user}&maxWidth={w}&maxHeight={h}&quality=90")
    } else {
        item_image_path(rk, slot, carried, w, h)?
    };
    if let Some(tag) = tag {
        q.push_str("&tag=");
        q.push_str(&crate::catalog::urlenc_str(tag));
    }
    if png {
        q.push_str("&format=Png");
    }
    Some(q)
}

/// `/Items/{owner}/Images/{type}?…` for an item's artwork slot, without its tag or format.
fn item_image_path(rk: i64, slot: &str, carried: Option<String>, w: i64, h: i64) -> Option<String> {
    if let Some(editor) = slot.strip_prefix("editor-") {
        let (kind, index) = editor.split_once('-')?;
        let kind = super::image_editor::ImageType::parse(kind)?;
        let index: u32 = index.parse().ok()?;
        let owner = carried.or_else(|| ids::guid_of(rk))?;
        return Some(format!("/Items/{owner}/Images/{}/{index}?maxWidth={w}&maxHeight={h}&quality=90", kind.wire()));
    }
    let backdrop_index = slot.strip_prefix("art-").and_then(|index| index.parse::<u32>().ok());
    let image_type = match slot {
        "thumb" => "Primary",
        "art" => "Backdrop",
        "clearLogo" => "Logo",
        "thumbLand" => "Thumb",
        "banner" => "Banner",
        "disc" => "Disc",
        _ if backdrop_index.is_some() => "Backdrop",
        _ => return None,
    };
    let owner = if slot == "clearLogo" { logo_owner(rk) } else { None }
        .or(carried)
        .or_else(|| ids::guid_of(rk))?;
    let index = backdrop_index.map_or_else(String::new, |index| format!("/{index}"));
    Some(format!("/Items/{owner}/Images/{image_type}{index}?maxWidth={w}&maxHeight={h}&quality=90"))
}

/// Server-selected provider artwork is a public HTTPS resource. It travels through the
/// bounded image transport without the Jellyfin server's authorization or headers.
const REMOTE_PREVIEW: &str = "jf-remote-image:";
pub(crate) fn remote_preview(url: &str) -> String {
    if public_preview(url).is_some() { format!("{REMOTE_PREVIEW}{url}") } else { String::new() }
}
pub(crate) fn remote_preview_url(path: &str) -> Option<(&str, &str)> {
    public_preview(path.strip_prefix(REMOTE_PREVIEW)?)
}
fn public_preview(url: &str) -> Option<(&str, &str)> {
    let (authority, path) = url.strip_prefix("https://")?.split_once('/')?;
    // A provider preview never supplies credentials, literal IPs, arbitrary ports or fragments.
    let host = authority.strip_suffix(":443").unwrap_or(authority);
    if host.contains(['@', ':', '[', ']', '?', '#']) || !host.contains('.') ||
        [".local", ".localhost", ".internal", ".lan", ".home"].iter().any(|suffix|host.to_ascii_lowercase().ends_with(suffix)) ||
        host.parse::<std::net::Ipv4Addr>().is_ok() ||
        !host.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-') ||
        path.contains(['#', '\\', '\n', '\r', '\0']) || url.len() > 230 {
        return None;
    }
    Some((authority, path))
}

/// The four ambient-wash corners from the backdrop's BlurHash, else the poster's.
pub fn ultra_blur(it: &BaseItemDto) -> Option<UltraBlurColors> {
    let pick = |slot: &str, tag: Option<&str>| {
        let m = it.image_blur_hashes.get(slot)?;
        tag.and_then(|t| m.get(t)).or_else(|| m.values().next()).cloned()
    };
    let hash = pick("Backdrop", it.backdrop_image_tags.first().map(String::as_str))
        .or_else(|| pick("Primary", it.image_tags.get("Primary").map(String::as_str)))?;
    let c = super::blurhash::corners(&hash)?;
    Some(UltraBlurColors {
        top_left: HexColor(c[0]),
        top_right: HexColor(c[1]),
        bottom_right: HexColor(c[2]),
        bottom_left: HexColor(c[3]),
    })
}

#[cfg(test)]
mod screensaver_tests {
    use super::*;

    #[test]
    fn provider_preview_cannot_attach_the_signed_server_credential_or_target_literal_addresses() {
        let path=remote_preview("https://image.example.org/provider/cover.jpg");
        assert_eq!(remote_preview_url(&path),Some(("image.example.org","provider/cover.jpg")));
        for url in [
            "http://image.example.org/cover.jpg", "https://viewer@image.example.org/cover.jpg",
            "https://192.168.1.1/cover.jpg", "https://[::1]/cover.jpg", "https://nas.local/cover.jpg",
            "https://image.example.org:8443/cover.jpg", "https://image.example.org/cover.jpg#target",
        ] { assert!(remote_preview(url).is_empty()); }
        assert!(remote_preview_url("/Items/fixture/Images/Primary?api_key=synthetic").is_none());
    }

    #[test]
    fn blurhash_metadata_belongs_to_the_exact_artwork_tag() {
        let item: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "c31f1e68c90f448b829d7f411b751e8a", "ImageTags": {"Primary":"specific"},
            "ImageBlurHashes": {"Primary":{"specific":"00AAAB","other":"00AAAA"}}
        })).unwrap();
        let path = primary(&item);
        assert_eq!(blurhash_for(&path).as_deref(),Some("00AAAB"));
        assert_eq!(blurhash_for(&art_path(&item.id,"thumb",Some("other"))),None);
    }

    #[test]
    fn an_indexed_backdrop_requests_the_matching_server_image() {
        let item: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "4e91828694d046fda08480cd2a98e521", "BackdropImageTags": ["first", "second"]
        })).unwrap();
        let first = indexed_backdrop(&item, 0);
        let second = indexed_backdrop(&item, 1);
        assert_ne!(first, second);
        assert!(jf_image_path(&first,1920,1080,false).unwrap().contains("/Images/Backdrop?maxWidth=1920"));
        let request = jf_image_path(&second,1920,1080,false).unwrap();
        assert!(request.contains("/Images/Backdrop/1?maxWidth=1920"));
        assert!(request.ends_with("&tag=second"));
        assert!(indexed_backdrop(&item,2).is_empty());
    }
}
