use super::*;
use serde_json::json;

const USER: &str = "5c0fe2b1a8d84b0e9f3a6c7d8e9f0a1b";

fn request() -> PreferenceRequest {
    PreferenceRequest { server: "http://10.0.0.2:8096".into(), user_id: USER.into() }
}

fn me(config: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({ "Id": USER, "Name": "alex", "Configuration": config })).unwrap()
}

fn config() -> Value {
    json!({
        "AudioLanguagePreference": "eng",
        "PlayDefaultAudioTrack": true,
        "SubtitleLanguagePreference": "",
        "SubtitleMode": "Smart",
        "OrderedViews": ["a", "b"],
        "HidePlayedInLatest": false,
        "CastReceiverId": "F007D354",
    })
}

fn cultures_body() -> Vec<u8> {
    serde_json::to_vec(&json!([
        { "DisplayName": "English", "ThreeLetterISOLanguageName": "eng" },
        { "DisplayName": "French", "ThreeLetterISOLanguageName": "fre" },
        { "DisplayName": "Duplicate English", "ThreeLetterISOLanguageName": "eng" },
        { "DisplayName": "No code", "ThreeLetterISOLanguageName": null },
    ])).unwrap()
}

/// A fake server: answers by path, records every request.
struct Server {
    me: Answer,
    cultures: Answer,
    post: Answer,
    calls: Vec<(Method, String, Option<Value>)>,
}

impl Server {
    fn new(config: Value) -> Self {
        Self { me: Some((200, me(config))), cultures: Some((200, cultures_body())), post: Some((204, Vec::new())), calls: Vec::new() }
    }
    fn send(&mut self, method: Method, path: &str, body: Option<&[u8]>) -> Answer {
        self.calls.push((method, path.to_string(), body.map(|b| serde_json::from_slice(b).unwrap())));
        match (method, path) {
            (Method::Get, "/Users/Me") => self.me.clone(),
            (Method::Get, "/Localization/Cultures") => self.cultures.clone(),
            (Method::Post, _) => self.post.clone(),
            _ => None,
        }
    }
}

fn load(server: &mut Server) -> Result<PreferenceSnapshot, PreferenceError> {
    request().load_with(&mut |m, p, b| server.send(m, p, b))
}

fn save(server: &mut Server, base: &PreferenceSnapshot, update: PreferenceUpdate) -> Result<PreferenceSnapshot, PreferenceError> {
    request().save_with(base, update, &mut |m, p, b| server.send(m, p, b))
}

/// Issue #41: a Jellyfin sign-in has no plex.tv credential, so the Audio & Subtitles page could
/// never capture a request and showed an error on every load and every Retry.
#[test]
fn a_jellyfin_sign_in_can_capture_a_preference_request() {
    let _serial = nj_base::testlock::serial();
    let origin = crate::catalog::Origin::parse("http://10.0.0.2:8096").unwrap();
    let mut stored = super::super::store::Stored::new(&origin, &Default::default());
    stored.token = "jf-token".into();
    stored.user_id = USER.into();
    super::super::store::set_live(Some(stored));
    let captured = PreferenceRequest::capture();
    let current = captured.as_ref().is_some_and(PreferenceRequest::is_current);
    super::super::store::set_live(None);
    assert!(captured.is_some(), "a signed-in Jellyfin user must be able to load the page");
    assert!(current);
    assert!(PreferenceRequest::capture().is_none(), "nobody signed in: nothing to load");
}

#[test]
fn a_load_reads_the_four_fields_and_the_servers_languages() {
    let mut server = Server::new(config());
    let snapshot = load(&mut server).unwrap();
    let p = &snapshot.preferences;
    assert_eq!(p.audio_language.as_deref(), Some("eng"));
    assert!(p.play_default_audio_track);
    assert_eq!(p.subtitle_language, None, "an empty language is unset");
    assert_eq!(p.subtitle_mode, SubtitleMode::Smart);
    assert_eq!(*p.cultures, vec![
        Culture { code: "eng".into(), name: "English".into() },
        Culture { code: "fre".into(), name: "French".into() },
    ], "named, coded and de-duplicated, in the server's order");
    assert!(server.calls.iter().all(|(m, ..)| *m == Method::Get), "a load writes nothing");
}

#[test]
fn a_load_refuses_an_answer_about_another_user() {
    let mut server = Server::new(config());
    server.me = Some((200, serde_json::to_vec(&json!({ "Id": "someone-else", "Configuration": config() })).unwrap()));
    assert_eq!(load(&mut server).unwrap_err(), PreferenceError::Stale);
}

#[test]
fn failures_are_told_apart() {
    let mut server = Server::new(config());
    server.me = Some((401, Vec::new()));
    assert_eq!(load(&mut server).unwrap_err(), PreferenceError::Refused);
    server.me = None;
    assert_eq!(load(&mut server).unwrap_err(), PreferenceError::Unavailable);
    server.me = Some((500, Vec::new()));
    assert_eq!(load(&mut server).unwrap_err(), PreferenceError::Unavailable);
    server.me = Some((200, b"not json".to_vec()));
    assert_eq!(load(&mut server).unwrap_err(), PreferenceError::InvalidResponse);
    server.me = Some((200, me(config())));
    server.cultures = Some((200, b"{}".to_vec()));
    assert_eq!(load(&mut server).unwrap_err(), PreferenceError::InvalidResponse);
}

/// `POST /Users/Configuration` replaces the whole configuration: everything the page does not
/// edit must go back exactly as the server gave it.
#[test]
fn a_save_changes_only_the_field_asked_for_and_keeps_the_rest() {
    let mut server = Server::new(config());
    let base = load(&mut server).unwrap();
    server.calls.clear();
    let saved = save(&mut server, &base, PreferenceUpdate { subtitle_mode: Some(SubtitleMode::OnlyForced), ..Default::default() }).unwrap();
    assert_eq!(saved.preferences.subtitle_mode, SubtitleMode::OnlyForced);
    let (method, path, body) = server.calls.last().unwrap().clone();
    assert_eq!((method, path.as_str()), (Method::Post, format!("/Users/Configuration?userId={USER}").as_str()));
    let mut expected = config();
    expected["SubtitleMode"] = json!("OnlyForced");
    expected["SubtitleLanguagePreference"] = Value::Null;
    assert_eq!(body.unwrap(), expected);
}

#[test]
fn remembered_track_preferences_are_independent_signed_account_fields() {
    let mut supplied = config();
    supplied["RememberAudioSelections"] = json!(true);
    supplied["RememberSubtitleSelections"] = json!(false);
    let mut server = Server::new(supplied.clone());
    let base = load(&mut server).unwrap();
    assert!(base.preferences.remember_audio);
    assert!(!base.preferences.remember_subtitle);
    let saved = save(&mut server, &base, PreferenceUpdate {
        remember_subtitle: Some(true), ..Default::default()
    }).unwrap();
    assert!(saved.preferences.remember_audio && saved.preferences.remember_subtitle);
    let posted = server.calls.last().unwrap().2.clone().unwrap();
    supplied["RememberSubtitleSelections"] = json!(true);
    supplied["SubtitleLanguagePreference"] = Value::Null;
    assert_eq!(posted, supplied);
}

#[test]
fn next_episode_autoplay_is_a_signed_server_account_field() {
    let mut supplied = config();
    supplied["EnableNextEpisodeAutoPlay"] = json!(true);
    let mut server = Server::new(supplied.clone());
    let base = load(&mut server).unwrap();
    assert!(base.preferences.auto_next_episode);
    let saved = save(&mut server, &base, PreferenceUpdate {
        auto_next_episode: Some(false), ..Default::default()
    }).unwrap();
    assert!(!saved.preferences.auto_next_episode);
    supplied["EnableNextEpisodeAutoPlay"] = json!(false);
    supplied["SubtitleLanguagePreference"] = Value::Null;
    assert_eq!(server.calls.last().unwrap().2.clone().unwrap(), supplied);
}

#[test]
fn a_home_played_preference_updates_only_its_account_field() {
    let mut server = Server::new(config());
    let base = load(&mut server).unwrap();
    assert!(!base.preferences.hide_played_in_latest);
    let saved = save(&mut server, &base, PreferenceUpdate { hide_played_in_latest: Some(true), ..Default::default() }).unwrap();
    assert!(saved.preferences.hide_played_in_latest);
    let mut expected = config();
    expected["HidePlayedInLatest"] = json!(true);
    expected["SubtitleLanguagePreference"] = Value::Null;
    assert_eq!(server.calls.last().unwrap().2.as_ref(), Some(&expected));
}

#[test]
fn a_home_library_update_preserves_every_other_exclusion_and_rejects_unknown_views() {
    let music = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let movies = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let mut original = config();
    original["LatestItemsExcludes"] = json!([movies]);
    let mut server = Server::new(original.clone());
    let mut base = load(&mut server).unwrap();
    base.home_libraries = Arc::new(vec![HomeLibrary { id: music.into(), key: 1, name: "Music".into(), landing_kind: Some(super::super::home_preferences::LandingKind::Music), supports_latest: true, supports_media: false }]);
    assert!(base.preferences.library_in_home(music));
    let unknown = PreferenceUpdate { latest_library: Some((movies.into(), true)), ..Default::default() };
    assert!(matches!(save(&mut server, &base, unknown), Err(PreferenceError::InvalidPreference)));
    let saved = save(&mut server, &base, PreferenceUpdate { latest_library: Some((music.into(), false)), ..Default::default() }).unwrap();
    assert!(!saved.preferences.library_in_home(music));
    let mut expected = original;
    expected["LatestItemsExcludes"] = json!([movies, music]);
    expected["SubtitleLanguagePreference"] = Value::Null;
    assert_eq!(server.calls.last().unwrap().2.as_ref(), Some(&expected));
    assert_eq!(saved.home_libraries, base.home_libraries);
}

#[test]
fn my_media_visibility_uses_its_own_array_and_rejects_the_wrong_view_type() {
    let playlists = "cccccccccccccccccccccccccccccccc";
    let movies = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let mut original = config();
    original["LatestItemsExcludes"] = json!([movies]);
    let mut server = Server::new(original.clone());
    let mut base = load(&mut server).unwrap();
    base.home_libraries = Arc::new(vec![HomeLibrary {
        id: playlists.into(), key: 2, name: "Playlists".into(), landing_kind: None, supports_latest: false, supports_media: true,
    }]);
    let wrong = PreferenceUpdate { latest_library: Some((playlists.into(), false)), ..Default::default() };
    assert!(matches!(save(&mut server, &base, wrong), Err(PreferenceError::InvalidPreference)));
    let saved = save(&mut server, &base, PreferenceUpdate { media_library: Some((playlists.into(), false)), ..Default::default() }).unwrap();
    assert!(!saved.preferences.library_in_my_media(playlists));
    assert!(!saved.preferences.library_in_home(movies));
    let mut expected = original;
    expected["MyMediaExcludes"] = json!([playlists]);
    expected["SubtitleLanguagePreference"] = Value::Null;
    assert_eq!(server.calls.last().unwrap().2.as_ref(), Some(&expected));
}

#[test]
fn order_and_group_changes_keep_other_account_configuration() {
    let a = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let b = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let mut original = config();
    original["OrderedViews"] = json!([a,b,"previously-unavailable"]);
    let mut server = Server::new(original.clone());
    let mut base = load(&mut server).unwrap();
    base.home_libraries = Arc::new(vec![
        HomeLibrary { id:a.into(), key:1, name:"Movies".into(), landing_kind:None, supports_latest:true, supports_media:false },
        HomeLibrary { id:b.into(), key:2, name:"Series".into(), landing_kind:None, supports_latest:true, supports_media:false },
    ]);
    base.grouping_options = Arc::new(vec![GroupingOption { id:a.into(), name:"Movies".into() }]);
    let saved = save(&mut server, &base, PreferenceUpdate { move_library: Some((a.into(),true)), ..Default::default() }).unwrap();
    assert_eq!(saved.home_libraries[0].id, b);
    assert_eq!(saved.preferences.ordered_views, vec![b,a,"previously-unavailable"]);
    let mut expected = original.clone();
    expected["OrderedViews"] = json!([b,a,"previously-unavailable"]);
    expected["SubtitleLanguagePreference"] = Value::Null;
    assert_eq!(server.calls.last().unwrap().2.as_ref(), Some(&expected));
    let grouped = save(&mut server, &base, PreferenceUpdate { group_folder: Some((a.into(),true)), ..Default::default() }).unwrap();
    assert!(grouped.preferences.folder_grouped(a));
    expected = original;
    expected["GroupedFolders"] = json!([a]);
    expected["SubtitleLanguagePreference"] = Value::Null;
    assert_eq!(server.calls.last().unwrap().2.as_ref(), Some(&expected));
    let rejected = save(&mut server, &base, PreferenceUpdate { group_folder: Some((b.into(),true)), ..Default::default() });
    assert!(matches!(rejected, Err(PreferenceError::InvalidPreference)));
}

#[test]
fn a_home_draft_combines_updates_and_retry_does_not_repeat_the_server_write() {
    let a = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let b = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let mut original = config();
    original["OrderedViews"] = json!([a,b]);
    let mut server = Server::new(original);
    let mut base = load(&mut server).unwrap();
    base.home_libraries = Arc::new(vec![
        HomeLibrary { id:a.into(), key:1, name:"Movies".into(), landing_kind:None, supports_latest:true, supports_media:false },
        HomeLibrary { id:b.into(), key:2, name:"Series".into(), landing_kind:None, supports_latest:true, supports_media:false },
    ]);
    server.calls.clear();
    let request = request();
    let draft = request.preview_update(&base, PreferenceUpdate { hide_played_in_latest: Some(true), ..Default::default() }).unwrap();
    let draft = request.preview_update(&draft, PreferenceUpdate { latest_library: Some((b.into(),false)), ..Default::default() }).unwrap();
    let draft = request.preview_update(&draft, PreferenceUpdate { move_library: Some((a.into(),true)), ..Default::default() }).unwrap();
    assert!(server.calls.is_empty());
    assert!(!base.preferences.hide_played_in_latest && base.preferences.library_in_home(b));
    assert!(draft.preferences.hide_played_in_latest && !draft.preferences.library_in_home(b));
    let saved = request.save_prepared(&base, draft.clone(), true, &mut |m,p,b|server.send(m,p,b)).unwrap();
    assert!(saved.preferences.same_fields(&draft.preferences));
    assert_eq!(server.calls.iter().filter(|(method,..)| *method == Method::Post).count(),1);
    let body = server.calls.last().unwrap().2.clone().unwrap();
    assert_eq!(body["LatestItemsExcludes"], json!([b]));
    assert_eq!(body["OrderedViews"],json!([b,a]));
    assert_eq!(body["CastReceiverId"],json!("F007D354"));
    server.me=Some((200,me(body)));
    server.calls.clear();
    request.save_prepared(&base, draft, true, &mut |m,p,b|server.send(m,p,b)).unwrap();
    assert!(server.calls.iter().all(|(method,..)| *method==Method::Get));
}

#[test]
fn a_save_writes_and_clears_languages() {
    let mut server = Server::new(config());
    let base = load(&mut server).unwrap();
    let saved = save(&mut server, &base, PreferenceUpdate {
        audio_language: Some(String::new()), subtitle_language: Some("fre".into()), ..Default::default()
    }).unwrap();
    assert_eq!(saved.preferences.audio_language, None);
    assert_eq!(saved.preferences.subtitle_language.as_deref(), Some("fre"));
    let body = server.calls.last().unwrap().2.clone().unwrap();
    assert_eq!(body["AudioLanguagePreference"], Value::Null);
    assert_eq!(body["SubtitleLanguagePreference"], json!("fre"));
}

#[test]
fn a_save_refuses_to_overwrite_a_change_made_elsewhere() {
    let mut server = Server::new(config());
    let base = load(&mut server).unwrap();
    let mut changed = config();
    changed["AudioLanguagePreference"] = json!("ger");
    server.me = Some((200, me(changed)));
    server.calls.clear();
    let err = save(&mut server, &base, PreferenceUpdate { play_default_audio_track: Some(false), ..Default::default() }).unwrap_err();
    assert_eq!(err, PreferenceError::Stale);
    assert!(server.calls.iter().all(|(m, ..)| *m == Method::Get), "nothing was written");
}

#[test]
fn a_save_that_changes_nothing_sends_nothing() {
    let mut server = Server::new(config());
    let base = load(&mut server).unwrap();
    server.calls.clear();
    save(&mut server, &base, PreferenceUpdate { subtitle_mode: Some(SubtitleMode::Smart), ..Default::default() }).unwrap();
    assert!(server.calls.iter().all(|(m, ..)| *m == Method::Get));
}

#[test]
fn a_refused_write_is_reported() {
    let mut server = Server::new(config());
    let base = load(&mut server).unwrap();
    server.post = Some((403, Vec::new()));
    let err = save(&mut server, &base, PreferenceUpdate { play_default_audio_track: Some(false), ..Default::default() }).unwrap_err();
    assert_eq!(err, PreferenceError::Refused);
}

#[test]
fn a_language_that_is_not_a_code_is_refused_before_any_request() {
    let mut server = Server::new(config());
    let base = load(&mut server).unwrap();
    server.calls.clear();
    let err = save(&mut server, &base, PreferenceUpdate { audio_language: Some("e n\"g".into()), ..Default::default() }).unwrap_err();
    assert_eq!(err, PreferenceError::InvalidPreference);
    assert!(server.calls.is_empty());
}

#[test]
fn a_snapshot_from_another_sign_in_cannot_be_saved() {
    let mut server = Server::new(config());
    let (_, other) = PreferenceRequest::fixture_for_test("http://10.0.0.2:8096", "another-user", AudioPreferences::default());
    let err = save(&mut server, &other, PreferenceUpdate::default()).unwrap_err();
    assert_eq!(err, PreferenceError::Stale);
    assert!(server.calls.is_empty());
}

#[test]
fn subtitle_modes_round_trip_and_unknown_reads_as_default() {
    for mode in SubtitleMode::ALL {
        assert_eq!(SubtitleMode::parse(mode.as_str()), mode);
    }
    assert_eq!(SubtitleMode::parse("smart"), SubtitleMode::Smart);
    assert_eq!(SubtitleMode::parse("Sometimes"), SubtitleMode::Default);
}
