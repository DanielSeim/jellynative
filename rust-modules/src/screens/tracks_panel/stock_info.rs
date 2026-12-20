//! Native Jellyfin TV Media Info. The original source groups are laid out in a scrolling
//! full-screen document with content-sized columns. No file path or playback URL is drawn.
use crate::jf::media_info::{Field, Info, Label as FieldLabel, Value};
use crate::ui::{Painter, Rect, icons, label::Label, theme};
use nj_machine::machine::Measure;
use nj_platform::i18n::msg;

const LEFT: f32 = 167.0;
const RIGHT: f32 = 1753.0;
const HEADER: f32 = 129.0;
const ROW: f32 = 36.3;
const BODY: i32 = 27;
const HEADING: i32 = 48;
pub(super) const VIEW: f32 = 1080.0 - HEADER;
pub(super) const BACK: Rect = Rect::new(22.0, 27.0, 75.0, 75.0);

fn field_label(label: FieldLabel) -> &'static str {
    use FieldLabel::*;
    match label {
        Container => msg::jellyfin_media_info_container(),
        Size => msg::jellyfin_media_info_size(),
        Title => msg::jellyfin_media_info_title(),
        Language => msg::jellyfin_media_info_language(),
        Codec => msg::jellyfin_media_info_codec(),
        CodecTag => msg::jellyfin_media_info_codec_tag(),
        Avc => msg::jellyfin_media_info_avc(),
        Profile => msg::jellyfin_media_info_profile(),
        Level => msg::jellyfin_media_info_level(),
        Resolution => msg::jellyfin_media_info_resolution(),
        AspectRatio => msg::jellyfin_media_info_aspect_ratio(),
        Anamorphic => msg::jellyfin_media_info_anamorphic(),
        Interlaced => msg::jellyfin_media_info_interlaced(),
        FrameRate => msg::jellyfin_media_info_frame_rate(),
        Bitrate => msg::jellyfin_media_info_bitrate(),
        BitDepth => msg::jellyfin_media_info_bit_depth(),
        VideoRange => msg::jellyfin_media_info_video_range(),
        VideoRangeType => msg::jellyfin_media_info_video_range_type(),
        PixelFormat => msg::jellyfin_media_info_pixel_format(),
        ReferenceFrames => msg::jellyfin_media_info_reference_frames(),
        Nal => msg::jellyfin_media_info_nal(),
        Layout => msg::jellyfin_media_info_layout(),
        Channels => msg::jellyfin_media_info_channels(),
        SampleRate => msg::jellyfin_media_info_sample_rate(),
        Default => msg::jellyfin_media_info_default(),
        Forced => msg::jellyfin_media_info_forced(),
        External => msg::jellyfin_media_info_external(),
        HearingImpaired => msg::jellyfin_media_info_hearing_impaired(),
        ColorSpace => msg::jellyfin_media_info_color_space(),
        ColorTransfer => msg::jellyfin_media_info_color_transfer(),
        ColorPrimaries => msg::jellyfin_media_info_color_primaries(),
    }
}

fn field_value(value: &Value) -> &str {
    match value {
        Value::Text(value) => value,
        Value::Flag(true) => msg::jellyfin_media_info_yes(),
        Value::Flag(false) => msg::jellyfin_media_info_no(),
    }
}

fn stream_title(kind: &str) -> &str {
    match kind {
        "Video" => msg::jellyfin_media_info_video(),
        "Audio" => msg::jellyfin_media_info_audio(),
        "Subtitle" => msg::jellyfin_media_info_subtitle(),
        _ => kind,
    }
}

fn text(p: Painter, m: &dyn Measure, r: Rect, value: &str, size: i32, bold: bool) {
    if r.w <= 0.0 {
        return;
    }
    let run = m.fit_line(value, r.w, size, bold);
    let label = Label::new(run.as_ptr(), size, theme::JELLYFIN_CARD_TITLE);
    if bold {
        label.bold().draw(p, r);
    } else {
        label.draw(p, r);
    }
}

fn fields(p: Painter, m: &dyn Measure, x: f32, mut y: f32, w: f32, rows: &[Field]) {
    for row in rows {
        let label = field_label(row.label);
        let value = field_value(&row.value);
        let label_w = m.width_str(label, BODY, true).min(w * 0.6);
        text(p, m, Rect::new(x, y, label_w, ROW), label, BODY, true);
        text(
            p,
            m,
            Rect::new(x + label_w + 27.0, y, w - label_w - 27.0, ROW),
            value,
            BODY,
            false,
        );
        y += ROW;
    }
}

fn column_width(m: &dyn Measure, rows: &[Field]) -> f32 {
    rows.iter()
        .map(|row| {
            m.width_str(field_label(row.label), BODY, true)
                + 27.0
                + m.width_str(field_value(&row.value), BODY, false)
        })
        .fold(300.0, f32::max)
        .clamp(365.0, 540.0)
}

pub(super) fn paint(
    p: Painter,
    m: &dyn Measure,
    info: Option<&Info>,
    pending: bool,
    scroll: f32,
) -> f32 {
    p.rrect(Rect::FULL, 0.0, 0.0, theme::JELLYFIN_MOVIE_BACKGROUND);
    p.clip(Rect::new(0.0, HEADER, 1920.0, VIEW));
    let mut y = 201.0 - scroll;
    if let Some(info) = info.filter(|info| !info.sources.is_empty()) {
        for source in &info.sources {
            text(
                p,
                m,
                Rect::new(LEFT, y, RIGHT - LEFT, 72.0),
                &source.name,
                HEADING,
                false,
            );
            y += 118.0;
            fields(p, m, LEFT, y, RIGHT - LEFT, &source.fields);
            y += source.fields.len() as f32 * ROW + 49.0;
            let mut x = LEFT;
            let mut row_h = 0.0f32;
            for stream in &source.streams {
                let w = column_width(m, &stream.fields);
                if x + w > RIGHT && x > LEFT {
                    y += row_h + 56.0;
                    x = LEFT;
                    row_h = 0.0;
                }
                text(
                    p,
                    m,
                    Rect::new(x, y, w, 72.0),
                    stream_title(&stream.kind),
                    HEADING,
                    false,
                );
                fields(p, m, x, y + 111.0, w, &stream.fields);
                row_h = row_h.max(111.0 + stream.fields.len() as f32 * ROW);
                x += w + 83.0;
            }
            y += row_h + 74.0;
        }
    } else {
        let message = if pending {
            msg::jellyfin_media_info_loading()
        } else {
            msg::jellyfin_media_info_unavailable()
        };
        text(
            p,
            m,
            Rect::new(LEFT, y, RIGHT - LEFT, 72.0),
            message,
            HEADING,
            false,
        );
        y += 72.0;
    }
    p.clip_clear();
    p.rrect(
        Rect::new(0.0, 0.0, 1920.0, HEADER),
        0.0,
        0.0,
        theme::JELLYFIN_HEADER,
    );
    icons::draw(
        p,
        icons::Icon::BackArrow,
        BACK.inset(18.5),
        theme::JELLYFIN_CARD_TITLE,
    );
    text(
        p,
        m,
        Rect::new(112.0, 0.0, 1700.0, HEADER),
        msg::jellyfin_detail_media_info(),
        32,
        false,
    );
    (y + scroll - HEADER).max(VIEW)
}
