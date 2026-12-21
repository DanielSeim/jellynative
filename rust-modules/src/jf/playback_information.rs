//! Viewer-scoped playback information. Only display fields from the actual negotiated source
//! and this app's own current server session leave this module.
use super::{
    api::Q,
    ids,
    models::{BaseItemDto, MediaSourceInfo, MediaStream},
    signed_in::SignedIn,
};
use crate::{catalog::ServerId, http::Method};
use nj_platform::i18n::msg;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub sid: ServerId,
    pub binding: (u32, u32),
    pub rk: String,
    pub source: String,
    pub play_session: String,
    pub audio: Option<i64>,
    pub transcoding: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub label: &'static str,
    pub value: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MethodName {
    Direct,
    Remux,
    DirectStream,
    Transcode,
}
impl MethodName {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Direct => msg::jellyfin_player_info_direct(),
            Self::Remux => msg::jellyfin_player_info_remuxing(),
            Self::DirectStream => msg::jellyfin_player_info_direct_streaming(),
            Self::Transcode => msg::jellyfin_player_info_transcoding(),
        }
    }

    pub(crate) fn heading(self) -> &'static str {
        match self {
            Self::Remux => msg::jellyfin_player_info_remuxing_heading(),
            Self::DirectStream => msg::jellyfin_player_info_direct_streaming_heading(),
            _ => msg::jellyfin_player_info_transcoding_heading(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Snapshot {
    pub original: Vec<Row>,
    pub conversion: Option<(MethodName, Vec<Row>)>,
}

fn text(rows: &mut Vec<Row>, label: &'static str, value: Option<String>) {
    if let Some(value) = value.filter(|value| !value.is_empty()) {
        rows.push(Row { label, value });
    }
}

fn number(rows: &mut Vec<Row>, label: &'static str, value: Option<i64>, unit: &str) {
    text(
        rows,
        label,
        value.filter(|n| *n > 0).map(|n| format!("{n}{unit}")),
    );
}

fn bitrate(rows: &mut Vec<Row>, label: &'static str, bits: Option<i64>) {
    text(
        rows,
        label,
        bits.filter(|n| *n > 0).map(|n| {
            if n > 1_000_000 {
                format!("{:.1} Mbps", n as f64 / 1_000_000.0)
            } else {
                format!("{} kbps", n / 1000)
            }
        }),
    );
}

fn codec(stream: &MediaStream) -> Option<String> {
    let mut name = stream.codec.as_deref()?.to_uppercase();
    if let Some(profile) = stream
        .profile
        .as_deref()
        .filter(|profile| !profile.is_empty())
    {
        name.push(' ');
        name.push_str(profile);
    }
    Some(name)
}

fn original(source: &MediaSourceInfo, audio: Option<i64>) -> Vec<Row> {
    let mut rows = Vec::new();
    text(
        &mut rows,
        msg::jellyfin_media_info_container(),
        source.container.clone(),
    );
    text(
        &mut rows,
        msg::jellyfin_media_info_size(),
        source
            .size
            .filter(|size| *size > 0)
            .map(super::media_info::size),
    );
    bitrate(
        &mut rows,
        msg::jellyfin_player_info_bitrate(),
        source.bitrate,
    );
    if let Some(video) = source
        .media_streams
        .iter()
        .find(|stream| stream.kind == "Video")
    {
        text(
            &mut rows,
            msg::jellyfin_player_info_video_codec(),
            codec(video),
        );
        bitrate(
            &mut rows,
            msg::jellyfin_player_info_video_bitrate(),
            video.bit_rate,
        );
        text(
            &mut rows,
            msg::jellyfin_player_info_video_range(),
            video
                .video_do_vi_title
                .clone()
                .or_else(|| video.video_range_type.clone())
                .or_else(|| video.video_range.clone()),
        );
    }
    let audio = audio.or(source.default_audio_stream_index);
    if let Some(audio) = source
        .media_streams
        .iter()
        .find(|stream| stream.kind == "Audio" && Some(stream.index) == audio)
    {
        text(
            &mut rows,
            msg::jellyfin_player_info_audio_codec(),
            codec(audio),
        );
        bitrate(
            &mut rows,
            msg::jellyfin_player_info_audio_bitrate(),
            audio.bit_rate,
        );
        number(
            &mut rows,
            msg::jellyfin_player_info_channels(),
            audio.channels,
            "",
        );
        number(
            &mut rows,
            msg::jellyfin_player_info_sample_rate(),
            audio.sample_rate,
            " Hz",
        );
        number(
            &mut rows,
            msg::jellyfin_player_info_bit_depth(),
            audio.bit_depth,
            "",
        );
    }
    rows
}

fn reason(value: &str) -> String {
    match value {
        "ContainerBitrateExceedsLimit" => msg::jellyfin_player_info_reason_container_bitrate(),
        "AudioCodecNotSupported" => msg::jellyfin_player_info_reason_audio_codec(),
        "VideoCodecNotSupported" => msg::jellyfin_player_info_reason_video_codec(),
        "ContainerNotSupported" => msg::jellyfin_player_info_reason_container(),
        "VideoBitrateNotSupported" => msg::jellyfin_player_info_reason_video_bitrate(),
        "DirectPlayError" => msg::jellyfin_player_info_reason_direct_error(),
        _ => return value.to_owned(),
    }
    .into()
}

fn conversion(info: &Value, source_fps: Option<f64>) -> (MethodName, Vec<Row>) {
    let video_direct = info["IsVideoDirect"].as_bool() == Some(true);
    let audio_direct = info["IsAudioDirect"].as_bool() == Some(true);
    let video_codec = info["VideoCodec"].as_str();
    let method = if (video_direct || video_codec.is_none_or(str::is_empty)) && audio_direct {
        MethodName::Remux
    } else if video_direct {
        MethodName::DirectStream
    } else {
        MethodName::Transcode
    };
    let codec = |name: Option<&str>, direct| {
        name.filter(|name| !name.is_empty()).map(|name| {
            if direct {
                format!("{} (direct)", name.to_uppercase())
            } else {
                name.to_uppercase()
            }
        })
    };
    let mut rows = Vec::new();
    text(
        &mut rows,
        msg::jellyfin_player_info_video_codec(),
        codec(video_codec, video_direct),
    );
    text(
        &mut rows,
        msg::jellyfin_player_info_audio_codec(),
        codec(info["AudioCodec"].as_str(), audio_direct),
    );
    if method == MethodName::Transcode {
        number(
            &mut rows,
            msg::jellyfin_player_info_channels(),
            info["AudioChannels"].as_i64(),
            "",
        );
        bitrate(
            &mut rows,
            msg::jellyfin_player_info_bitrate(),
            info["Bitrate"].as_i64(),
        );
        text(
            &mut rows,
            msg::jellyfin_player_info_progress(),
            info["CompletionPercentage"]
                .as_f64()
                .filter(|n| n.is_finite() && *n > 0.0)
                .map(|n| format!("{n:.1}%")),
        );
        text(
            &mut rows,
            msg::jellyfin_player_info_framerate(),
            info["Framerate"]
                .as_f64()
                .filter(|n| n.is_finite() && *n > 0.0)
                .map(
                    |n| match source_fps.filter(|fps| fps.is_finite() && *fps > 0.0) {
                        Some(fps) => format!("{n} fps ({:.2}x)", n / fps),
                        None => format!("{n} fps"),
                    },
                ),
        );
        for (index, item) in info["TranscodeReasons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .enumerate()
        {
            text(
                &mut rows,
                if index == 0 {
                    msg::jellyfin_player_info_reason()
                } else {
                    ""
                },
                Some(reason(item)),
            );
        }
    }
    (method, rows)
}

/// GUID spelling may differ, but arbitrary media-source IDs remain opaque and exact.
fn same_id(left: &str, right: &str) -> bool {
    if left.is_empty() || right.is_empty() {
        return false;
    }
    if left == right {
        return true;
    }
    let guid = |id: &str| {
        id.chars()
            .all(|c| c.is_ascii_hexdigit() || matches!(c, '-' | '{' | '}'))
            && ids::normalize(id).len() == 32
    };
    guid(left) && guid(right) && ids::normalize(left) == ids::normalize(right)
}

fn own_session(session: &Value, device: &str, user: &str, item: &str, target: &Target) -> bool {
    let state = &session["PlayState"];
    session["DeviceId"].as_str() == Some(device)
        && session["UserId"]
            .as_str()
            .is_some_and(|id| same_id(id, user))
        && session["NowPlayingItem"]["Id"]
            .as_str()
            .is_some_and(|id| same_id(id, item))
        && state["PlayMethod"].as_str() == Some("Transcode")
        && state["MediaSourceId"]
            .as_str()
            .is_some_and(|id| same_id(id, &target.source))
        && state["PlaySessionId"]
            .as_str()
            .is_none_or(|id| id.is_empty() || id == target.play_session)
}

pub(crate) fn read(target: &Target) -> Option<Snapshot> {
    let seat = SignedIn::capture(target.sid).ok()?;
    if seat.binding() != target.binding {
        return None;
    }
    let guid = ids::guid_of_key(&target.rk)?;
    let path = Q::new(format!("/Items/{guid}"))
        .s("UserId", &seat.user)
        .s("Fields", "MediaSources")
        .build();
    let source = seat
        .send(Method::Get, &path, None)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<BaseItemDto>(&bytes).ok())
        .filter(|item| same_id(&item.id, &guid))
        .and_then(|item| {
            item.media_sources
                .into_iter()
                .find(|source| same_id(&source.id, &target.source))
        });
    let fps = source
        .as_ref()
        .and_then(|source| {
            source
                .media_streams
                .iter()
                .find(|stream| stream.kind == "Video")
        })
        .and_then(|stream| stream.real_frame_rate.or(stream.average_frame_rate));
    let mut result = Snapshot {
        original: source
            .as_ref()
            .map_or_else(Vec::new, |source| original(source, target.audio)),
        conversion: None,
    };
    if target.transcoding {
        let client = crate::catalog::client_for(target.sid)?.jf()?;
        let device = client.identity().device_id;
        let path = Q::new("/Sessions").s("DeviceId", &device).build();
        // The narrow device query normally returns one row. Reuse the JSON value decoder
        // already used by the catalog, and project only the validated session's display fields.
        result.conversion = seat
            .send(Method::Get, &path, None)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|sessions| {
                let session = sessions
                    .as_array()?
                    .iter()
                    .find(|session| own_session(session, &device, &seat.user, &guid, target))?;
                let info = &session["TranscodingInfo"];
                info.is_object().then(|| conversion(info, fps))
            });
    }
    seat.is_current().then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_source_snapshot_contains_only_display_fields_and_exact_selected_audio() {
        let source: MediaSourceInfo = serde_json::from_value(serde_json::json!({
            "Container":"mp4", "Size":10171187, "Bitrate":1900000, "Path":"/private/source.mp4",
            "MediaStreams":[{"Type":"Video","Codec":"h264","Profile":"High","BitRate":1700000,"VideoRangeType":"SDR"},
                {"Type":"Audio","Index":1,"Codec":"aac","BitRate":128000,"Channels":2},
                {"Type":"Audio","Index":2,"Codec":"flac","BitRate":456000,"SampleRate":48000,"DeliveryUrl":"private-token"}]
        })).unwrap();
        let rows = original(&source, Some(2));
        assert!(rows.iter().any(|row| row.value == "H264 High"));
        assert!(rows.iter().any(|row| row.value == "FLAC"));
        assert!(!rows.iter().any(|row| row.value == "AAC"));
        assert!(!format!("{rows:?}").contains("private"));
    }

    #[test]
    fn conversion_session_needs_exact_device_viewer_item_and_source() {
        let target = Target {
            sid: ServerId::UNSET,
            binding: (1, 2),
            rk: "rk".into(),
            source: "source-X".into(),
            play_session: "play".into(),
            audio: None,
            transcoding: true,
        };
        let mut session = serde_json::json!({
            "DeviceId":"device","UserId":"viewer","NowPlayingItem":{"Id":"movie"},
            "PlayState":{"MediaSourceId":"source-X","PlayMethod":"Transcode","PlaySessionId":"play"},
            "TranscodingInfo":{"VideoCodec":"h264","AudioCodec":"aac","Bitrate":420000,"IsAudioDirect":true}
        });
        assert!(own_session(&session, "device", "viewer", "movie", &target));
        assert!(!own_session(&session, "other", "viewer", "movie", &target));
        assert!(!own_session(&session, "device", "other", "movie", &target));
        assert!(!own_session(&session, "device", "viewer", "other", &target));
        session["PlayState"]["MediaSourceId"] = serde_json::json!("source-Y");
        assert!(!own_session(&session, "device", "viewer", "movie", &target));
        let (mode, rows) = conversion(&session["TranscodingInfo"], None);
        assert_eq!(mode, MethodName::Transcode);
        assert!(rows.iter().any(|row| row.value == "420 kbps"));
        assert!(rows.iter().any(|row| row.value == "AAC (direct)"));
    }
}
