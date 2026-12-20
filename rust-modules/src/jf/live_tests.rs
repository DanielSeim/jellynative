//! Contract tests against a REAL Jellyfin server, through the same `catalog::Client` and `Jf` ops
//! the app reads. Ignored by default; run with
//!
//! ```text
//! JF_URL=http://127.0.0.1:8096 JF_USER=… JF_PASS=… cargo test --lib jf::live_tests -- --ignored --test-threads=1
//! ```
//!
//! Use a dedicated TEST account: the playback test writes progress and watched state. The tests
//! print counts and verdicts only — never titles, paths or tokens (the library is private).
use super::{auth, ids, seat};
use crate::catalog::{
    Client, Origin, SectionQuery, TimelineReport, TimelineState, TranscodeOffset, TranscodeSpec,
};

const CLIENT_ID: &str = "nativejelly-jf-live-test";

pub(crate) struct Live {
    pub(crate) client: Client,
    stored: super::store::Stored,
}

pub(crate) fn live() -> Option<Live> {
    let url = std::env::var("JF_URL").ok()?;
    let user = std::env::var("JF_USER").ok()?;
    let pass = std::env::var("JF_PASS").unwrap_or_default();
    let origin = Origin::parse(&url)?;
    let s = auth::sign_in_with_password(&origin, CLIENT_ID, &user, &pass).expect("sign-in");
    seat::register_with(&origin, s.seat());
    Some(Live { stored: super::store::Stored::new(&origin, &s), client: crate::catalog::unregistered_client(origin, &s.token, CLIENT_ID) })
}

macro_rules! need_live {
    () => {
        match $crate::jf::live_tests::live() {
            Some(l) => l,
            None => {
                eprintln!("JF_URL/JF_USER unset — skipping");
                return;
            }
        }
    };
}
pub(crate) use need_live;

/// `(status line, body bytes after the headers)` from the first 64 KiB of a plaintext GET.
pub(crate) fn first_bytes(origin: &Origin, path: &str) -> Option<(String, usize)> {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect((origin.host(), origin.port() as u16)).ok()?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(60))).ok()?;
    write!(s, "GET {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n", origin.authority()).ok()?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    while buf.len() < 64 * 1024 {
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            if buf.len() > at + 4 + 1024 {
                break;
            }
        }
    }
    let at = buf.windows(4).position(|w| w == b"\r\n\r\n")?;
    let status = String::from_utf8_lossy(&buf[..buf.iter().position(|&b| b == b'\r')?]).into_owned();
    Some((status, buf.len() - at - 4))
}

pub(crate) fn first_section(c: &Client, kind: &str) -> Option<i64> {
    c.sections()?.directory.into_iter().find(|d| d.kind == kind).and_then(|d| d.key.parse().ok())
}

#[test]
#[ignore]
fn live_sections_page_sort_and_filter() {
    let l = need_live!();
    let c = &l.client;
    let secs = c.sections().expect("sections");
    eprintln!("sections: {}", secs.directory.len());
    assert!(!secs.directory.is_empty());
    let Some(movies) = first_section(c, "movie") else { return };
    let j = c.jf().expect("a Jellyfin seat");
    let page = j
        .section_page(&SectionQuery { section_key: movies, sort: "addedAt:desc", filters: &[], start: 0, size: 5, include_meta: true })
        .expect("page");
    eprintln!("movies: total {} page {}", page.total, page.items.len());
    assert!(page.total >= page.items.len() as i64);
    assert!(page.meta.as_ref().is_some_and(|m| !m.types[0].sort.is_empty()));
    let first = &page.items[0];
    assert!(ids::rating_key(&first.id).parse::<i64>().is_ok());
    let img = c.image_transcode_path(&super::images::primary(first), 300, 450, false);
    assert!(img.starts_with("/Items/") && img.contains("/Images/Primary"), "artwork resolves to a Jellyfin image");
    let bytes = c.fetch_built(&img).expect("poster bytes");
    assert!(bytes.len() > 1000);

    let genres = c.section_directory(movies, "genre", None, &[]).expect("genres");
    eprintln!("genres: {}", genres.directory.len());
    if let Some(g) = genres.directory.first() {
        let f = vec![("genre".to_string(), g.key.clone())];
        let p = j.section_page(&SectionQuery { section_key: movies, sort: "titleSort", filters: &f, start: 0, size: 50, include_meta: false }).expect("genre page");
        assert!(p.total <= page.total);
    }
    let letters = c.section_directory(movies, "firstCharacter", None, &[]).expect("letters");
    let n: i64 = letters.directory.iter().map(|d| d.size).sum();
    assert_eq!(n, page.total, "the letter index covers the whole library");
}

#[test]
#[ignore]
fn live_home_detail_and_search() {
    let _serial = nj_base::testlock::serial();
    let l = need_live!();
    let c = &l.client;
    let j = c.jf().expect("a Jellyfin seat");
    let shelves: Vec<_> = j.home_shelves(12).expect("home shelves").shelves.into_iter()
        .filter_map(|shelf| match shelf {
            super::JfHomeShelf::Items(shelf) => Some(shelf),
            super::JfHomeShelf::Unanswered { .. } => None,
        }).collect();
    eprintln!("home shelves: {:?}", shelves.iter().map(|s| (s.identifier.as_str(), s.items.len())).collect::<Vec<_>>());
    let cw = j.continue_watching_items(12).expect("continue watching");
    eprintln!("continue watching: {}", cw.len());
    let _ = c.promoted(10);
    if let Some(sec) = first_section(c, "movie") {
        let lh = j.library_shelves(sec, 10).expect("library shelves");
        eprintln!("library shelves: {:?}", lh.iter().map(|s| (s.identifier.as_str(), s.items.len())).collect::<Vec<_>>());
    }
    let media = shelves.first().expect("stock fixture libraries in My Media");
    assert_eq!(media.identifier, super::MY_MEDIA_SHELF);
    assert!(media.items.iter().any(|item| item.collection_type.as_deref() == Some("music")));
    assert!(media.items.iter().any(|item| item.collection_type.as_deref() == Some("movies")));
    if std::env::var_os("NJ_STOCK_FIXTURE").is_some() {
        assert!(media.items.iter().any(|item| item.collection_type.as_deref() == Some("playlists")));
        let server = crate::catalog::register_pinned_with_client_id(
            "", c.origin(), &j.token(), None, CLIENT_ID, Default::default(),
        );
        assert!(crate::catalog::set_current(server));
        super::store::remember(l.stored.clone());
        let binding = super::favorites::binding(server).expect("stock Jellyfin seat");
        let favorites = super::favorites::fetch(server, binding).expect("stock favorites");
        assert!(favorites.complete, "all favorite groups answered on stock Jellyfin");
        let nonempty: Vec<_> = favorites.shelves.iter().filter(|(_, preview)| !preview.items.is_empty())
            .map(|(kind, preview)| {
                assert!(!preview.more);
                assert!(preview.items.iter().all(|item| item.user_data.as_ref().is_some_and(|user| user.is_favorite)));
                (*kind, preview.items.len())
            }).collect();
        use super::favorites::{page, Group, MusicGroup, PageError};
        assert_eq!(nonempty, [(Group::Movies, 1), (Group::Series, 1),
            (Group::Music(MusicGroup::Playlists), 1), (Group::Music(MusicGroup::Artists), 1),
            (Group::Music(MusicGroup::Albums), 1), (Group::Music(MusicGroup::Songs), 2)]);
        let (items, got, total) = page(server, binding, Group::Movies, 0, 1).expect("first favorite page");
        assert_eq!((items.len(), got, total), (1, 1, 1));
        assert!(items[0].user_data.as_ref().is_some_and(|user| user.is_favorite));
        let (items, got, _) = page(server, binding, Group::Movies, 1, 1).expect("end of favorite movies");
        assert!(items.is_empty());
        assert_eq!(got, 0);
        super::store::forget_user(&l.stored.server, &l.stored.user_id);
        assert!(matches!(page(server, binding, Group::Movies, 0, 1), Err(PageError::Changed)));
    }
    let any = shelves.iter().filter(|s| s.identifier != super::MY_MEDIA_SHELF)
        .flat_map(|s| s.items.iter()).find(|it| matches!(it.kind.as_str(), "Movie" | "Series"))
        .map(|it| ids::rating_key(&it.id));
    let Some(rk) = any else { return };
    let d = c.metadata(&rk).expect("detail");
    eprintln!("detail: kind {} media {} markers {} roles {}", d.kind, d.media.len(), d.marker.len(), d.role.len());
    match d.kind.as_str() {
        "show" => {
            let seasons = c.children(&d.rating_key).expect("seasons");
            assert!(!seasons.metadata.is_empty());
            let eps = c.children(&seasons.metadata[0].rating_key).expect("episodes");
            assert!(eps.metadata.iter().all(|e| e.kind == "episode"));
            let all = c.all_leaves(&d.rating_key).expect("all leaves");
            assert!(all.metadata.len() >= eps.metadata.len());
        }
        "movie" => {
            assert!(!d.media.is_empty(), "a movie detail carries its media");
            let p = &d.media[0].part[0];
            assert!(p.key.starts_with("/Videos/") && p.key.contains("static=true"));
        }
        _ => {}
    }
    let _ = j.similar_items(&d.rating_key).expect("similar");
    let _ = c.extras(&d.rating_key).expect("extras");
    let q: String = d.title.chars().take(4).collect();
    let s = j.search_results(&q, 10).expect("search");
    let hits: usize = s.groups.iter().map(|(_, rows)| rows.len()).sum::<usize>() + s.people.len();
    eprintln!("search groups {} hits {hits}", s.groups.len());
    assert!(hits > 0, "an item's own title prefix finds something");
}

#[test]
#[ignore]
fn live_stock_video_audio_channel_limit() {
    if std::env::var("NJ_STOCK_FIXTURE").as_deref() != Ok("1") { return; }
    let _guard = nj_base::testlock::serial();
    let l = need_live!();
    let c = &l.client;
    let j = c.jf().expect("stock viewer");
    let library = first_section(c, "movie").expect("stock movies");
    let page = j.section_page(&SectionQuery { section_key: library, sort: "titleSort", filters: &[],
        start: 0, size: 1, include_meta: false }).expect("stock movie");
    let rk = ids::rating_key(&page.items[0].id);
    let detail = c.metadata(&rk).expect("stock stereo movie");
    let part = &detail.media[0].part[0].key;
    let mut viewer = l.stored.clone();
    viewer.video_audio_channels = Some(super::video_preferences::AudioChannels::Mono);
    super::store::remember(viewer.clone());
    let negotiate = |forced| c.negotiate(&crate::catalog::PlaybackAsk {
        rk: &rk, session: "stock-video-audio-channel-limit", media_source_id: super::convert::media_source_id(part),
        audio_index: Some(1), subtitle_index: None, start_ticks: 0, ceiling: None,
        direct_play: true, live: false, direct_unproven: false, video_copy: true, forced, burn: false,
        hls_segment_secs: None, caps: nj_platform::devcaps::caps(),
    }).playable().expect("stock channel negotiation");
    let mono = negotiate(false);
    assert!(!mono.audio.copied, "a stereo stream cannot be copied under the selected mono limit");
    assert!(mono.url.to_ascii_lowercase().contains("audiochannels=1"), "server did not return a mono audio target");
    let original = negotiate(true);
    assert!(original.audio.copied, "strict original remains an explicit source playback request");
    viewer.video_audio_channels = Some(super::video_preferences::AudioChannels::Auto);
    super::store::remember(viewer);
}

#[test]
#[ignore]
fn live_playback_decisions_reports_and_watched_state() {
    let _guard = nj_base::testlock::serial();
    let l = need_live!();
    let c = &l.client;
    let Some(movies) = first_section(c, "movie") else { return };
    let page = c.jf().expect("a Jellyfin seat")
        .section_page(&SectionQuery { section_key: movies, sort: "titleSort", filters: &[], start: 0, size: 1, include_meta: false })
        .expect("page");
    let rk = ids::rating_key(&page.items[0].id);
    let d = c.metadata(&rk).expect("detail");
    let part = d.media[0].part[0].key.clone();

    let session = "live-test-session";
    let n = c.negotiate(&crate::catalog::PlaybackAsk {
        rk: &rk, session, media_source_id: super::convert::media_source_id(&part), audio_index: None,
        subtitle_index: None, start_ticks: 0, ceiling: None,
        direct_play: true, live: false, direct_unproven: false, video_copy: true, forced: false, burn: false, hls_segment_secs: None,
        caps: nj_platform::devcaps::caps(),
    }).playable().expect("negotiated");
    eprintln!("negotiated: {} video {}->{} audio {}->{}", n.method.as_str(),
        n.video.source, n.video.output, n.audio.source, n.audio.output);

    let url = c.direct_play_url(&part, session);
    assert!(url.path.contains("PlaySessionId=") && super::url::has_api_key(&url.path));
    // The ranged GET the player makes first.
    let r = crate::http::request_bulk(c.origin(), &format!("{}", url.path), crate::http::Method::Get, &["Range: bytes=0-1023"], None).expect("range");
    assert!(r.status == 206 || r.status == 200, "direct play answered {}", r.status);

    for (t, state) in [(1000, TimelineState::Playing), (6000, TimelineState::Paused), (9000, TimelineState::Stopped)] {
        let ok = c.timeline(&TimelineReport { rating_key: &rk, state, time_ms: t, duration_ms: d.duration, session, presented: true,
            play_queue_id: "", play_queue_item_id: "", audio_stream_id: 0, subtitle_stream_id: 0 });
        assert!(ok, "{} report", state.as_str());
    }

    let spec = TranscodeSpec {
        rating_key: &rk, session: "live-test-encode", encoder_session: "live-test-encode", continues: "",
        contract: crate::catalog::EncodeContract { remux: false, no_video_copy: true,
            ceiling: Some(crate::catalog::Ceiling { max_kbps: 3000, max_w: 1280, max_h: 720 }), ..Default::default() },
        audio_stream_id: 0, subtitle_stream_id: 0, offset: TranscodeOffset::from_seconds(30),
        caps: nj_platform::devcaps::caps(),
    };
    let enc = c.transcode(&spec).playable().expect("transcode");
    eprintln!("encode: {} video {}->{} audio {}->{}", enc.method.as_str(),
        enc.video.source, enc.video.output, enc.audio.source, enc.audio.output);
    assert_eq!(enc.method, crate::catalog::PlayMethod::Transcode);
    assert!(enc.url.contains("StartTimeTicks=300000000"));
    let start = crate::catalog::StreamUrl::parse(&enc.url);
    // A live encode never ends, so read the status line and the first bytes off a raw socket.
    let first = first_bytes(c.origin(), &start.path);
    eprintln!("encode first bytes: {:?}", first.as_ref().map(|(s, n)| (s.as_str(), n)));
    assert!(first.is_some_and(|(s, n)| s.contains(" 200 ") && n > 0));
    assert!(c.transcode_stop("live-test-encode"));

    let pq = c.create_play_queue(&rk, true).expect("queue");
    assert_eq!(pq.items.len(), 1, "a movie's queue is itself");

    assert!(c.scrobble(&rk));
    assert!(c.metadata(&rk).unwrap().view_count > 0);
    assert!(c.unscrobble(&rk));
    assert_eq!(c.metadata(&rk).unwrap().view_count, 0);
    let _ = ids::guid_of_key(&rk).expect("interned");
    if std::env::var("NJ_STOCK_FIXTURE").as_deref() == Ok("1") {
        // Hide is local. Only the isolated stock fixture supplies a disposable data root.
        super::store::remember(l.stored.clone());
        assert!(c.remove_from_continue_watching(&rk));
        assert_eq!(super::store::deck_hidden(&l.stored.server, &l.stored.user_id).len(), 1);
        super::store::forget_user(&l.stored.server, &l.stored.user_id);
    }
}

#[test]
#[ignore]
fn live_stock_original_media_info() {
    if std::env::var("NJ_STOCK_FIXTURE").as_deref() != Ok("1") { return; }
    let _guard = nj_base::testlock::serial();
    let l = need_live!();
    let c = &l.client;
    let j = c.jf().expect("stock viewer");
    let server = crate::catalog::register_pinned_with_client_id("", c.origin(), &j.token(), None, CLIENT_ID, Default::default());
    assert!(crate::catalog::set_current(server));
    super::store::remember(l.stored.clone());
    let binding = super::music::binding(server).expect("stock viewer binding");
    let library = first_section(c, "movie").expect("stock movies");
    let page = j.section_page(&SectionQuery { section_key: library, sort: "titleSort", filters: &[],
        start: 0, size: 2, include_meta: false }).expect("stock movies");
    assert_eq!(page.items.len(), 2);
    let key = ids::rating_key(&page.items[0].id);
    let info = super::media_info::read(server, binding, &key).expect("stock original source information");
    assert_eq!(info.sources.len(), 1);
    let source = &info.sources[0];
    assert!(source.fields.iter().any(|field| field.label == super::media_info::Label::Container
        && matches!(&field.value, super::media_info::Value::Text(value) if value == "mp4")));
    assert_eq!(source.streams.iter().filter(|stream| stream.kind == "Video").count(), 1);
    assert_eq!(source.streams.iter().filter(|stream| stream.kind == "Audio").count(), 2);
    assert!(super::media_info::read(server, (binding.0, binding.1.wrapping_add(1)), &key).is_none());
    super::store::forget_user(&l.stored.server, &l.stored.user_id);
}

#[test]
#[ignore]
fn live_stock_account_home_library_visibility() {
    if std::env::var("NJ_STOCK_FIXTURE").as_deref() != Ok("1") { return; }
    let _guard = nj_base::testlock::serial();
    let l = need_live!();
    let c = &l.client;
    let j = c.jf().expect("stock viewer");
    let server = crate::catalog::register_pinned_with_client_id("", c.origin(), &j.token(), None, CLIENT_ID, Default::default());
    assert!(crate::catalog::set_current(server));
    super::store::remember(l.stored.clone());
    let req = super::preferences::PreferenceRequest::capture().expect("stock viewer");
    let base = req.load_home().expect("stock Home account preferences");
    let music = base.home_libraries.iter().find(|library| library.name == "Fixture Music").expect("music view").id.clone();
    assert!(base.preferences.library_in_home(&music));
    let original: serde_json::Value = j.get("/Users/Me").expect("stock account");
    let hidden = req.save(&base, super::preferences::PreferenceUpdate {
        latest_library: Some((music.clone(), false)), ..Default::default()
    }).expect("stock library hidden");
    assert!(!hidden.preferences.library_in_home(&music));
    let raw: serde_json::Value = j.get("/Users/Me").expect("stock account after save");
    assert!(raw["Configuration"]["LatestItemsExcludes"].as_array().unwrap().iter()
        .any(|value| value.as_str().is_some_and(|id| ids::normalize(id) == ids::normalize(&music))));
    let restored = req.save(&hidden, super::preferences::PreferenceUpdate {
        latest_library: Some((music.clone(), true)), ..Default::default()
    }).expect("restore stock visibility");
    assert!(restored.preferences.library_in_home(&music));
    let raw: serde_json::Value = j.get("/Users/Me").expect("stock account after restore");
    assert_eq!(raw["Configuration"]["LatestItemsExcludes"], original["Configuration"]["LatestItemsExcludes"]);
    super::store::forget_user(&l.stored.server, &l.stored.user_id);
}

#[test]
#[ignore]
fn live_stock_library_order_and_folder_grouping() {
    if std::env::var("NJ_STOCK_FIXTURE").as_deref() != Ok("1") { return; }
    let _guard = nj_base::testlock::serial();
    let l = need_live!();
    let c = &l.client;
    let j = c.jf().expect("stock viewer");
    let server = crate::catalog::register_pinned_with_client_id("", c.origin(), &j.token(), None, CLIENT_ID, Default::default());
    assert!(crate::catalog::set_current(server));
    super::store::remember(l.stored.clone());
    let req = super::preferences::PreferenceRequest::capture().expect("stock viewer");
    let base = req.load_home().expect("stock order and grouping options");
    assert!(base.home_libraries.len() >= 2);
    let first = base.home_libraries[0].id.clone();
    let second = base.home_libraries[1].id.clone();
    let original: serde_json::Value = j.get("/Users/Me").expect("stock account");
    let original_config = original["Configuration"].clone();
    let moved = req.save(&base, super::preferences::PreferenceUpdate {
        move_library: Some((first.clone(), true)), ..Default::default()
    }).expect("stock library move");
    assert_eq!(moved.home_libraries[0].id, second);
    let refreshed = req.load_home().expect("server reordered views");
    assert_eq!(refreshed.home_libraries[0].id, second);
    assert_eq!(refreshed.home_libraries[1].id, first);
    let group = refreshed.grouping_options.first().expect("stock group folder").id.clone();
    let grouped = req.save(&refreshed, super::preferences::PreferenceUpdate {
        group_folder: Some((group.clone(), true)), ..Default::default()
    }).expect("stock grouped folder");
    assert!(grouped.preferences.folder_grouped(&group));
    let actual: serde_json::Value = j.get("/Users/Me").expect("grouped account");
    assert!(actual["Configuration"]["GroupedFolders"].as_array().unwrap().iter()
        .any(|value| value.as_str().is_some_and(|id| ids::normalize(id) == ids::normalize(&group))));
    let path = format!("/Users/Configuration?userId={}", l.stored.user_id);
    let body = serde_json::to_vec(&original_config).unwrap();
    assert!(j.reply(&path, crate::http::Method::Post, Some(&body)).is_some_and(|reply| (200..300).contains(&reply.status)));
    super::store::forget_user(&l.stored.server, &l.stored.user_id);
}

#[test]
#[ignore]
fn live_stock_home_played_and_library_exclusions() {
    if std::env::var("NJ_STOCK_FIXTURE").as_deref() != Ok("1") { return; }
    let _guard = nj_base::testlock::serial();
    let l = need_live!();
    let c = &l.client;
    let j = c.jf().expect("stock viewer");
    let server = crate::catalog::register_pinned_with_client_id("", c.origin(), &j.token(), None, CLIENT_ID, Default::default());
    assert!(crate::catalog::set_current(server));
    super::store::remember(l.stored.clone());
    let original: serde_json::Value = j.get("/Users/Me").expect("stock account config");
    let original_config = original["Configuration"].clone();
    let request = super::preferences::PreferenceRequest::capture().expect("stock preference request");
    let base = request.load().expect("stock account preferences");
    let movie_library = first_section(c, "movie").expect("stock movies");
    let movies = j.section_page(&SectionQuery { section_key: movie_library, sort: "titleSort", filters: &[], start: 0, size: 2, include_meta: false }).expect("stock movies");
    let movie = &movies.items[0];
    let key = ids::rating_key(&movie.id);
    let previously_played = movie.user_data.as_ref().is_some_and(|data| data.played);
    assert!(j.scrobble(&key));
    let hidden = request.save(&base, super::preferences::PreferenceUpdate { hide_played_in_latest: Some(true), ..Default::default() }).expect("hide played from stock Home");
    let has_movie = || j.home_shelves(12).expect("stock Home").shelves.into_iter().any(|entry| matches!(entry,
        super::JfHomeShelf::Items(shelf) if shelf.identifier.contains("movies.recent") && shelf.items.iter().any(|item| item.id == movie.id)));
    assert!(!has_movie());
    request.save(&hidden, super::preferences::PreferenceUpdate { hide_played_in_latest: Some(false), ..Default::default() }).expect("include played on stock Home");
    assert!(has_movie());
    if !previously_played { assert!(j.unscrobble(&key)); }
    let music_lib = j.home_shelves(12).expect("stock music Home").shelves.into_iter().find_map(|shelf| match shelf {
        super::JfHomeShelf::Items(shelf) if shelf.identifier == super::HOME_MUSIC_RECENT => super::ids::guid_of(shelf.section),
        _ => None,
    }).expect("stock music library GUID");
    let mut excluded = original_config.clone();
    excluded["LatestItemsExcludes"] = serde_json::json!([music_lib]);
    let path = format!("/Users/Configuration?userId={}", l.stored.user_id);
    let set = |configuration: &serde_json::Value| j.reply(&path, crate::http::Method::Post, Some(&serde_json::to_vec(configuration).unwrap())).is_some_and(|reply| reply.ok());
    assert!(set(&excluded));
    assert!(!j.home_shelves(12).expect("stock excluded Home").shelves.iter().any(|entry| entry.identifier() == super::HOME_MUSIC_RECENT));
    assert!(set(&original_config));
}

#[test]
#[ignore]
fn live_stock_fixture_music_and_series() {
    if std::env::var("NJ_STOCK_FIXTURE").as_deref() != Ok("1") {
        return;
    }
    use super::music::{self, AlbumFacet, AlbumFacets, AlbumFilter, AlbumInitial, AlbumQuery, AlbumSort, Category, Listing, SearchKind, SuggestionShelf};
    let _guard = nj_base::testlock::serial();
    let l = need_live!();
    let c = &l.client;
    let shows = first_section(c, "show").expect("series library");
    let j = c.jf().expect("signed-in Jellyfin client");
    let page = j.section_page(&SectionQuery {
        section_key: shows, sort: "titleSort", filters: &[], start: 0, size: 5, include_meta: false,
    }).expect("series page");
    assert_eq!(page.total, 1);
    let details = c.metadata(&ids::rating_key(&page.items[0].id)).expect("series details");
    let seasons = c.children(&details.rating_key).expect("series seasons");
    assert_eq!(seasons.metadata.len(), 1);
    let episodes = c.children(&seasons.metadata[0].rating_key).expect("season episodes");
    assert_eq!(episodes.metadata.len(), 1);
    assert_eq!(episodes.metadata[0].kind, "episode");
    assert_eq!(c.all_leaves(&details.rating_key).expect("series episodes").metadata.len(), 1);

    let server = crate::catalog::register_pinned_with_client_id(
        "", c.origin(), &j.token(), None, CLIENT_ID, Default::default(),
    );
    assert!(crate::catalog::set_current(server));

    super::store::remember(l.stored.clone());
    let binding = music::binding(server).expect("installed music binding");
    let session = music::Session::capture(server, binding).expect("installed music session");
    let books: super::models::QueryResult<super::models::BaseItemDto> = j.get(&super::api::Q::new("/Items")
        .s("IncludeItemTypes", "AudioBook").s("userId", &l.stored.user_id).b("Recursive", true).build())
        .expect("stock resumable audiobook");
    assert_eq!(books.items.len(), 1);
    let book = &books.items[0];
    let key = ids::rating_key(&book.id);
    let mut resume_report = super::models::PlaybackReport {
        item_id: book.id.clone(), media_source_id: book.id.clone(),
        play_session_id: "9dbe9042269f4452bcd1f97e05f56923".into(), play_method: "DirectPlay".into(),
        ..Default::default()
    };
    use super::music::PlaybackEvent as AudioEvent;
    assert!(session.report_playback(AudioEvent::Started, &resume_report));
    resume_report.position_ticks = 360 * 10_000_000;
    assert!(session.report_playback(AudioEvent::Progress, &resume_report));
    assert!(session.report_playback(AudioEvent::Stopped, &resume_report));
    let audio = j.continue_listening_items(12).expect("stock Continue Listening");
    let resumed = audio.iter().find(|item| item.id == book.id).expect("resumable audiobook on Home");
    assert_eq!(resumed.user_data.as_ref().unwrap().playback_position_ticks, resume_report.position_ticks);
    let home_audio = j.home_shelves(12).expect("stock audio Home shelf");
    assert!(home_audio.shelves.iter().any(|entry| matches!(entry,
        super::JfHomeShelf::Items(shelf) if shelf.identifier == super::HOME_AUDIO_RESUME
            && shelf.items.iter().any(|item| item.id == book.id))));
    assert!(j.unscrobble(&key), "clear disposable audiobook progress");
    let home = j.home_shelves(12).expect("stock Home shelves");
    let latest_music = home.shelves.iter().find_map(|shelf| match shelf {
        super::JfHomeShelf::Items(shelf) if shelf.identifier == super::HOME_MUSIC_RECENT => Some(shelf),
        _ => None,
    }).expect("stock Home recently added music");
    assert_eq!(latest_music.items.len(), 1);
    assert_eq!(latest_music.items[0].kind, "MusicAlbum");
    assert!(music::Row::from_item(latest_music.items[0].clone(), 0).is_some());
    use super::global_search::{self, Kind};
    let scope = global_search::Scope { sid: server, binding };
    let suggestions = global_search::fetch(&scope, "").expect("stock global search suggestions");
    assert_eq!(suggestions.suggestions.len(), 4);
    let search = global_search::fetch(&scope, "Fixture").expect("stock global search");
    assert!(!search.partial);
    let counts: Vec<_> = search.shelves.iter().map(|(kind, hits)| (*kind, hits.len())).collect();
    assert_eq!(counts, vec![(Kind::Movie, 2), (Kind::Series, 1), (Kind::Episode, 1),
        (Kind::Playlist, 1), (Kind::Artist, 1), (Kind::Album, 1), (Kind::Song, 63)]);
    assert!(search.shelves.last().unwrap().1.iter().all(|hit| hit.audio.is_some()));
    assert!(global_search::fetch(&scope, "an absent fixture title").expect("empty stock search").shelves.is_empty());
    let wrong = global_search::Scope { sid: server, binding: (binding.0, binding.1.wrapping_add(1)) };
    assert!(global_search::fetch(&wrong, "Fixture").is_none());
    let libraries = session.read(Listing::Libraries, 0).expect("music libraries");
    assert_eq!(libraries.rows.len(), 1);
    let library = libraries.rows[0].id;
    // The viewer's private playlist is listed on the Playlists tab. The stock server
    // keeps it outside this music library, so the scoped search cannot return it.
    for (kind, expected) in [(SearchKind::Playlists, 0), (SearchKind::Artists, 1),
        (SearchKind::Albums, 1), (SearchKind::Songs, 60)] {
        let result = session.search(library, kind, 0, "Fixture").expect("stock scoped music search");
        assert_eq!(result.rows.len(), expected, "{kind:?}");
        assert!(result.rows.iter().all(|hit| hit.row.name.starts_with("Fixture")));
        if kind == SearchKind::Albums {
            assert!(result.rows[0].aspect.is_some_and(|aspect| aspect < 0.8),
                "album search should request the fixture's portrait cover aspect");
        }
        assert!(session.search(library, kind, 0, "an absent fixture title")
            .expect("stock empty music search").rows.is_empty());
    }
    let remaining_matches = session.search(library, SearchKind::Songs, 60, "Fixture")
        .expect("stock scoped song search second page");
    assert_eq!(remaining_matches.rows.len(), 3);
    assert_eq!(remaining_matches.next, None);
    for (category, count) in [(Category::Albums, 1), (Category::Artists, 1),
        (Category::AlbumArtists, 1), (Category::Tracks, 60), (Category::Genres, 1)] {
        let rows = session.read(Listing::Category { library, category }, 0)
            .unwrap_or_else(|| panic!("read {category:?} from the official server")).rows;
        assert_eq!(rows.len(), count, "{category:?}");
    }
    for category in [Category::Artists, Category::AlbumArtists] {
        let listing = Listing::Category { library, category };
        let query = AlbumQuery { initial: Some(AlbumInitial::Letter('F')), favorites: true, ..Default::default() };
        let page = session.browse(listing, 0, query).expect("stock artist initial and favorites");
        assert_eq!(page.total, 1, "{category:?}");
        assert_eq!(page.rows[0].name, "Fixture Artist");
        let query = AlbumQuery { initial: Some(AlbumInitial::BeforeA), ..Default::default() };
        let page = session.browse(listing, 0, query).expect("stock artist before A");
        assert!(page.rows.is_empty() && page.total == 0, "{category:?}");
        let query = AlbumQuery { initial: Some(AlbumInitial::Letter('Z')), ..Default::default() };
        assert!(session.browse(listing, 0, query).expect("stock absent artist initial").rows.is_empty());
        let facets = session.category_facets(library, category).expect("stock artist dynamic filters");
        assert!(facets.contains(AlbumFacet::Genre, "Instrumental"));
    }
    let albums = session.read(Listing::Category { library, category: Category::Albums }, 0).unwrap();
    let album = &albums.rows[0];
    let listing = Listing::Category { library, category: Category::Albums };
    for sort in [AlbumSort::Name, AlbumSort::Artist, AlbumSort::CommunityRating,
        AlbumSort::CriticRating, AlbumSort::Added, AlbumSort::Released] {
        let query = AlbumQuery { sort, descending: true, favorites: true, initial: Some(AlbumInitial::Letter('F')),
            ..Default::default() };
        let page = session.browse(listing, 0, query).unwrap_or_else(|| panic!("album query: {sort:?}"));
        assert_eq!(page.rows.iter().map(|row| row.id).collect::<Vec<_>>(), [album.id], "{sort:?}");
    }
    let available = session.category_facets(library, Category::Albums).expect("stock Jellyfin music album filters");
    assert!(available.contains(AlbumFacet::Genre, "Instrumental"));
    let mut facets = AlbumFacets::default();
    facets.toggle(AlbumFacet::Genre, "Instrumental");
    let query = AlbumQuery { facets: facets.clone(), ..Default::default() };
    let matches = session.browse(listing, 0, query).expect("stock album genre query");
    assert_eq!(matches.rows.iter().map(|row| row.id).collect::<Vec<_>>(), [album.id]);
    facets.toggle(AlbumFacet::Genre, "Instrumental");
    facets.toggle(AlbumFacet::Genre, "Unlisted fixture genre");
    let no_matches = AlbumQuery { facets, ..Default::default() };
    assert!(session.browse(listing, 0, no_matches).expect("nonmatching genre").rows.is_empty());
    let before_a = AlbumQuery { initial: Some(AlbumInitial::BeforeA), ..Default::default() };
    assert!(session.browse(listing, 0, before_a).expect("albums before A").rows.is_empty());
    let art = c.image_transcode_path(&album.artwork, 300, 300, false);
    assert!(art.starts_with("/Items/") && art.contains("/Images/Primary"));
    assert!(c.fetch_built(&art).is_some_and(|bytes| bytes.len() > 1000));
    for (category, filter) in [
        (Category::Artists, AlbumFilter::Artist as fn(i64) -> AlbumFilter),
        (Category::AlbumArtists, AlbumFilter::AlbumArtist),
        (Category::Genres, AlbumFilter::Genre),
    ] {
        let rows = session.read(Listing::Category { library, category }, 0).unwrap().rows;
        let filtered = session.read(Listing::Albums { library, filter: filter(rows[0].id) }, 0)
            .expect("filtered music albums");
        assert_eq!(filtered.rows.iter().map(|row| row.id).collect::<Vec<_>>(), [album.id], "{category:?}");
    }
    let playlists = session.read(Listing::Category { library, category: Category::Playlists }, 0)
        .expect("audio playlists");
    assert_eq!(playlists.rows.len(), 1);
    let entries = session.read(Listing::PlaylistTracks(playlists.rows[0].id), 0).expect("playlist membership");
    assert_eq!(entries.rows.iter().map(|row| row.track).collect::<Vec<_>>(), [Some(2), Some(1)]);
    let playlist_listing = Listing::PlaylistTracks(playlists.rows[0].id);
    let response = session.browse_with_parent(playlist_listing, 0, AlbumQuery::default(), true)
        .expect("playlist page and parent metadata");
    let detail = response.detail.expect("stock parent playlist metadata");
    assert_eq!(detail.row.id, playlists.rows[0].id);
    assert_eq!(detail.row.name, "Fixture Playlist");
    assert!(detail.favorite);
    assert!(detail.can_edit, "the disposable viewer owns the playlist");
    let (queue, cursor) = session.complete_listing(playlist_listing, || false).expect("complete audio playlist");
    assert_eq!(queue, entries.rows);
    assert_eq!(cursor, 0);
    let private = super::playlists::Session::capture_audio(server, binding).unwrap()
        .execute_audio(super::playlists::Request::Create { name: "Context deletion fixture".into(), item: Some(entries.rows[0].id.to_string()) })
        .expect("private stock playlist creation");
    let super::playlists::Reply::Created(private) = private else { panic!("expected private playlist") };
    let private_id = ids::intern(&private.id);
    let editable = super::playlists::Session::capture_audio(server, binding).unwrap().audio_access(private_id)
        .expect("private stock playlist rights");
    assert!(editable.can_edit && editable.can_delete);
    assert_eq!(super::playlists::Session::capture_audio(server, binding).unwrap()
        .execute_audio(super::playlists::Request::Delete { playlist: private.id.clone() }).unwrap(), super::playlists::Reply::Saved);
    assert!(j.get::<super::models::BaseItemDto>(&format!("/Items/{}?userId={}",private.id,l.stored.user_id)).is_none());
    use super::favorites::MusicGroup;
    let artists = session.read(Listing::Favorites(MusicGroup::Artists), 0).expect("favorite artists");
    let albums = session.read(Listing::ArtistAlbums(artists.rows[0].id), 0).expect("unscoped artist albums");
    assert_eq!(albums.rows.iter().map(|row| row.id).collect::<Vec<_>>(), [album.id]);
    let artist_id = artists.rows[0].id;
    let artist_detail = session.browse_with_parent(Listing::ArtistAlbums(artist_id), 0, AlbumQuery::default(), true)
        .expect("artist albums and parent metadata").detail.expect("artist parent");
    assert_eq!(artist_detail.row.name, "Fixture Artist");
    let (artist_tracks, cursor) = session.complete_listing(Listing::ArtistTracks {
        artist: artist_id, library: Some(library), album_artist: false,
    }, || false).expect("complete artist queue");
    assert_eq!(artist_tracks.len(), 63);
    assert_eq!(cursor, 0);
    let albums = session.read(Listing::Favorites(MusicGroup::Albums), 0).expect("favorite albums");
    assert_eq!(albums.rows.iter().map(|row| row.id).collect::<Vec<_>>(), [album.id]);
    let lists = session.read(Listing::Favorites(MusicGroup::Playlists), 0).expect("favorite audio playlists");
    assert_eq!(lists.rows.iter().map(|row| row.id).collect::<Vec<_>>(), [playlists.rows[0].id]);
    let favorite_songs = Listing::Favorites(MusicGroup::Songs);
    let songs = session.read(favorite_songs, 0).expect("favorite songs");
    assert_eq!(songs.rows.iter().map(|row| row.track).collect::<Vec<_>>(), [Some(1), Some(3)]);
    let (queue, cursor) = session.queue(favorite_songs, &songs.rows[1], || false).expect("favorite queue");
    assert_eq!(queue, songs.rows);
    assert_eq!(cursor, 1);
    let mix = session.instant_mix(songs.rows[0].id).expect("official Jellyfin Instant Mix");
    assert!(mix.iter().any(|row| row.track == Some(2)), "the mix includes songs outside Favorites");
    assert!(mix.iter().all(|row| row.album == album.name));
    let song_listing = Listing::Category { library, category: Category::Tracks };
    let song_facets = session.category_facets(library, Category::Tracks).expect("stock song filters");
    assert!(song_facets.contains(AlbumFacet::Genre, "Instrumental"));
    for sort in AlbumSort::SONGS {
        let query = AlbumQuery { sort, ..Default::default() };
        let page = session.browse(song_listing, 0, query).unwrap_or_else(|| panic!("song query: {sort:?}"));
        assert_eq!(page.total, 63, "{sort:?}");
    }
    let mut facets = AlbumFacets::default();
    facets.toggle(AlbumFacet::Genre, "Instrumental");
    let query = AlbumQuery { sort: AlbumSort::SongName, descending: true, facets, ..Default::default() };
    let ordered = session.browse(song_listing, 0, query.clone()).expect("stock descending songs");
    assert_eq!(ordered.rows[0].track, Some(63));
    let (song_queue, index) = session.queue_with_options(song_listing, &ordered.rows[1], query, || false)
        .expect("stock filtered song queue");
    assert_eq!(song_queue.iter().map(|row| row.track).collect::<Vec<_>>(), (1..=63).rev().map(Some).collect::<Vec<_>>());
    assert_eq!(index, 1);
    let random_query = AlbumQuery { sort: AlbumSort::SongRandom, random_seed: 5317, ..Default::default() };
    let random = session.browse(song_listing, 0, random_query.clone()).expect("stock random song order");
    assert_eq!(random.rows.len(), 63);
    assert_eq!(random.next, None);
    let (random_queue, selected) = session.queue_with_options(song_listing, &random.rows[7], random_query, || false)
        .expect("stock random queue");
    assert_eq!(random_queue, random.rows);
    assert_eq!(selected, 7);
    let (whole_library, index) = session.complete_listing(song_listing, || false).expect("stock whole library queue input");
    assert_eq!(whole_library.len(), 63);
    assert_eq!(index, 0);
    let listing = Listing::AlbumTracks(album.id);
    let (album_queue, first_index) = session.complete_listing(listing, || false).expect("stock full album queue");
    assert_eq!(album_queue.len(), 63);
    assert_eq!(first_index, 0);
    assert_eq!(album_queue.iter().map(|row| row.track).collect::<Vec<_>>(), (1..=63).map(Some).collect::<Vec<_>>());
    let response = session.browse_with_parent(listing, 0, AlbumQuery::default(), true)
        .expect("first album page and parent metadata");
    let detail = response.detail.expect("stock parent album metadata");
    assert_eq!(detail.row.id, album.id);
    assert_eq!(detail.row.name, "Fixture Album");
    assert_eq!(detail.row.artist, "Fixture Artist");
    assert!(detail.genres.iter().any(|genre| genre == "Instrumental"));
    assert!(detail.aspect.is_some());
    let first = response.page;
    assert_eq!(first.rows.len(), 60);
    assert_eq!(first.next, Some(60));
    let remaining = session.read(listing, 60).expect("second album page");
    assert_eq!(remaining.rows.iter().map(|row| row.track).collect::<Vec<_>>(), [Some(61), Some(62), Some(63)]);
    assert_eq!(remaining.next, None);
    let tracks = first.rows;
    let (queue, cursor) = session.queue(listing, &tracks[1], || false).expect("paged playback queue");
    assert_eq!(queue.iter().map(|row| row.track).collect::<Vec<_>>(), (1..=63).map(Some).collect::<Vec<_>>());
    assert_eq!(cursor, 1);
    let (suffix, first) = session.queue_suffix(listing, &tracks[1], AlbumQuery::default(), || false)
        .expect("stock album suffix from the second occurrence");
    assert_eq!(first, 0);
    assert_eq!(suffix, queue[1..]);
    assert_eq!(session.album_of_song(tracks[1].id), Some((album.id, "Fixture Album".into())));
    let descending = AlbumQuery { sort: AlbumSort::SongName, descending: true, ..Default::default() };
    let (suffix, first) = session.queue_suffix(song_listing, &ordered.rows[1], descending, || false)
        .expect("stock song library suffix from a captured descending listing");
    assert_eq!(first, 0);
    assert_eq!(suffix.iter().map(|row| row.track).collect::<Vec<_>>(), (1..=62).rev().map(Some).collect::<Vec<_>>());
    let added = session.suggestions(library, SuggestionShelf::Added).expect("recently added music");
    assert!(added.iter().any(|item| item.album && item.row.id == album.id));
    let played_key = ids::rating_key(&ids::guid_of(tracks[0].id).expect("fixture track GUID"));
    let played_id = ids::guid_of(tracks[0].id).expect("fixture track GUID");
    let mut report = super::models::PlaybackReport {
        item_id: played_id.clone(), media_source_id: played_id,
        play_session_id: "7b64c137ae4641c1860ba0782240a1aaa".into(),
        play_method: "DirectPlay".into(), playback_start_time_ticks: Some(super::ticks::now_utc()),
        ..Default::default()
    };
    use super::music::PlaybackEvent;
    assert!(session.report_playback(PlaybackEvent::Started, &report));
    report.position_ticks = super::ticks::from_ms(tracks[0].duration_ms / 2);
    assert!(session.report_playback(PlaybackEvent::Progress, &report));
    report.position_ticks = super::ticks::from_ms(tracks[0].duration_ms);
    assert!(session.report_playback(PlaybackEvent::Stopped, &report));
    let history = [SuggestionShelf::Recent, SuggestionShelf::Frequent].map(|shelf| session.suggestions(library, shelf));
    assert!(j.unscrobble(&played_key), "clear disposable fixture playback history");
    for items in history {
        assert!(items.expect("played music suggestions").iter().any(|item|
            !item.album && item.row.id == tracks[0].id));
    }
    let album_root = std::path::PathBuf::from(
        std::env::var_os("NJ_STOCK_FIXTURE_ALBUM").expect("generated FLAC originals"),
    );
    for index in 0..2 {
        let track = &tracks[index];
        assert_eq!(track.track, Some(index as i64 + 1));
        let fixture = std::fs::read(album_root.join(format!("{:02} Fixture Song.flac", index + 1)))
            .expect("read fixture from disk");
        assert!(fixture.starts_with(b"fLaC"));
        let source = music::original_audio(server, binding, track.id).expect("original music stream");
        let bytes = crate::http::request_bulk(
            c.origin(), &source.path, crate::http::Method::Get, &[],
            None,
        ).expect("read complete original FLAC");
        assert_eq!(bytes.status, 200);
        assert!(bytes.body == fixture, "track {} original bytes differ", index + 1);
        let range = crate::http::request_bulk(
            c.origin(), &source.path, crate::http::Method::Get, &["Range: bytes=32768-33791"],
            None,
        ).expect("read original FLAC seek range");
        assert_eq!(range.status, 206);
        assert!(range.body == fixture[32768..33792], "track {} range bytes differ", index + 1);
    }
    eprintln!("Verified native series and music catalog, queue order and byte-identical original FLAC delivery.");
}

#[test]
#[ignore]
fn live_detail_stream_defaults_match_playback_info() {
    if std::env::var_os("NJ_STOCK_FIXTURE").is_none() { return; }
    let l = need_live!();
    let client = &l.client;
    let movies = first_section(client, "movie").expect("fixture movie library");
    let jellyfin = client.jf().expect("Jellyfin seat");
    let query = SectionQuery { section_key: movies, sort: "titleSort", filters: &[], start: 0, size: 2, include_meta: false };
    let page = jellyfin.section_page(&query).expect("movies");
    let mut verified = 0;
    for row in page.items {
        let key = ids::rating_key(&row.id);
        let mut item = jellyfin.metadata(&key).expect("fixture detail");
        jellyfin.detail_stream_defaults(&key, &mut item);
        for part in item.media.iter().flat_map(|media| &media.part) {
            assert_eq!(part.stream.iter().filter(|s| s.stream_type == 2 && s.selected != 0).count(), 1);
            assert!(part.stream.iter().filter(|s| s.stream_type == 3 && s.selected != 0).count() <= 1);
            verified += 1;
        }
    }
    assert!(verified > 0);
}

#[test]
#[ignore]
fn live_series_shuffle_contains_complete_account_bound_episode_scope() {
    if std::env::var_os("NJ_STOCK_FIXTURE").is_none() { return; }
    let _serial = nj_base::testlock::serial();
    let l = need_live!();
    let c = &l.client;
    let section = first_section(c, "show").expect("fixture series library");
    let j = c.jf().expect("Jellyfin seat");
    let page = j.section_page(&SectionQuery { section_key: section, sort: "titleSort", filters: &[], start: 0, size: 2, include_meta: false }).expect("series");
    let series = ids::rating_key(&page.items[0].id);
    let all = j.all_leaves(&series).expect("episodes");
    let seasons = j.children(&series).expect("seasons");
    let season = seasons.metadata[0].rating_key.clone();
    let seasonal = j.children(&season).expect("season episodes");
    let server = crate::catalog::register_pinned_with_client_id("", c.origin(), &j.token(), None, CLIENT_ID, Default::default());
    assert!(crate::catalog::set_current(server));
    super::store::remember(l.stored.clone());
    let binding = super::favorites::binding(server).expect("stock viewer");
    for (season, expected) in [(None, all), (Some(season), seasonal)] {
        let scope = super::video_queue::Scope { sid: server, series: series.clone(), season };
        let rows = super::video_queue::shuffled(&scope, binding, 42).expect("complete shuffled episode scope");
        let actual: std::collections::BTreeSet<_> = rows.iter().map(|row| row.rk.as_str()).collect();
        assert_eq!(actual, expected.metadata.iter().map(|row| row.rating_key.as_str()).collect());
        assert!(rows.iter().enumerate().all(|(i, row)| row.sid == server && row.item_id == i as i64 + 1 && row.resume_ms == 0));
        assert!(super::video_queue::shuffled(&scope, (binding.0, binding.1.wrapping_add(1)), 42).is_none());
    }
    super::store::forget_user(&l.stored.server, &l.stored.user_id);
}

#[test]
#[ignore]
fn live_syncplay_clock_queue_and_transport() {
    use super::syncplay::{CommandKind, Event, Seat};
    use std::time::{Duration, Instant};
    if std::env::var_os("NJ_STOCK_FIXTURE").is_none() { return; }
    let _serial = nj_base::testlock::serial();
    assert!(nj_net::net::global_init(), "libcurl for the native WebSocket");
    let l = need_live!();
    let c = &l.client;
    let j = c.jf().expect("Jellyfin seat");
    let movies = first_section(c, "movie").expect("fixture movie library");
    let page = j.section_page(&SectionQuery { section_key: movies, sort: "titleSort", filters: &[], start: 0, size: 1, include_meta: false }).expect("fixture movie");
    let movie = page.items[0].id.clone();
    let server = crate::catalog::register_pinned_with_client_id("", c.origin(), &j.token(), None, CLIENT_ID, Default::default());
    assert!(crate::catalog::set_current(server));
    super::store::remember(l.stored.clone());
    let binding = super::favorites::binding(server).expect("binding");
    let seat = || Seat::capture(server, binding).expect("current seat");
    let mut connection = seat().open().expect("native WebSocket handshake");
    let group = connection.create("JellyNative contract fixture").expect("create group");
    assert!(seat().list().expect("group list").iter().any(|g| g.group_id == group.group_id));
    fn until(connection: &mut super::syncplay::Connection, pred: impl Fn(&Event) -> bool) -> Event {
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            if let Some(event) = connection.poll(Duration::from_millis(250)).expect("stock event") {
                if pred(&event) { return event; }
            }
        }
        panic!("stock SyncPlay event deadline");
    }
    until(&mut connection, |event| matches!(event, Event::Joined(g) if g.group_id == group.group_id));
    let clock = connection.sync_clock().expect("server time and native ping");
    assert!(clock.now_ms() > 0);
    connection.set_new_queue(&[movie.clone(), movie.clone()], 1, 0).expect("set repeated queue");
    let Event::Queue { queue, .. } = until(&mut connection, |event| matches!(event, Event::Queue { queue, .. } if queue.playlist.len() == 2)) else { unreachable!() };
    assert_eq!(queue.playlist[0].item_id, queue.playlist[1].item_id);
    assert_ne!(queue.playlist[0].playlist_item_id, queue.playlist[1].playlist_item_id);
    let current = queue.current().expect("current occurrence");
    assert_eq!(queue.playing_item_index, 1);
    connection.readiness(false, &current.playlist_item_id, 0, false).expect("ready current occurrence");
    until(&mut connection, |event| matches!(event, Event::Command(cmd) if cmd.command == CommandKind::Unpause));
    connection.transport(CommandKind::Pause, None).expect("group pause");
    until(&mut connection, |event| matches!(event, Event::Command(cmd) if cmd.command == CommandKind::Pause));
    connection.leave().expect("leave group");
    until(&mut connection, |event| matches!(event, Event::Left { group_id } if group_id == &group.group_id));
    assert!(!seat().list().expect("group list after leave").iter().any(|g| g.group_id == group.group_id));
    super::store::forget_user(&l.stored.server, &l.stored.user_id);
}


#[test]
#[ignore]
fn live_stock_video_library_tabs_and_account_binding() {
    use super::video_library::{Library, Query, Sort, Tab};
    if std::env::var_os("NJ_STOCK_FIXTURE").is_none() { return; }
    let _serial = nj_base::testlock::serial();
    let l = need_live!();
    let c = &l.client;
    let j = c.jf().expect("Jellyfin seat");
    let server = crate::catalog::register_pinned_with_client_id("", c.origin(), &j.token(), None, CLIENT_ID, Default::default());
    assert!(crate::catalog::set_current(server));
    super::store::remember(l.stored.clone());
    let binding = super::favorites::binding(server).expect("account binding");
    let movies = Library { sid: server, section: first_section(c, "movie").unwrap(), binding, name: "Fixture Movies".into(), series: false };
    let series = Library { sid: server, section: first_section(c, "show").unwrap(), binding, name: "Fixture Series".into(), series: true };
    let page = super::video_library::page(&movies, &Query::default(), 0).expect("movie grid");
    assert_eq!(page.total, 2);
    assert_eq!(page.rows.len(), 2);
    assert_eq!(page.rows[0].title, "Fixture Aurora");
    assert!(page.artwork.get(&page.rows[0].rating_key).is_some_and(|art| art.has_subtitles));
    assert!(!page.artwork.get(&page.rows[1].rating_key).is_some_and(|art| art.has_subtitles));
    let reversed = super::video_library::page(&movies, &Query { sort: Sort::Name, descending: true, ..Default::default() }, 0).expect("reversed");
    assert_eq!(reversed.rows[0].title, "Fixture Rapids");
    for (library, sorts, total) in [(&movies, &Sort::MOVIES[..], 2), (&series, &Sort::SERIES[..], 1)] {
        for &sort in sorts {
            let query = Query { sort, random_seed: 5317, ..Default::default() };
            let page = super::video_library::page(library, &query, 0).unwrap_or_else(|| panic!("stock sort {sort:?}"));
            assert_eq!(page.total, total);
            assert_eq!(page.rows.len(), total);
        }
    }
    let random_query = Query { sort: Sort::Random, random_seed: 5317, ..Default::default() };
    let random = super::video_library::page(&movies, &random_query, 0).expect("seeded video order");
    let queue = super::video_library::complete_queue(&movies, &random_query, None).expect("same seeded video queue");
    assert_eq!(random.rows.iter().map(|row| row.rating_key.as_str()).collect::<Vec<_>>(), queue.iter().map(|row| row.rk.as_str()).collect::<Vec<_>>());
    let opposite = super::video_library::page(&movies, &Query { descending: true, ..random_query }, 0).expect("reverse seeded order");
    assert_eq!(random.rows.iter().rev().map(|row| row.rating_key.as_str()).collect::<Vec<_>>(), opposite.rows.iter().map(|row| row.rating_key.as_str()).collect::<Vec<_>>());
    use super::video_library::{Facet, Filter};
    let movie_facets = super::video_library::filter_facets(&movies, Tab::Items).expect("video facets");
    assert!(movie_facets.contains(Facet::Genre, "Drama"));
    assert!(movie_facets.contains(Facet::Year, "2026"));
    let mut filtered_query = Query::default();
    filtered_query.filters.facets.toggle(Facet::Genre, "Drama");
    filtered_query.filters.facets.toggle(Facet::Year, "2026");
    let filtered_page = super::video_library::page(&movies, &filtered_query, 0).expect("combined genre and year filter");
    assert_eq!(filtered_page.rows.iter().map(|row| row.title.as_str()).collect::<Vec<_>>(), ["Fixture Aurora"]);
    let filtered_queue = super::video_library::complete_queue(&movies, &filtered_query, None).expect("filtered Play All");
    assert_eq!(filtered_queue.len(), 1);
    assert_eq!(filtered_queue[0].title, "Fixture Aurora");
    let mut resolution_query = Query::default();
    resolution_query.filters.toggle(Filter::Hd);
    resolution_query.filters.toggle(Filter::Sd);
    assert!(!resolution_query.filters.contains(Filter::Hd));
    assert!(resolution_query.filters.contains(Filter::Sd));
    assert_eq!(super::video_library::page(&movies, &resolution_query, 0).expect("SD filter").total, 2);
    for flag in [Filter::Played, Filter::Unplayed, Filter::Resumable, Filter::Favorite, Filter::Subtitles,
        Filter::Trailer, Filter::SpecialFeatures, Filter::ThemeSong, Filter::ThemeVideo, Filter::Bluray,
        Filter::Dvd, Filter::FourK, Filter::ThreeD] {
        let mut query = Query::default(); query.filters.toggle(flag);
        assert!(super::video_library::page(&movies, &query, 0).is_some(), "stock movie filter {flag:?}");
    }
    for flag in Filter::STATUS {
        let mut query = Query::default(); query.filters.toggle(flag);
        assert!(super::video_library::page(&series, &query, 0).is_some(), "stock series filter {flag:?}");
    }
    let genres = super::video_library::page(&movies, &Query { tab: Tab::Genres, ..Default::default() }, 0).expect("genre grid");
    let drama = genres.rows.iter().find(|row| row.title == "Drama").expect("fixture genre");
    let filtered = super::video_library::page(&movies, &Query { tab: Tab::Genres, facet: Some((Tab::Genres, drama.rating_key.clone())), ..Default::default() }, 0).expect("genre members");
    assert_eq!(filtered.rows.len(), 1);
    assert_eq!(filtered.rows[0].title, "Fixture Aurora");
    let episodes = super::video_library::page(&series, &Query { tab: Tab::Episodes, ..Default::default() }, 0).expect("episode tab");
    assert_eq!(episodes.rows.len(), 1);
    assert_eq!(episodes.rows[0].kind, "episode");
    let ordered = super::video_library::complete_queue(&movies, &Query::default(), None).expect("play all movies");
    let shuffled = super::video_library::complete_queue(&movies, &Query::default(), Some(42)).expect("shuffle movies");
    assert_eq!(ordered.len(), 2);
    assert_eq!(ordered[0].title, "Fixture Aurora");
    assert_eq!(ordered.iter().map(|row| &row.rk).collect::<std::collections::BTreeSet<_>>(), shuffled.iter().map(|row| &row.rk).collect());
    assert!(shuffled.iter().enumerate().all(|(index, row)| row.kind == "movie" && row.item_id == index as i64 + 1 && row.resume_ms == 0));
    let stale = Library { binding: (binding.0, binding.1.wrapping_add(1)), ..movies };
    assert!(super::video_library::page(&stale, &Query::default(), 0).is_none());
    assert!(super::video_library::filter_facets(&stale, Tab::Items).is_none());
    super::store::forget_user(&l.stored.server, &l.stored.user_id);
}
