//! Jellyfin's remote subtitle provider API. A POST queues indexing and can return 204
//! even when a provider fails. Track refresh is scoped to the file the viewer chose.
use super::models::{BaseItemDto, MediaSourceInfo, MediaStream, UserDto};
use super::preferences::Culture;
use super::signed_in::{RequestError, SignedIn};
use crate::catalog::ServerId;
use crate::http::Method;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::sync::Arc;

/// A download belongs to one server, item, and file version.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Target {
    pub sid: ServerId,
    pub rk: String,
    pub part: String,
}

#[derive(Clone)]
pub(crate) struct Subject {
    pub target: Target,
    user: String,
    binding: (u32, u32),
    item: String,
    source: String,
    search_item: String,
}

/// A secondary text delivery captured from the active source, primary and signed viewer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SecondaryTarget {
    pub sid: crate::catalog::ServerId,
    pub binding: (u32, u32),
    pub rk: String,
    pub source: String,
    pub stream_id: i64,
    pub primary_stream_id: i64,
}

impl SecondaryTarget {
    pub(crate) fn path(&self) -> Option<String> {
        let item = super::ids::guid_of_key(&self.rk)?;
        let source = super::ids::normalize(&self.source);
        if self.stream_id <= 0 || self.primary_stream_id <= 0 || !guid(&item) || !guid(&source)
            || !self.source.chars().all(|c|c.is_ascii_hexdigit() || matches!(c,'-'|'{'|'}')) { return None; }
        Some(format!("/Videos/{item}/{source}/Subtitles/{}/0/Stream.srt", super::ids::stream_index(self.stream_id)))
    }
}

fn guid(value: &str) -> bool { value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) }

/// The secondary text file is fetched with the captured sign-in, never a later viewer's token.
/// Only the exact generated Jellyfin subtitle path is accepted by this read.
pub(crate) fn read_secondary(sid: crate::catalog::ServerId, binding: (u32, u32), path: &str) -> Option<Vec<u8>> {
    let parts: Vec<_> = path.split('/').collect();
    if !matches!(parts.as_slice(), ["", "Videos", item, source, "Subtitles", index, "0", "Stream.srt"]
        if guid(item) && guid(source) && index.parse::<u32>().is_ok()) { return None; }
    let seat = super::signed_in::SignedIn::capture(sid).ok()?;
    if seat.binding() != binding { return None; }
    let body = seat.send(crate::http::Method::Get, path, None).ok()?;
    (seat.is_current() && !body.is_empty() && body.len() <= crate::catalog::SIDECAR_MAX_BYTES).then_some(body)
}

#[cfg(test)]
impl Subject {
    pub(crate) fn fixture(target: Target) -> Self {
        Self {
            target,
            user: "viewer".into(),
            binding: (0, 0),
            item: "film".into(),
            source: "version".into(),
            search_item: "film".into(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Candidate {
    pub id: Option<String>,
    pub name: Option<String>,
    pub provider_name: Option<String>,
    pub format: Option<String>,
    #[serde(rename = "ThreeLetterISOLanguageName")]
    pub language: Option<String>,
    pub forced: Option<bool>,
    pub is_hash_match: Option<bool>,
    pub hearing_impaired: Option<bool>,
}

/// A subtitle row is identified by its source-local index and the exact sidecar path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LocalSubtitle {
    pub index: i64,
    pub title: String,
    pub path: Option<String>,
    pub external: bool,
}

impl LocalSubtitle {
    pub(crate) fn deletable(&self) -> bool {
        self.external && valid_index(self.index) && known(self.path.as_deref()).is_some()
    }
}

fn local_subtitles(source: &MediaSourceInfo) -> Vec<LocalSubtitle> {
    source.media_streams.iter().filter(|stream| stream.kind == "Subtitle" && valid_index(stream.index)).map(|stream| LocalSubtitle {
        index: stream.index,
        title: stream.display_title.clone().or_else(|| stream.title.clone()).or_else(|| stream.codec.clone()).unwrap_or_default(),
        path: stream.path.clone(),
        external: stream.is_external,
    }).collect()
}

#[derive(Clone)]
pub(crate) enum Action {
    Open(Target),
    AdminOpen(Target, (u32, u32)),
    AdminRead(Subject),
    AdminDelete(Subject, LocalSubtitle),
    Search(Subject, String),
    Download(Subject, String, Candidate),
    Refresh(Receipt),
}

impl Action {
    pub(crate) fn target(&self) -> &Target {
        match self {
            Self::Open(target) | Self::AdminOpen(target, _) => target,
            Self::Search(subject, _) | Self::Download(subject, _, _) | Self::AdminRead(subject) | Self::AdminDelete(subject, _) => &subject.target,
            Self::Refresh(receipt) => &receipt.subject.target,
        }
    }
}

pub(crate) enum Outcome {
    Opened {
        subject: Subject,
        languages: Vec<Culture>,
        preferred: Option<String>,
    },
    AdminOpened {
        subject: Subject,
        languages: Vec<Culture>,
        preferred: Option<String>,
        rows: Vec<LocalSubtitle>,
        media_path: String,
    },
    AdminRows(Vec<LocalSubtitle>),
    Results(Vec<Candidate>),
    /// The POST returned successfully. The final readback still arrives on this request.
    Indexing,
    Available {
        track_id: i64,
    },
    TracksChanged,
    Awaiting(Receipt),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Error {
    Refused,
    Unavailable,
    Changed,
    Busy,
}

impl Error {
    pub(crate) fn message(self) -> &'static str {
        use nj_platform::i18n::msg;
        match self {
            Self::Refused => msg::jellyfin_subtitles_refused(),
            Self::Unavailable => msg::jellyfin_subtitles_unavailable(),
            Self::Changed => msg::browse_preferences_stale(),
            Self::Busy => msg::jellyfin_subtitles_downloading(),
        }
    }
}

impl From<RequestError> for Error {
    fn from(error: RequestError) -> Self {
        match error {
            RequestError::Changed => Self::Changed,
            RequestError::Refused => Self::Refused,
            RequestError::Unavailable => Self::Unavailable,
        }
    }
}

pub(crate) struct Session(SignedIn);

impl Session {
    pub(crate) fn capture(target: &Target) -> Result<Self, Error> {
        Ok(Self(SignedIn::capture(target.sid)?))
    }

    pub(crate) fn is_current(&self) -> bool {
        self.0.is_current()
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, Error> {
        serde_json::from_slice(&self.0.send(Method::Get, path, None)?)
            .map_err(|_| Error::Unavailable)
    }

    fn source(&self, item: &str, source: &str) -> Result<MediaSourceInfo, Error> {
        let detail: BaseItemDto = self.get(
            &super::api::Q::new(format!("/Items/{item}"))
                .s("userId", &self.0.user)
                .build(),
        )?;
        item_source(detail, item, source)
    }

    fn open(&self, target: Target) -> Result<Outcome, Error> {
        let me: UserDto = self.get("/Users/Me")?;
        if super::ids::normalize(&me.id) != super::ids::normalize(&self.0.user) {
            return Err(Error::Changed);
        }
        if me.policy.enable_subtitle_management == Some(false) && !me.policy.is_administrator {
            return Err(Error::Refused);
        }
        let body = self.0.send(Method::Get, "/Localization/Cultures", None)?;
        let languages =
            super::preferences::parse_cultures(&body).map_err(|_| Error::Unavailable)?;
        if languages.is_empty() {
            return Err(Error::Unavailable);
        }
        let item = super::ids::guid_of_key(&target.rk).ok_or(Error::Changed)?;
        let source = super::convert::media_source_id(&target.part)
            .ok_or(Error::Changed)?
            .to_owned();
        self.source(&item, &source)?;
        // A merged version has its own Video item; the subtitle API takes an item, with no
        // mediaSourceId argument. Verify that relationship before addressing an alternate.
        let search_item = if source != item {
            self.source(&source, &source)?;
            source.clone()
        } else {
            item.clone()
        };
        Ok(Outcome::Opened {
            subject: Subject {
                target,
                user: self.0.user.clone(),
                binding: self.0.binding(),
                item,
                source,
                search_item,
            },
            languages,
            preferred: me.configuration.subtitle_language_preference,
        })
    }

    pub(crate) fn run(
        &self,
        action: Action,
        accepted: impl FnOnce(),
        refresh: impl FnOnce(TrackUpdate),
    ) -> Result<Outcome, Error> {
        let subject = match &action {
            Action::Open(_) | Action::AdminOpen(_, _) => None,
            Action::Search(s, _) | Action::Download(s, _, _) | Action::AdminRead(s) | Action::AdminDelete(s, _) => Some(s),
            Action::Refresh(receipt) => Some(&receipt.subject),
        };
        if subject.is_some_and(|s| s.user != self.0.user || s.binding != self.0.binding()) {
            return Err(Error::Changed);
        }
        match action {
            Action::Open(target) => self.open(target),
            Action::AdminOpen(target, binding) => self.open_admin(target, binding),
            Action::AdminRead(subject) => {
                self.check_admin()?;
                Ok(Outcome::AdminRows(local_subtitles(&self.source(&subject.search_item, &subject.source)?)))
            }
            Action::AdminDelete(subject, subtitle) => self.delete_admin(subject, subtitle, refresh),
            Action::Search(s, lang) => {
                let list: Vec<Candidate> = self.get(&remote_path(&s.search_item, &lang))?;
                Ok(Outcome::Results(
                    list.into_iter()
                        .filter(|r| r.id.as_deref().is_some_and(|id| !id.is_empty()))
                        .collect(),
                ))
            }
            Action::Download(s, lang, candidate) => {
                let id = candidate
                    .id
                    .as_deref()
                    .filter(|id| !id.is_empty())
                    .ok_or(Error::Unavailable)?;
                let path = remote_path(&s.search_item, id);
                let before = self.source(&s.search_item, &s.source)?;
                let receipt = Receipt::new(s, lang, candidate, &before);
                self.0.send(Method::Post, &path, None)?;
                accepted();
                // The server queues a library scan. A provider failure returns the same 204.
                // Retain the original comparison when the scan outlasts this bounded wait.
                self.observe(
                    receipt,
                    &[0, 350, 850, 1800, 3000, 5000, 5000, 8000, 10000],
                    refresh,
                )
            }
            Action::Refresh(receipt) => self.observe(receipt, &[0], refresh),
        }
    }

    fn check_admin(&self) -> Result<(), Error> {
        let me: UserDto = self.get("/Users/Me")?;
        if super::ids::normalize(&me.id) != super::ids::normalize(&self.0.user) {
            return Err(Error::Changed);
        }
        if !me.policy.is_administrator || me.policy.is_disabled { return Err(Error::Refused); }
        Ok(())
    }

    fn open_admin(&self, target: Target, binding: (u32, u32)) -> Result<Outcome, Error> {
        if self.0.binding() != binding { return Err(Error::Changed); }
        self.check_admin()?;
        let Outcome::Opened { subject, languages, preferred } = self.open(target)? else {
            return Err(Error::Unavailable);
        };
        let source = self.source(&subject.search_item, &subject.source)?;
        Ok(Outcome::AdminOpened {
            subject, languages, preferred, rows: local_subtitles(&source),
            media_path: source.path.unwrap_or_default(),
        })
    }

    fn delete_admin(
        &self,
        subject: Subject,
        subtitle: LocalSubtitle,
        refresh: impl FnOnce(TrackUpdate),
    ) -> Result<Outcome, Error> {
        if !subtitle.deletable() { return Err(Error::Refused); }
        self.check_admin()?;
        let before = self.source(&subject.search_item, &subject.source)?;
        if !selected_sidecar(&before, &subtitle) { return Err(Error::Changed); }
        self.0.send(Method::Delete, &format!("/Videos/{}/Subtitles/{}", subject.search_item, subtitle.index), None)?;
        // Read back the source without sending another mutation. A re-indexed earlier subtitle
        // may have moved into the deleted row's old index, so compare the actual path.
        let mut latest = None;
        for delay in [0, 200, 400, 800, 1200, 1600] {
            if delay != 0 { std::thread::sleep(std::time::Duration::from_millis(delay)); }
            match self.source(&subject.search_item, &subject.source) {
                Ok(now) => {
                    let still_present = local_subtitles(&now).iter().any(|row| row.path == subtitle.path);
                    if !still_present {
                        refresh(track_update(&subject, &external_snapshot(&before), &now));
                        return Ok(Outcome::AdminRows(local_subtitles(&now)));
                    }
                    latest = Some(now);
                }
                Err(Error::Unavailable) => (),
                Err(error) => return Err(error),
            }
        }
        if let Some(now) = latest {
            refresh(track_update(&subject, &external_snapshot(&before), &now));
        }
        Err(Error::Unavailable)
    }

    fn observe(
        &self,
        mut receipt: Receipt,
        delays: &[u64],
        refresh: impl FnOnce(TrackUpdate),
    ) -> Result<Outcome, Error> {
        let mut latest = None;
        for &delay in delays {
            if delay != 0 {
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
            let s = &receipt.subject;
            match self.source(&s.search_item, &s.source) {
                Ok(now) => {
                    if let Some(outcome) = receipt.inspect(&now) {
                        refresh(receipt.update(&now));
                        return Ok(outcome);
                    }
                    latest = Some(now);
                }
                Err(Error::Unavailable) if delays.len() > 1 => (),
                Err(error) => return Err(error),
            }
        }
        if let Some(now) = latest {
            refresh(receipt.update(&now));
            receipt.published = external_snapshot(&now);
        }
        Ok(Outcome::Awaiting(receipt))
    }
}

fn remote_path(item: &str, value: &str) -> String {
    format!(
        "/Items/{item}/RemoteSearch/Subtitles/{}",
        crate::catalog::urlenc_str(value)
    )
}

fn tracks(s: &Subject, now: &MediaSourceInfo) -> Vec<crate::catalog::Stream> {
    now.media_streams
        .iter()
        .filter(|stream| stream.kind == "Subtitle" && valid_index(stream.index))
        .map(|stream| super::convert::stream(stream, &s.item, &s.source))
        .collect()
}

fn item_source(detail: BaseItemDto, item: &str, source: &str) -> Result<MediaSourceInfo, Error> {
    if super::ids::normalize(&detail.id) != item {
        return Err(Error::Changed);
    }
    let mut selected = detail
        .media_sources
        .into_iter()
        .find(|m| super::ids::normalize(&m.id) == source)
        .ok_or(Error::Changed)?;
    // The item's top-level stream list describes its own video. It cannot supply the streams
    // of a different version just because that version is first in MediaSources.
    if selected.media_streams.is_empty() && item == source {
        selected.media_streams = detail.media_streams;
    }
    Ok(selected)
}

fn valid_index(index: i64) -> bool {
    (0..=i64::from(i32::MAX)).contains(&index)
}

/// A provider ID belongs to a search result. Jellyfin never attaches it to the saved stream.
/// Keep the pre-download sidecars so a later refresh can still distinguish an addition from
/// re-indexing an existing sidecar. The filename is only compared in memory, never requested.
#[derive(Clone)]
pub(crate) struct Receipt {
    subject: Subject,
    before: Arc<[MediaStream]>,
    /// Later manual checks remap the tracks from the most recent published snapshot.
    published: Arc<[MediaStream]>,
    language: String,
    candidate: Candidate,
}

pub(crate) struct TrackUpdate {
    pub rows: Vec<crate::catalog::Stream>,
    /// Source-local app IDs before and after the scan. None means the old file is gone or ambiguous.
    pub remap: Vec<(i64, Option<i64>)>,
}

fn selected_sidecar(source: &MediaSourceInfo, selected: &LocalSubtitle) -> bool {
    if !selected.deletable() { return false; }
    let rows = local_subtitles(source);
    rows.iter().filter(|row| row.index == selected.index).count() == 1
        && rows.iter().filter(|row| row.path == selected.path).count() == 1
        && rows.iter().any(|row| row == selected)
}

fn track_update(subject: &Subject, published: &[MediaStream], source: &MediaSourceInfo) -> TrackUpdate {
    let remap = published.iter()
        .map(|old| {
            let mut matches = source
                .media_streams
                .iter()
                .filter(|s| external(s) && same_sidecar(old, s));
            let next = matches.next().filter(|s| {
                matches.next().is_none()
                    && published.iter()
                        .filter(|other| same_sidecar(old, other))
                        .count()
                        == 1
                    && source
                        .media_streams
                        .iter()
                        .filter(|other| other.index == s.index)
                        .count()
                        == 1
            });
            (
                super::ids::track_id(old.index),
                next.map(|s| super::ids::track_id(s.index)),
            )
        })
        .collect();
    TrackUpdate {
        rows: tracks(subject, source),
        remap,
    }
}

fn external(stream: &MediaStream) -> bool {
    stream.kind == "Subtitle" && stream.is_external && valid_index(stream.index)
}

fn external_snapshot(source: &MediaSourceInfo) -> Arc<[MediaStream]> {
    source
        .media_streams
        .iter()
        .filter(|s| external(s))
        .cloned()
        .collect()
}

fn known(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

fn format(value: Option<&str>) -> String {
    super::convert::codec(known(value).unwrap_or_default().trim_start_matches('.'))
}

/// Jellyfin's SubtitleManager writes "<video>.<language>[.forced][.sdh][.<n>].<format>".
/// An untagged indexed stream can still be identified when the server supplies both paths.
fn saved_language<'a>(media: Option<&str>, sidecar: Option<&'a str>) -> Option<&'a str> {
    let stem = media?.rsplit(['/', '\\']).next()?.rsplit_once('.')?.0;
    let file = sidecar?.rsplit(['/', '\\']).next()?.rsplit_once('.')?.0;
    let suffix = file.strip_prefix(stem)?.strip_prefix('.')?;
    let mut fields = suffix.split('.');
    let language = known(fields.next())?;
    fields
        .all(|v| {
            v == "forced" || v == "sdh" || (!v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
        })
        .then_some(language)
}

fn same_sidecar(a: &MediaStream, b: &MediaStream) -> bool {
    if let (Some(a), Some(b)) = (known(a.path.as_deref()), known(b.path.as_deref())) {
        return a == b;
    }
    // Some servers omit filesystem paths. Stream indexes and generated display labels can
    // both change after scanning, so neither is a file identity.
    same_language(
        a.language.as_deref().unwrap_or_default(),
        b.language.as_deref().unwrap_or_default(),
    ) && format(a.codec.as_deref()) == format(b.codec.as_deref())
        && known(a.title.as_deref()) == known(b.title.as_deref())
        && a.is_forced == b.is_forced
        && a.is_hearing_impaired == b.is_hearing_impaired
}

impl Receipt {
    fn new(
        subject: Subject,
        language: String,
        candidate: Candidate,
        before: &MediaSourceInfo,
    ) -> Self {
        let before = external_snapshot(before);
        Self {
            subject,
            language,
            candidate,
            published: Arc::clone(&before),
            before,
        }
    }

    fn update(&self, source: &MediaSourceInfo) -> TrackUpdate {
        track_update(&self.subject, &self.published, source)
    }

    #[cfg(test)]
    pub(crate) fn fixture(subject: Subject, language: &str) -> Self {
        Self::new(
            subject,
            language.to_owned(),
            Candidate::default(),
            &MediaSourceInfo::default(),
        )
    }

    fn inspect(&self, source: &MediaSourceInfo) -> Option<Outcome> {
        let language = known(self.candidate.language.as_deref()).unwrap_or(&self.language);
        let wanted_format = format(self.candidate.format.as_deref());
        let after: Vec<_> = source
            .media_streams
            .iter()
            .filter(|s| external(s))
            .collect();
        let mut found = None;
        let mut ambiguous = false;
        let mut changed_language_tracks = false;
        for stream in &after {
            let previous = self
                .before
                .iter()
                .filter(|s| same_sidecar(s, stream))
                .count();
            let current = after.iter().filter(|s| same_sidecar(s, stream)).count();
            if current <= previous {
                continue;
            }
            let reported = known(stream.language.as_deref())
                .filter(|v| !v.eq_ignore_ascii_case("und"))
                .or_else(|| saved_language(source.path.as_deref(), stream.path.as_deref()));
            if reported.is_some_and(|v| !same_language(v, language)) {
                continue;
            }
            changed_language_tracks = true;
            let codec = format(stream.codec.as_deref());
            if (!wanted_format.is_empty() && !codec.is_empty() && wanted_format != codec)
                || self
                    .candidate
                    .hearing_impaired
                    .is_some_and(|v| v != stream.is_hearing_impaired)
                || self.candidate.forced.is_some_and(|v| v != stream.is_forced)
            {
                continue;
            }
            // A pathless duplicate, an untagged track, or multiple matching files cannot be
            // attributed to the selected result. Publish their rows for manual selection.
            let unique_index = source
                .media_streams
                .iter()
                .filter(|s| s.index == stream.index)
                .count()
                == 1;
            if previous > 0 || current > 1 || !unique_index || reported.is_none() || found.is_some()
            {
                ambiguous = true;
            }
            found = Some(super::ids::track_id(stream.index));
        }
        if ambiguous || (found.is_none() && changed_language_tracks) {
            Some(Outcome::TracksChanged)
        } else {
            found.map(|track_id| Outcome::Available { track_id })
        }
    }
}

pub(crate) fn same_language(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
        || super::convert::language(a).is_some_and(|l| Some(l) == super::convert::language(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn administrator_delete_requires_one_exact_current_external_file() {
        let first = MediaStream {
            kind: "Subtitle".into(), index: 4, is_external: true,
            path: Some("/synthetic/film.de.srt".into()), display_title: Some("German".into()),
            ..Default::default()
        };
        let row = local_subtitles(&source(vec![first.clone()])).remove(0);
        assert!(selected_sidecar(&source(vec![first.clone()]), &row));
        let embedded = MediaStream { is_external: false, ..first.clone() };
        assert!(!selected_sidecar(&source(vec![embedded]), &row));
        let moved = MediaStream { index: 5, ..first.clone() };
        assert!(!selected_sidecar(&source(vec![moved]), &row));
        let replacement = MediaStream { path: Some("/synthetic/film.en.srt".into()), ..first.clone() };
        assert!(!selected_sidecar(&source(vec![replacement]), &row));
        assert!(!selected_sidecar(&source(vec![first.clone(), first]), &row));
    }

    #[test]
    fn provider_ids_stay_in_one_path_segment() {
        assert_eq!(
            remote_path("abc", "provider/a+b?x=%"),
            "/Items/abc/RemoteSearch/Subtitles/provider%2Fa%2Bb%3Fx%3D%25"
        );
    }

    fn sidecar(index: i64, path: &str, language: &str) -> MediaStream {
        MediaStream {
            kind: "Subtitle".into(),
            is_external: true,
            index,
            path: (!path.is_empty()).then(|| path.to_string()),
            language: Some(language.into()),
            codec: Some("subrip".into()),
            ..MediaStream::default()
        }
    }

    fn source(streams: Vec<MediaStream>) -> MediaSourceInfo {
        MediaSourceInfo {
            media_streams: streams,
            ..Default::default()
        }
    }

    fn receipt(streams: Vec<MediaStream>) -> Receipt {
        Receipt::new(
            Subject::fixture(Target {
                sid: ServerId::UNSET,
                rk: "movie".into(),
                part: "file".into(),
            }),
            "eng".into(),
            Candidate {
                format: Some("srt".into()),
                ..Default::default()
            },
            &source(streams),
        )
    }

    #[test]
    fn delayed_indexing_retains_the_original_sidecars_and_resolves_the_new_file() {
        let saved = receipt(vec![sidecar(2, "movie.eng.srt", "eng")]);
        assert!(saved
            .inspect(&source(vec![sidecar(5, "movie.eng.srt", "eng")]))
            .is_none());
        assert!(matches!(
            saved.inspect(&source(vec![
                sidecar(2, "movie.eng.0.srt", "en"),
                sidecar(5, "movie.eng.srt", "eng")
            ])),
            Some(Outcome::Available { track_id: 3 })
        ));
        // Same number of English tracks, but a new file now occupies the old index.
        assert!(matches!(
            saved.inspect(&source(vec![sidecar(2, "movie.eng.0.srt", "en")])),
            Some(Outcome::Available { track_id: 3 })
        ));
    }

    #[test]
    fn jellyfin_12_duplicate_download_identifies_the_added_file_and_remaps_the_original_choice() {
        let saved = receipt(vec![sidecar(0, "Movie.eng.srt", "eng")]);
        let after = source(vec![
            sidecar(0, "Movie.eng.0.srt", "eng"),
            sidecar(1, "Movie.eng.srt", "eng"),
        ]);
        assert!(matches!(
            saved.inspect(&after),
            Some(Outcome::Available { track_id: 1 })
        ));
        assert_eq!(saved.update(&after).remap, vec![(1, Some(2))]);
    }

    #[test]
    fn a_numbered_duplicate_without_a_language_tag_uses_the_video_and_sidecar_names() {
        let saved = receipt(vec![sidecar(2, "D:/Subs/Movie.eng.srt", "eng")]);
        let mut file = source(vec![sidecar(3, "D:/Subs/Movie.eng.0.srt", "und")]);
        file.path = Some("D:/Movies/Movie.mkv".into());
        assert!(matches!(
            saved.inspect(&file),
            Some(Outcome::Available { track_id: 4 })
        ));
        assert_eq!(
            saved_language(Some("D:/Movies/Movie.mkv"), Some("/x/Other.Movie.eng.srt")),
            None
        );
        assert_eq!(
            saved_language(
                Some("D:/Movies/Movie.mkv"),
                Some("/x/Movie.english.release.srt")
            ),
            None
        );
    }

    #[test]
    fn an_alternate_source_never_receives_the_primary_versions_tracks() {
        let detail: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id":"aa","MediaSources":[{"Id":"bb"},{"Id":"aa"}],
            "MediaStreams":[{"Type":"Subtitle","Index":3,"IsExternal":true,"Language":"eng"}]
        }))
        .unwrap();
        assert!(item_source(detail.clone(), "aa", "bb")
            .unwrap()
            .media_streams
            .is_empty());
        assert_eq!(
            item_source(detail.clone(), "aa", "aa")
                .unwrap()
                .media_streams
                .len(),
            1
        );
        assert!(matches!(
            item_source(detail, "bb", "bb"),
            Err(Error::Changed)
        ));
    }

    #[test]
    fn flags_and_codec_distinguish_multiple_new_files_in_the_same_language() {
        let mut saved = receipt(vec![]);
        saved.candidate.hearing_impaired = Some(true);
        saved.candidate.forced = Some(false);
        let plain = sidecar(2, "movie.eng.srt", "eng");
        let mut expected = sidecar(4, "movie.eng.sdh.srt", "eng");
        expected.is_hearing_impaired = true;
        let mut ass = expected.clone();
        ass.path = Some("movie.eng.sdh.ass".into());
        ass.index = 5;
        ass.codec = Some("ass".into());
        assert!(matches!(
            saved.inspect(&source(vec![plain.clone(), ass.clone(), expected])),
            Some(Outcome::Available { track_id: 5 })
        ));
        assert!(matches!(
            saved.inspect(&source(vec![plain, ass])),
            Some(Outcome::TracksChanged)
        ));
    }

    #[test]
    fn ambiguous_untagged_and_unrelated_changes_never_offer_the_wrong_track() {
        let saved = receipt(vec![sidecar(1, "", "eng")]);
        assert!(saved
            .inspect(&source(vec![sidecar(2, "", "eng")]))
            .is_none());
        assert!(matches!(
            saved.inspect(&source(vec![sidecar(1, "", "eng"), sidecar(2, "", "eng")])),
            Some(Outcome::TracksChanged)
        ));
        let saved = receipt(vec![]);
        assert!(matches!(
            saved.inspect(&source(vec![sidecar(1, "movie.srt", "und")])),
            Some(Outcome::TracksChanged)
        ));
        assert!(matches!(
            saved.inspect(&source(vec![
                sidecar(1, "a.srt", "eng"),
                sidecar(2, "b.srt", "eng")
            ])),
            Some(Outcome::TracksChanged)
        ));
        let mut embedded = sidecar(3, "", "eng");
        embedded.is_external = false;
        assert!(saved
            .inspect(&source(vec![
                embedded,
                sidecar(4, "movie.spa.srt", "spa"),
                sidecar(-1, "bad.srt", "eng")
            ]))
            .is_none());
    }
}
