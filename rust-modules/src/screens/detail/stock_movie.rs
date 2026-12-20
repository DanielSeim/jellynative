//! Poster-first movie details at the LG webOS NativeShell television scale.

use super::hero::{self, HeroCtl, HeroSet, HeroWidths};
use crate::metadata::{Detail, Stream};
use crate::ui::detail_layout::HeroChain;
use crate::ui::icons::{self, Icon};
use crate::ui::text_view::TextView;
use crate::ui::{theme, widgets, Painter, Rect};
use nj_machine::machine::{GroupId, Measure};
use nj_platform::i18n::msg;

const X: f32 = 623.0;
const W: f32 = 1193.0;
const POSTER: Rect = Rect::new(96.0, 113.0, 480.0, 720.0);
const OVERVIEW_Y: f32 = 678.0;
pub(super) const HEADER_GROUP: GroupId = GroupId(9);
pub(super) const HEADER_KEYS: [u32; 4] = [16, 17, 18, 19];
const HEADER_RECTS: [Rect; 4] = [
    Rect::new(29.0, 22.0, 75.0, 75.0), Rect::new(120.0, 22.0, 75.0, 75.0),
    Rect::new(1680.0, 22.0, 75.0, 75.0), Rect::new(1773.0, 22.0, 75.0, 75.0),
];
pub(super) fn header_rect(index: usize) -> Rect { HEADER_RECTS[index] }

pub(super) fn draw_header(p: Painter, selected: Option<u32>) {
    for (index, icon) in [Icon::BackArrow, Icon::Home, Icon::Search, Icon::User].into_iter().enumerate() {
        let rect = header_rect(index);
        let focused = selected == Some(HEADER_KEYS[index]);
        if focused { p.rrect(rect, 5.0, 5.0, theme::JELLYFIN_HEADER_ACTIVE); }
        icons::draw(p, icon, Rect::new(rect.cx() - 19.0, rect.cy() - 19.0, 38.0, 38.0),
            if focused { theme::TINT_WHITE } else { theme::JELLYFIN_CARD_TITLE });
    }
}


pub(super) fn applies(detail: &Detail) -> bool {
    detail.kind == "movie"
        && (crate::jf::convert::media_source_id(&detail.part).is_some()
            || crate::catalog::client_for(detail.sid).is_some_and(|client| client.jf().is_some()))
}

pub(super) fn chain() -> HeroChain {
    HeroChain { meta_y: 179.0, ratings_y: 215.0, syn_y: OVERVIEW_Y, facts_y: 401.0, btn_y: 245.0 }
}

fn overview<'a>(detail: &'a Detail, measure: &'a dyn Measure) -> TextView<'a> {
    TextView::new(&detail.summary, 27, theme::JELLYFIN_CARD_TITLE).with_measure(measure)
}

pub(super) fn content_top(detail: &Detail, measure: &dyn Measure) -> f32 {
    (OVERVIEW_Y + overview(detail, measure).measure_h(W) + 32.0).max(POSTER.y + POSTER.h + 36.0)
}

fn line(p: Painter, measure: &dyn Measure, text: &str, frame: Rect, size: i32,
    bold: bool, color: [f32; 4]) {
    let label = TextView::new(text, size, color).with_measure(measure).max_lines(1);
    if bold { label.bold().draw(p, frame); } else { label.draw(p, frame); }
}

fn stream_name(stream: &Stream) -> String {
    let lang = if stream.lang.is_empty() { msg::widgets_tracks_unknown() } else { &stream.lang };
    if stream.codec.is_empty() { lang.to_owned() }
    else { format!("{} – {}", lang, stream.codec.to_ascii_uppercase()) }
}

pub(super) fn draw(p: Painter, detail: &Detail, measure: &dyn Measure) {
    widgets::card(p, POSTER, widgets::Art::Jellyfin {
        sid: detail.sid.raw(), key: &detail.thumb, res: (480, 720), title: &detail.title,
        fallback: widgets::JellyfinCard::Media { icon: Some(Icon::LibraryMovie), watched: false },
    }, 6.0, false, 1.0, 0.0);
    let primary = theme::JELLYFIN_CARD_TITLE;
    let secondary = theme::JELLYFIN_CARD_CAPTION;
    line(p, measure, &detail.title, Rect::new(X, 113.0, W, 66.0), 48, true, primary);
    let meta = [
        (detail.year > 0).then(|| detail.year.to_string()),
        (detail.dur_ms > 0).then(|| crate::ui::fmt::dur_short(detail.dur_ms)),
        (!detail.rating.is_empty()).then(|| detail.rating.clone()),
    ].into_iter().flatten().collect::<Vec<_>>().join("    ");
    line(p, measure, &meta, Rect::new(X, 179.0, W, 36.0), 27, false, primary);
    let video = if detail.height > 0 && !detail.vcodec.is_empty() {
        format!("{}p {} {}", detail.height, detail.vcodec.to_ascii_uppercase(), if detail.hdr { "HDR" } else { "SDR" })
    } else { detail.vcodec.to_ascii_uppercase() };
    let audio = detail.tracks.audio.and_then(|id| detail.audio.iter().find(|stream| stream.id == id))
        .or_else(|| detail.audio.iter().find(|stream| stream.default))
        .or_else(|| detail.audio.first()).map(stream_name).unwrap_or_default();
    let subtitle = detail.tracks.subtitle.filter(|&id| id > 0)
        .and_then(|id| detail.subs.iter().find(|stream| stream.id == id))
        .or_else(|| if detail.tracks.subtitle.is_none() { detail.subs.iter().find(|stream| stream.default || stream.forced) } else { None })
        .map(stream_name).unwrap_or_default();
    for (index, (heading, value)) in [
        (msg::widgets_tracks_video_heading(), video),
        (msg::widgets_tracks_audio(), audio),
        (msg::widgets_tracks_subtitles(), subtitle),
    ].into_iter().enumerate() {
        let y = 401.0 + index as f32 * 55.0;
        line(p, measure, heading, Rect::new(X, y, 174.0, 47.0), 27, false, primary);
        line(p, measure, &value, Rect::new(X + 174.0, y, W - 174.0, 47.0), 27, false, secondary);
    }
    if !detail.genres.is_empty() {
        line(p, measure, msg::browse_library_genre(), Rect::new(X, 622.0, 184.0, 48.0), 27, false, primary);
        line(p, measure, &detail.genres.join(" · "), Rect::new(X + 184.0, 622.0, W - 184.0, 48.0), 27, true, primary);
    }
    overview(detail, measure).draw(p, Rect::new(X, OVERVIEW_Y, W, 0.0));
}

pub(super) fn draw_actions(p: Painter, set: HeroSet, selected: Option<u32>, y: f32, widths: HeroWidths) {
    let (controls, count) = hero::hero_ctls(set);
    for (index, control) in controls[..count].iter().copied().enumerate() {
        let rect = hero::hero_btn_rect_at(set, index, y, widths);
        let focused = selected == Some(control.elem());
        if focused {
            p.rrect(Rect::new(rect.x - 9.6, rect.y - 8.0, rect.w + 19.2, rect.h + 16.0),
                7.0, 7.0, theme::JELLYFIN_HEADER_ACTIVE);
        }
        let (icon, ink) = match control {
            HeroCtl::Play => (Icon::Play, theme::TINT_WHITE),
            HeroCtl::Restart => (Icon::Restart, theme::JELLYFIN_CARD_TITLE),
            HeroCtl::Trailer => (Icon::Trailer, theme::JELLYFIN_CARD_TITLE),
            HeroCtl::MarkWatched => (Icon::Check, theme::JELLYFIN_CARD_TITLE),
            HeroCtl::MarkUnwatched => (Icon::Check, theme::JELLYFIN_HEADER_ACTIVE),
            HeroCtl::AddToPlaylist => (Icon::PlaylistAdd, theme::JELLYFIN_CARD_TITLE),
            HeroCtl::Tracks => (Icon::Audio, theme::JELLYFIN_CARD_TITLE),
            HeroCtl::Version | HeroCtl::Alt => (Icon::ChevronDown, theme::JELLYFIN_CARD_TITLE),
        };
        let ink = if focused { theme::TINT_WHITE } else { ink };
        icons::draw(p, icon, Rect::new(rect.cx() - 21.0, rect.cy() - 21.0, 42.0, 42.0), ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::FixtureMeasure;

    #[test]
    fn original_jellyfin_movie_uses_poster_first_layout() {
        let detail = Detail {
            kind: "movie".into(), part: "/Videos/fixture/stream.mp4?MediaSourceId=fixture".into(),
            ..Default::default()
        };
        assert!(applies(&detail));
        assert_eq!(chain().btn_y, 245.0);
        assert!(content_top(&detail, &FixtureMeasure) > POSTER.y + POSTER.h);
        let set = HeroSet { stock_movie: true, tracks: true, playlist: true, ..Default::default() };
        let widths = hero::hero_widths(&FixtureMeasure, set, false, [0.0; 3], false);
        let play = hero::hero_btn_rect_at(set, 0, chain().btn_y, widths);
        let watch = hero::hero_btn_rect_at(set, 1, chain().btn_y, widths);
        assert!((play.cx() - 671.1).abs() < 0.1);
        assert!((watch.cx() - 767.3).abs() < 0.1);
        assert_eq!(hero::ctl_at(set, 1), Some(HeroCtl::MarkWatched));
    }
}
