//! Read-only technical information from the selected Jellyfin item's original sources.
//! The captured viewer owns the request. Only display fields leave this module, so a
//! regular user's information dialog never exposes storage paths or playback URLs.
use crate::catalog::ServerId;
use crate::http::Method;

use super::api::Q;
use super::ids;
use super::models::{BaseItemDto, MediaStream};
use super::music::Binding;
use super::signed_in::SignedIn;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Label {
    Container,
    Size,
    Title,
    Language,
    Codec,
    CodecTag,
    Avc,
    Profile,
    Level,
    Resolution,
    AspectRatio,
    Anamorphic,
    Interlaced,
    FrameRate,
    Bitrate,
    BitDepth,
    VideoRange,
    VideoRangeType,
    PixelFormat,
    ReferenceFrames,
    Nal,
    Layout,
    Channels,
    SampleRate,
    Default,
    Forced,
    External,
    HearingImpaired,
    ColorSpace,
    ColorTransfer,
    ColorPrimaries,
}

#[derive(Clone, Debug)]
pub(crate) enum Value {
    Text(String),
    Flag(bool),
}

#[derive(Clone, Debug)]
pub(crate) struct Field {
    pub(crate) label: Label,
    pub(crate) value: Value,
}

#[derive(Clone, Debug)]
pub(crate) struct Stream {
    pub(crate) kind: String,
    pub(crate) fields: Vec<Field>,
}

#[derive(Clone, Debug)]
pub(crate) struct Source {
    pub(crate) name: String,
    pub(crate) fields: Vec<Field>,
    pub(crate) streams: Vec<Stream>,
}

#[derive(Clone, Debug)]
pub(crate) struct Info {
    pub(crate) sources: Vec<Source>,
}

fn text(fields: &mut Vec<Field>, label: Label, value: Option<String>) {
    if let Some(value) = value.filter(|value| !value.is_empty()) {
        fields.push(Field {
            label,
            value: Value::Text(value),
        });
    }
}

fn flag(fields: &mut Vec<Field>, label: Label, value: Option<bool>) {
    if let Some(value) = value {
        fields.push(Field {
            label,
            value: Value::Flag(value),
        });
    }
}

fn number(fields: &mut Vec<Field>, label: Label, value: Option<i64>, unit: &str) {
    text(
        fields,
        label,
        value
            .filter(|value| *value >= 0)
            .map(|value| format!("{value}{unit}")),
    );
}

fn stream(s: MediaStream) -> Stream {
    use Label::*;
    let mut fields = Vec::new();
    let video = s.kind == "Video";
    let audio = s.kind == "Audio";
    let subtitle = s.kind == "Subtitle";
    text(&mut fields, Title, s.display_title.or(s.title));
    if !video {
        text(&mut fields, Language, s.language);
    }
    text(
        &mut fields,
        Codec,
        s.codec.map(|codec| codec.to_uppercase()),
    );
    text(&mut fields, CodecTag, s.codec_tag);
    flag(&mut fields, Avc, s.is_avc);
    text(&mut fields, Profile, s.profile);
    text(
        &mut fields,
        Level,
        s.level
            .filter(|n| n.is_finite() && *n > 0.0)
            .map(|n| n.to_string()),
    );
    if video {
        text(
            &mut fields,
            Resolution,
            s.width.zip(s.height).map(|(w, h)| format!("{w}x{h}")),
        );
        text(&mut fields, AspectRatio, s.aspect_ratio);
        flag(&mut fields, Anamorphic, s.is_anamorphic);
        flag(&mut fields, Interlaced, s.is_interlaced);
        text(
            &mut fields,
            FrameRate,
            s.real_frame_rate
                .or(s.average_frame_rate)
                .filter(|n| n.is_finite() && *n > 0.0)
                .map(|n| {
                    format!("{:.3}", n)
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_owned()
                }),
        );
    }
    if audio {
        text(&mut fields, Layout, s.channel_layout);
        number(&mut fields, Channels, s.channels, " ch");
    }
    number(&mut fields, Bitrate, s.bit_rate.map(|n| n / 1000), " kbps");
    if audio {
        number(&mut fields, SampleRate, s.sample_rate, " Hz");
    }
    number(&mut fields, BitDepth, s.bit_depth, " bit");
    if video {
        text(&mut fields, VideoRange, s.video_range);
        text(&mut fields, VideoRangeType, s.video_range_type);
        text(&mut fields, ColorSpace, s.color_space);
        text(&mut fields, ColorTransfer, s.color_transfer);
        text(&mut fields, ColorPrimaries, s.color_primaries);
        text(&mut fields, PixelFormat, s.pixel_format);
        number(&mut fields, ReferenceFrames, s.ref_frames, "");
        text(&mut fields, Nal, s.nal_length_size);
    }
    if audio || subtitle {
        flag(&mut fields, Default, Some(s.is_default));
        flag(&mut fields, Forced, Some(s.is_forced));
        if subtitle {
            flag(&mut fields, HearingImpaired, Some(s.is_hearing_impaired));
        }
        flag(&mut fields, External, Some(s.is_external));
    }
    Stream {
        kind: s.kind,
        fields,
    }
}

pub(super) fn size(bytes: i64) -> String {
    let n = bytes.max(0) as f64;
    let (divisor, suffix) = if n >= 1024.0 * 1024.0 * 1024.0 {
        (1024.0 * 1024.0 * 1024.0, "GiB")
    } else if n >= 1024.0 * 1024.0 {
        (1024.0 * 1024.0, "MiB")
    } else if n >= 1024.0 {
        (1024.0, "KiB")
    } else {
        (1.0, "B")
    };
    format!("{:.1} {suffix}", n / divisor)
}

fn project(item: BaseItemDto) -> Info {
    use Label::*;
    let fallback_name = item.production_year.map_or_else(
        || item.name.clone(),
        |year| format!("{} ({year})", item.name),
    );
    let sources = item
        .media_sources
        .into_iter()
        .map(|source| {
            let mut fields = Vec::new();
            text(&mut fields, Container, source.container);
            text(&mut fields, Size, source.size.map(size));
            Source {
                name: source
                    .name
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| fallback_name.clone()),
                fields,
                streams: source.media_streams.into_iter().map(stream).collect(),
            }
        })
        .collect();
    Info { sources }
}

pub(crate) fn read(sid: ServerId, binding: Binding, key: &str) -> Option<Info> {
    let seat = SignedIn::capture(sid).ok()?;
    if seat.binding() != binding {
        return None;
    }
    let id = ids::guid_of_key(key)?;
    let path = Q::new(format!("/Items/{id}"))
        .s("userId", &seat.user)
        .build();
    let bytes = seat.send(Method::Get, &path, None).ok()?;
    let item: BaseItemDto = serde_json::from_slice(&bytes).ok()?;
    if ids::normalize(&item.id) != ids::normalize(&id) || !seat.is_current() {
        return None;
    }
    Some(project(item))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_source_and_stream_fields_are_projected_without_paths() {
        let item: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id":"abc", "Name":"Fixture", "ProductionYear":2026, "MediaSources":[{
                "Name":"Fixture (2026)","Container":"mp4","Size":9880000,"Path":"/private/media.mp4",
                "MediaStreams":[{"Type":"Video","Codec":"h264","Width":640,"Height":360,
                    "IsAVC":true,"CodecTag":"avc1","NalLengthSize":"4","RealFrameRate":24.0},
                    {"Type":"Audio","Codec":"flac","IsDefault":true,"Channels":2,"BitDepth":24,
                    "SampleRate":48000,"DeliveryUrl":"private-token"}]}]
        })).unwrap();
        let info = project(item);
        let source = &info.sources[0];
        assert_eq!(source.name, "Fixture (2026)");
        assert_eq!(source.streams.len(), 2);
        let video = &source.streams[0].fields;
        assert!(video.iter().any(|f| f.label == Label::Resolution
            && matches!(&f.value, Value::Text(value) if value == "640x360")));
        let audio = &source.streams[1].fields;
        assert!(audio.iter().any(|f| f.label == Label::BitDepth
            && matches!(&f.value, Value::Text(value) if value == "24 bit")));
        assert!(!format!("{info:?}").contains("private"));
    }
}
