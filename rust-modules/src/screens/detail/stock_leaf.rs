//! Poster-first movie and episode details at the LG webOS NativeShell television scale.

use super::hero::{self, HeroCtl, HeroSet, HeroWidths};
use crate::metadata::{Detail, Stream};
use crate::ui::detail_layout::HeroChain;
use crate::ui::icons::{self, Icon};
use crate::ui::text_view::TextView;
use crate::ui::screen::Dir;
use crate::ui::{theme, widgets, Painter, Rect};
use nj_machine::machine::{GroupId, Measure};
use nj_platform::i18n::msg;

const X: f32 = 623.0;
const W: f32 = 1193.0;
const POSTER: Rect = Rect::new(96.0, 113.0, 480.0, 720.0);
const OVERVIEW_Y: f32 = 678.0;
pub(super) const HEADER_GROUP: GroupId = GroupId(9);
pub(super) const MENU_GROUP: GroupId = GroupId(10);
pub(super) const MENU_INFO: u32 = 20;
pub(super) const MENU_PLAYLIST: u32 = 21;
pub(super) const MENU_TRAILER: u32 = 22;
pub(super) const MENU_ABOUT: u32 = 23;
pub(super) const MENU_BACK_KEY: u32 = 24;
pub(super) const MENU_DELETE: u32 = 27;
pub(super) const MENU_DELETE_CANCEL: u32 = crate::screens::registry::media_delete_dialog::MENU_DELETE_CANCEL;
pub(super) const MENU_DELETE_CONFIRM: u32 = crate::screens::registry::media_delete_dialog::MENU_DELETE_CONFIRM;
pub(super) const MENU_REFRESH: u32 = 30;
pub(super) const MENU_SUBTITLE_EDITOR: u32 = 31;
pub(super) const MENU_METADATA_EDITOR: u32 = 32;
pub(super) const MENU_IMAGE_EDITOR: u32 = 33;
pub(super) const MENU_IDENTIFY: u32 = 34;
pub(super) const MENU_KEYS: [u32; 13] = [MENU_INFO, MENU_PLAYLIST, MENU_TRAILER, MENU_ABOUT, MENU_BACK_KEY, MENU_DELETE, MENU_DELETE_CANCEL, MENU_DELETE_CONFIRM, MENU_REFRESH, MENU_SUBTITLE_EDITOR, MENU_METADATA_EDITOR, MENU_IMAGE_EDITOR, MENU_IDENTIFY];
pub(super) const MENU_BACK: Rect = Rect::new(29.0, 29.0, 60.0, 60.0);
pub(super) fn menu_items(detail: &Detail, playlist: bool) -> Vec<u32> {
    [(detail.jellyfin_can_delete == Some(true) && matches!(detail.kind.as_str(), "movie" | "episode") && detail.has_own_file()).then_some(MENU_DELETE),
        (detail.has_own_file() && detail.jellyfin_refresh_binding.is_some() && detail.jellyfin_refresh_binding == crate::jf::music::binding(detail.sid)).then_some(MENU_METADATA_EDITOR),
        (detail.has_own_file() && detail.jellyfin_refresh_binding.is_some() && detail.jellyfin_refresh_binding == crate::jf::music::binding(detail.sid)).then_some(MENU_IMAGE_EDITOR),
        (detail.has_own_file() && detail.jellyfin_refresh_binding.is_some() && detail.jellyfin_refresh_binding == crate::jf::music::binding(detail.sid)).then_some(MENU_SUBTITLE_EDITOR),
        (detail.kind == "movie" && detail.has_own_file() && detail.jellyfin_refresh_binding.is_some() && detail.jellyfin_refresh_binding == crate::jf::music::binding(detail.sid)).then_some(MENU_IDENTIFY),
        detail.has_own_file().then_some(MENU_INFO),
        (detail.jellyfin_refresh_binding.is_some() && detail.jellyfin_refresh_binding == crate::jf::music::binding(detail.sid)).then_some(MENU_REFRESH),
        playlist.then_some(MENU_PLAYLIST),
        hero::trailer_play(detail).is_some().then_some(MENU_TRAILER),
        (!detail.summary.is_empty() || !detail.has_own_file()).then_some(MENU_ABOUT)].into_iter().flatten().collect()
}

pub(super) fn menu_rect(index: usize, count: usize) -> Rect {
    Rect::new(778.75, (Rect::FULL.h - count as f32 * 76.9) / 2.0 + index as f32 * 76.9, 362.5, 76.9)
}

pub(super) fn draw_menu(p: Painter, detail: &Detail, measure: &dyn Measure, playlist: bool, selected: Option<u32>) {
    theme::draw_stock_page(p);
    if selected == Some(MENU_BACK_KEY) { p.rrect(MENU_BACK, 6.0, 6.0, theme::stock_accent()); }
    icons::draw(p, Icon::BackArrow, MENU_BACK.inset(12.0), theme::stock_text());
    let items = menu_items(detail, playlist);
    for (index, key) in items.iter().copied().enumerate() {
        let rect = menu_rect(index, items.len());
        let focused = selected == Some(key);
        if focused { p.rrect(rect, 5.0, 5.0, theme::stock_accent()); }
        let (icon, label) = match key {
            MENU_DELETE => (Icon::Delete, if detail.kind == "episode" { msg::jellyfin_media_delete_episode() } else { msg::jellyfin_media_delete_media() }),
            MENU_INFO => (Icon::InfoFilled, msg::jellyfin_detail_media_info()),
            MENU_REFRESH => (Icon::StockRefresh, msg::jellyfin_media_refresh_title()),
            MENU_IDENTIFY => (Icon::Edit, msg::jellyfin_identify_title()),
            MENU_IMAGE_EDITOR => (Icon::LibraryPhoto, msg::jellyfin_artwork_action()),
            MENU_METADATA_EDITOR => (Icon::Edit, msg::jellyfin_metadata_action()),
            MENU_SUBTITLE_EDITOR => (Icon::StockClosedCaption, msg::jellyfin_subtitles_editor_action()),
            MENU_PLAYLIST => (Icon::PlaylistAdd, msg::jellyfin_playlist_add()),
            MENU_TRAILER => (Icon::Trailer, msg::browse_detail_trailer()),
            _ => (Icon::Info, msg::browse_detail_about()),
        };
        let ink = if focused { theme::TINT_WHITE } else { theme::stock_text() };
        icons::draw(p, icon, Rect::new(rect.x + 33.0, rect.cy() - 15.0, 30.0, 30.0), ink);
        line(p, measure, label, Rect::new(rect.x + 114.0, rect.y + 23.0, rect.w - 118.0, 45.0), 27, false, ink);
    }
}

pub(super) const HEADER_KEYS: [u32; 6] = [16, 17, 18, 19, 25, 26];
const HEADER_RECTS: [Rect; 4] = [
    Rect::new(29.0, 22.0, 75.0, 75.0), Rect::new(120.0, 22.0, 75.0, 75.0),
    Rect::new(1582.0, 22.0, 75.0, 75.0), Rect::new(1673.0, 22.0, 75.0, 75.0),
];
pub(super) fn header_order(group: bool, player: bool) -> impl Iterator<Item = usize> {
    [0, 1, 4, 5, 2, 3].into_iter().filter(move |&i| (i != 4 || group) && (i != 5 || player))
}

pub(super) fn header_rect(index: usize, player: bool) -> Rect {
    match index {
        4 => widgets::TvLibraryChrome::auxiliary_frame(HEADER_RECTS[2], 1 + u32::from(player)),
        5 => widgets::TvLibraryChrome::auxiliary_frame(HEADER_RECTS[2], 1),
        _ => HEADER_RECTS[index],
    }
}

pub(super) fn draw_header(p: Painter, selected: Option<u32>, chrome: Option<widgets::TvLibraryChrome<'_>>, group: (bool, bool), player: bool) {
    for (index, icon) in [Icon::BackArrow, Icon::Home].into_iter().enumerate() {
        let rect = header_rect(index, player);
        let focused = selected == Some(HEADER_KEYS[index]);
        if focused { p.rrect(rect, 5.0, 5.0, theme::stock_accent()); }
        icons::draw(p, icon, Rect::new(rect.cx() - 19.0, rect.cy() - 19.0, 38.0, 38.0),
            if focused { theme::TINT_WHITE } else { theme::stock_text() });
    }
    for index in 2..4 {
        if selected == Some(HEADER_KEYS[index]) { p.rrect(header_rect(index, player), 5.0, 5.0, theme::stock_accent()); }
    }
    if group.0 {
        let rect = header_rect(4, player);
        let focused = selected == Some(HEADER_KEYS[4]);
        icons::draw(p, Icon::SyncPlayGroup, Rect::new(rect.cx()-23.0,rect.cy()-23.0,46.0,46.0),
            if focused || group.1 { theme::stock_accent() } else { theme::stock_text() });
    }
    if player { widgets::TvLibraryChrome::draw_audio_player_with_ink(p, header_rect(5, player), selected == Some(HEADER_KEYS[5]), theme::stock_text()); }
    widgets::TvLibraryChrome::draw_with_ink(chrome, p,
        [header_rect(2, player), header_rect(3, player), Rect::new(1758.0, 22.0, 119.0, 75.0)],
        [selected == Some(HEADER_KEYS[2]), selected == Some(HEADER_KEYS[3])], 38.0, 27, theme::stock_text());
}

pub(super) fn applies(detail: &Detail) -> bool {
    matches!(detail.kind.as_str(), "movie" | "episode")
        && (crate::jf::convert::media_source_id(&detail.part).is_some()
            || crate::catalog::client_for(detail.sid).is_some_and(|client| client.jf().is_some()))
}

fn offset(detail: &Detail) -> f32 { if detail.kind == "episode" { 53.0 } else { 0.0 } }

pub(super) fn chain(detail: &Detail) -> HeroChain {
    let shift = offset(detail);
    HeroChain { meta_y: 179.0 + shift, ratings_y: 215.0 + shift, syn_y: OVERVIEW_Y + shift, facts_y: 401.0 + shift, btn_y: 245.0 + shift }
}

fn overview<'a>(detail: &'a Detail, measure: &'a dyn Measure) -> TextView<'a> {
    TextView::new(&detail.summary, 27, theme::stock_text()).with_measure(measure)
}

pub(super) fn content_top(detail: &Detail, measure: &dyn Measure) -> f32 {
    (OVERVIEW_Y + offset(detail) + overview(detail, measure).measure_h(W) + 32.0).max(Rect::FULL.h + 20.0)
}

fn line(p: Painter, measure: &dyn Measure, text: &str, frame: Rect, size: i32,
    bold: bool, color: [f32; 4]) {
    let label = TextView::new(text, size, color).with_measure(measure).max_lines(1);
    if bold { label.bold().draw(p, frame); } else { label.draw(p, frame); }
}

fn stream_name(stream: &Stream) -> String {
    let lang = if stream.lang.is_empty() { msg::widgets_tracks_unknown() } else { &stream.lang };
    let channels = match stream.channels {
        1 => msg::widgets_tracks_mono().to_owned(),
        2 => msg::widgets_tracks_stereo().to_owned(),
        n if n > 2 => if stream.layout.is_empty() { n.to_string() } else { stream.layout.clone() },
        _ => String::new(),
    };
    [lang.to_owned(), match stream.codec.as_str() { "srt" => "SUBRIP".to_owned(), _ => stream.codec.to_ascii_uppercase() }, channels,
        if stream.default { msg::jellyfin_detail_default_track().to_owned() } else { String::new() },
        if stream.external { msg::widgets_tracks_external().to_owned() } else { String::new() }]
        .into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" - ")
}

fn audio_value(detail: &Detail) -> String {
    detail.tracks.audio.and_then(|id| detail.audio.iter().find(|stream| stream.id == id))
        .or_else(|| detail.audio.iter().find(|stream| stream.selected))
        .map(stream_name).unwrap_or_else(|| msg::browse_detail_tracks_automatic().to_owned())
}

fn subtitle_value(detail: &Detail) -> String {
    match detail.tracks.subtitle {
        Some(0) => msg::widgets_tracks_off().to_owned(),
        Some(id) => detail.subs.iter().find(|stream| stream.id == id).map(stream_name)
            .unwrap_or_else(|| msg::browse_detail_tracks_automatic().to_owned()),
        None if detail.subs.is_empty() => msg::widgets_tracks_off().to_owned(),
        None => detail.subs.iter().find(|stream| stream.selected).map(stream_name)
            .unwrap_or_else(|| msg::browse_detail_tracks_automatic().to_owned()),
    }
}

fn is_selector(control: HeroCtl) -> bool {
    matches!(control, HeroCtl::Version | HeroCtl::Tracks | HeroCtl::Subtitles)
}

pub(super) fn neighbour(controls: &[HeroCtl], index: usize, dir: Dir) -> Option<u32> {
    let first_selector = controls.iter().position(|&control| is_selector(control)).unwrap_or(controls.len());
    if index < first_selector {
        return match dir {
            Dir::Left if index > 0 => Some(controls[index - 1].elem()),
            Dir::Right if index + 1 < first_selector => Some(controls[index + 1].elem()),
            Dir::Up => Some(HEADER_KEYS[1]),
            Dir::Down => controls.get(first_selector).map(|control| control.elem()),
            _ => None,
        };
    }
    match dir {
        Dir::Up if index > first_selector => Some(controls[index - 1].elem()),
        Dir::Up => Some(hero::ELEM_PLAY),
        Dir::Down => controls.get(index + 1).map(|control| control.elem()),
        _ => None,
    }
}

pub(super) fn draw(p: Painter, detail: &Detail, measure: &dyn Measure, ends: Option<&str>) {
    let episode = detail.kind == "episode";
    let shift = offset(detail);
    let poster = if episode { Rect::new(POSTER.x, POSTER.y, POSTER.w, 270.0) } else { POSTER };
    let resolution = if episode { (480, 270) } else { (480, 720) };
    widgets::card(p, poster, widgets::Art::Jellyfin {
        sid: detail.sid.raw(), key: &detail.thumb, res: resolution, title: &detail.title,
        fallback: widgets::JellyfinCard::Media { icon: Some(if episode { Icon::Play } else { Icon::LibraryMovie }), watched: false },
    }, 6.0, false, 1.0, 0.0);
    let primary = theme::stock_text();
    let secondary = theme::stock_caption();
    let title = if episode && !detail.show_title.is_empty() { &detail.show_title } else { &detail.title };
    line(p, measure, title, Rect::new(X, 129.0, W, 66.0), 48, true, primary);
    if episode {
        let caption = format!("{} - {}. {}", msg::browse_detail_season_number(detail.season), detail.index, detail.title);
        line(p, measure, &caption, Rect::new(X, 193.0, W, 46.0), 31, true, primary);
    }
    let meta = [
        (!episode && detail.year > 0).then(|| detail.year.to_string()),
        (detail.dur_ms > 0).then(|| crate::ui::fmt::dur_short(detail.dur_ms.saturating_add(30_000).max(60_000))),
        ends.map(msg::jellyfin_detail_ends_at),
        (!detail.rating.is_empty()).then(|| detail.rating.clone()),
    ].into_iter().flatten().collect::<Vec<_>>().join("    ");
    line(p, measure, &meta, Rect::new(X, 187.0 + shift, W, 36.0), 27, false, primary);
    let video = if detail.height > 0 && !detail.vcodec.is_empty() {
        format!("{}p {} {}", detail.height, detail.vcodec.to_ascii_uppercase(), if detail.hdr { "HDR" } else { "SDR" })
    } else { detail.vcodec.to_ascii_uppercase() };
    let audio = if detail.audio.is_empty() { String::new() } else { audio_value(detail) };
    let subtitle = subtitle_value(detail);
    if detail.versions.len() > 1 {
        line(p, measure, msg::browse_detail_version(), Rect::new(X, 351.0 + shift, 174.0, 47.0), 27, false, primary);
    }
    for (index, (heading, value)) in [
        (msg::jellyfin_detail_video(), video),
        (msg::widgets_tracks_audio(), audio),
        (msg::widgets_tracks_subtitles(), subtitle),
    ].into_iter().enumerate() {
        if index == 1 && detail.audio.is_empty() || index == 2 && detail.subs.is_empty() { continue; }
        let y = 414.0 + shift + index as f32 * 55.0;
        line(p, measure, heading, Rect::new(X, y, 174.0, 47.0), 27, false, primary);
        line(p, measure, &value, Rect::new(X + 174.0, y, W - 174.0, 47.0), 27, false, secondary);
    }
    if !detail.genres.is_empty() {
        line(p, measure, msg::browse_library_genre(), Rect::new(X, 635.0 + shift, 184.0, 48.0), 27, false, primary);
        line(p, measure, &detail.genres.join(" · "), Rect::new(X + 184.0, 635.0 + shift, W - 184.0, 48.0), 27, true, primary);
    }
    overview(detail, measure).draw(p, Rect::new(X, OVERVIEW_Y + shift, W, 0.0));
}

pub(super) fn draw_actions(p: Painter, detail: &Detail, measure: &dyn Measure, set: HeroSet, selected: Option<u32>, y: f32, widths: HeroWidths, favorite_pending: bool) {
    let (controls, count) = hero::hero_ctls(set);
    for (index, control) in controls[..count].iter().copied().enumerate() {
        let rect = hero::hero_btn_rect_at(set, index, y, widths);
        let focused = selected == Some(control.elem());
        if is_selector(control) {
            let value = match control {
                HeroCtl::Tracks => audio_value(detail),
                HeroCtl::Subtitles => subtitle_value(detail),
                HeroCtl::Version => detail.versions.iter().find(|version| version.facts.part == detail.part)
                    .map(|version| version.title.clone()).filter(|title| !title.is_empty())
                    .unwrap_or_else(|| msg::browse_detail_version().to_owned()),
                _ => unreachable!(),
            };
            p.rrect(rect, 5.0, 5.0, if focused { theme::stock_accent() } else { theme::stock_field() });
            let ink = if focused { theme::TINT_WHITE } else { theme::stock_text() };
            line(p, measure, &value, Rect::new(rect.x + 2.0, rect.y + 11.0, rect.w - 48.0, rect.h - 11.0), 27, false, ink);
            icons::draw(p, Icon::ChevronDown, Rect::new(rect.x + rect.w - 40.0, rect.cy() - 13.0, 26.0, 26.0), ink);
            continue;
        }
        if focused {
            p.rrect(Rect::new(rect.x - 9.6, rect.y - 8.0, rect.w + 19.2, rect.h + 16.0),
                7.0, 7.0, theme::stock_accent());
        }
        let (icon, ink) = match control {
            HeroCtl::Play => (Icon::Play, theme::TINT_WHITE),
            HeroCtl::Shuffle => (Icon::Shuffle, theme::stock_text()),
            HeroCtl::Restart => (Icon::Restart, theme::stock_text()),
            HeroCtl::Trailer => (Icon::Trailer, theme::stock_text()),
            HeroCtl::More => (Icon::MoreVertical, theme::stock_text()),
            HeroCtl::Favorite => (Icon::FavoriteHeart, if detail.favorite == Some(true) { theme::DANGER } else { theme::stock_text() }),
            HeroCtl::MarkWatched => (Icon::Check, theme::stock_text()),
            HeroCtl::MarkUnwatched => (Icon::Check, theme::stock_accent()),
            HeroCtl::AddToPlaylist => (Icon::PlaylistAdd, theme::stock_text()),
            HeroCtl::Tracks | HeroCtl::Subtitles => (Icon::Audio, theme::stock_text()),
            HeroCtl::Version | HeroCtl::Alt => (Icon::ChevronDown, theme::stock_text()),
        };
        let ink = if focused && !(control == HeroCtl::Favorite && detail.favorite == Some(true)) { theme::TINT_WHITE } else { ink };
        let p = if control == HeroCtl::Favorite && favorite_pending { p.alpha(0.5) } else { p };
        icons::draw(p, icon, Rect::new(rect.cx() - 21.0, rect.cy() - 21.0, 42.0, 42.0), ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::FixtureMeasure;

    #[test]
    fn active_player_retains_header_order_with_and_without_syncplay() {
        assert_eq!(header_order(false, false).collect::<Vec<_>>(), [0, 1, 2, 3]);
        assert_eq!(header_order(false, true).collect::<Vec<_>>(), [0, 1, 5, 2, 3]);
        assert_eq!(header_order(true, true).collect::<Vec<_>>(), [0, 1, 4, 5, 2, 3]);
        let group = header_rect(4, true);
        let player = header_rect(5, true);
        let search = header_rect(2, true);
        assert!(group.x + group.w < player.x && player.x + player.w < search.x);
        assert!((search.x - player.x - 90.7).abs() < 0.1);
    }

    #[test]
    fn original_jellyfin_episode_uses_still_and_lower_transport() {
        let detail = Detail {
            kind: "episode".into(), part: "/Videos/fixture/stream.mp4?MediaSourceId=fixture".into(),
            ..Default::default()
        };
        assert!(applies(&detail));
        let chain = chain(&detail);
        assert_eq!(chain.btn_y, 298.0);
        let set = HeroSet { stock_detail: true, tracks: true, ..Default::default() };
        let widths = hero::hero_widths(&FixtureMeasure, set, false, [0.0; 3], false);
        let audio = hero::index_of(set, HeroCtl::Tracks).unwrap();
        assert_eq!(hero::hero_btn_rect_at(set, audio, chain.btn_y, widths).y, 511.0);
    }

    #[test]
    fn original_jellyfin_movie_uses_poster_first_layout() {
        let detail = Detail {
            kind: "movie".into(), part: "/Videos/fixture/stream.mp4?MediaSourceId=fixture".into(),
            ..Default::default()
        };
        assert!(applies(&detail));
        assert_eq!(chain(&detail).btn_y, 245.0);
        assert!(content_top(&detail, &FixtureMeasure) > POSTER.y + POSTER.h);
        let set = HeroSet { stock_detail: true, tracks: true, subtitles: true, playlist: true, ..Default::default() };
        let widths = hero::hero_widths(&FixtureMeasure, set, false, [0.0; 3], false);
        let play = hero::hero_btn_rect_at(set, 0, chain(&detail).btn_y, widths);
        let watch = hero::hero_btn_rect_at(set, 1, chain(&detail).btn_y, widths);
        assert!((play.cx() - 671.1).abs() < 0.1);
        assert!((watch.cx() - 767.3).abs() < 0.1);
        assert_eq!(hero::ctl_at(set, 1), Some(HeroCtl::MarkWatched));
        assert_eq!(hero::ctl_at(set, 2), Some(HeroCtl::More));
        let audio_index = hero::index_of(set, HeroCtl::Tracks).unwrap();
        let subs_index = hero::index_of(set, HeroCtl::Subtitles).unwrap();
        let (controls, count) = hero::hero_ctls(set);
        assert_eq!(neighbour(&controls[..count], 0, Dir::Down), Some(hero::ELEM_TRACKS));
        assert_eq!(neighbour(&controls[..count], audio_index, Dir::Down), Some(hero::ELEM_SUBTITLES));
        assert_eq!(neighbour(&controls[..count], subs_index, Dir::Up), Some(hero::ELEM_TRACKS));
        assert_eq!(hero::hero_btn_rect_at(set, audio_index, chain(&detail).btn_y, widths).y, 458.0);
        assert_eq!(hero::hero_btn_rect_at(set, subs_index, chain(&detail).btn_y, widths).y, 513.0);
    }
}
