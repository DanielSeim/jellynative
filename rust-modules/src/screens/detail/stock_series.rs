//! Jellyfin TV series and season pages. Shared detail navigation owns these cards and their keys.
use crate::metadata::{Detail, Episode};
use crate::ui::{theme, widgets, Painter, Rect};
use crate::ui::detail_layout::HeroChain;
use crate::ui::text_view::TextView;
use crate::ui::label::HAlign;
use nj_machine::machine::Measure;
use nj_platform::i18n::msg;

const X: f32 = 623.0;
const W: f32 = 1193.0;
const SEASON_PITCH: f32 = 300.0;
const EPISODE_PITCH: f32 = 435.0;

pub(super) fn applies(detail: &Detail) -> bool {
    matches!(detail.kind.as_str(), "show" | "season")
        && crate::catalog::client_for(detail.sid).is_some_and(|client| client.jf().is_some())
}

pub(super) fn chain(detail: &Detail) -> HeroChain {
    let shift = if detail.kind == "season" { 54.0 } else { 0.0 };
    HeroChain { meta_y: 179.0, ratings_y: 215.0, syn_y: 373.0,
        facts_y: 373.0, btn_y: 208.0 + shift }
}

pub(super) fn content_top(detail: &Detail) -> f32 {
    if detail.kind == "season" { 494.0 } else { 473.0 }
}

pub(super) fn next_index(detail: &Detail) -> Option<usize> {
    detail.on_deck.as_ref().and_then(|next| detail.episodes.iter().position(|episode| episode.rk == next.rk))
        .or_else(|| detail.episodes.iter().position(|episode| !episode.watched))
}

pub(super) fn episode_indices(detail: &Detail) -> std::ops::Range<usize> {
    if detail.kind == "show" { next_index(detail).map_or(0..0, |index| index..index + 1) }
    else { 0..detail.episodes.len().min(super::episodes::MAX_ITEMS) }
}

pub(super) fn block_height(detail: &Detail, section: i32) -> f32 {
    match section {
        1 => 484.0,
        2 if detail.kind == "show" => 472.0,
        2 => EPISODE_PITCH * episode_indices(detail).len() as f32,
        _ => 0.0,
    }
}

pub(super) fn season_rect(index: usize, top: f32, scroll: f32) -> Rect {
    Rect::new(636.0 + index as f32 * SEASON_PITCH - scroll, top + 84.0, 241.0, 362.0)
}

pub(super) fn season_scroll(current: f32, index: usize, count: usize) -> f32 {
    let rect = season_rect(index, 0.0, 0.0);
    let max = (count as f32 * SEASON_PITCH - W).max(0.0);
    crate::ui::card_row::reveal(current, rect.x + rect.w + 13.0 - 1816.0, rect.x - 13.0 - X, max)
}

pub(super) fn episode_rect(detail: &Detail, index: usize, top: f32) -> Rect {
    if detail.kind == "show" { Rect::new(636.0, top + 84.0, 393.0, 276.0) }
    else { Rect::new(636.0, top + index as f32 * EPISODE_PITCH, 1180.0, 384.0) }
}

fn text(p: Painter, measure: &dyn Measure, value: &str, rect: Rect, size: i32, bold: bool, center: bool) {
    let label = TextView::new(value, size, theme::JELLYFIN_CARD_TITLE).with_measure(measure).max_lines(1);
    let label = if center { label.h(HAlign::Center) } else { label };
    if bold { label.bold().draw(p, rect); } else { label.draw(p, rect); }
}

fn image(p: Painter, detail: &Detail, rect: Rect, thumb: &str, title: &str, selected: bool, watched: bool, res: (i32, i32)) {
    if selected { p.rrect(rect.inset(-13.0), 16.0, 16.0, theme::JELLYFIN_HEADER_ACTIVE); }
    if thumb.is_empty() {
        p.rrect(rect, 6.0, 6.0, theme::JELLYFIN_SEARCH_FIELD);
    } else {
        widgets::card(p, rect, widgets::Art::Jellyfin { sid: detail.sid.raw(), key: thumb, res, title,
            fallback: widgets::JellyfinCard::Media { icon: None, watched } }, 6.0, false, 1.0, 0.0);
    }
}

pub(super) fn draw_hero(p: Painter, detail: &Detail, measure: &dyn Measure) {
    let season = detail.kind == "season";
    let title = if season && !detail.show_title.is_empty() { &detail.show_title } else { &detail.title };
    image(p, detail, Rect::new(96.0, 113.0, 480.0, 480.0), &detail.thumb, &detail.title, false, false, (480, 480));
    text(p, measure, title, Rect::new(X, 129.0, W, 66.0), 48, true, false);
    if season { text(p, measure, &detail.title, Rect::new(X, 193.0, W, 46.0), 31, true, false); }
    if !detail.summary.is_empty() {
        TextView::new(&detail.summary, 27, theme::JELLYFIN_CARD_TITLE).with_measure(measure).max_lines(2)
            .draw(p, Rect::new(X, if season { 378.0 } else { 324.0 }, W, 80.0));
    }
}

pub(super) fn draw_seasons(p: Painter, detail: &Detail, measure: &dyn Measure, top: f32, scroll: f32, focused: Option<usize>) {
    text(p, measure, msg::browse_kind_seasons(), Rect::new(X, top, W, 62.0), 46, false, false);
    for (index, season) in detail.seasons.iter().take(64).enumerate() {
        let rect = season_rect(index, top, scroll);
        if rect.x < X - 13.0 || rect.x + rect.w > 1920.0 { continue; }
        image(p, detail, rect, &season.thumb, &season.title, focused == Some(index), season.watched(), (241, 362));
        text(p, measure, &season.title, Rect::new(rect.x, rect.y + rect.h + 12.0, rect.w, 42.0), 27, false, true);
    }
}

pub(super) fn draw_episodes(p: Painter, detail: &Detail, measure: &dyn Measure, top: f32, focused: Option<usize>, end: impl Fn(&Episode) -> Option<String>) {
    let show = detail.kind == "show";
    if show { text(p, measure, msg::browse_home_hub_next_up(), Rect::new(X, top, W, 62.0), 46, false, false); }
    for index in episode_indices(detail) {
        let episode = &detail.episodes[index];
        let frame = episode_rect(detail, index, top);
        if frame.y + frame.h < 0.0 || frame.y > 1080.0 { continue; }
        if show {
            let still = Rect::new(frame.x, frame.y, frame.w, 221.0);
            image(p, detail, still, &episode.thumb, &episode.title, focused == Some(index), episode.watched, (393, 221));
            let label = format!("S{}:E{} - {}", episode.season, episode.index, episode.title);
            text(p, measure, &label, Rect::new(frame.x, frame.y + 238.0, frame.w, 38.0), 27, false, true);
        } else {
            if focused == Some(index) { p.rrect(frame.inset(-13.0), 16.0, 16.0, theme::JELLYFIN_HEADER_ACTIVE); }
            let still = Rect::new(frame.x, frame.y, 576.0, frame.h);
            image(p, detail, still, &episode.thumb, &episode.title, false, episode.watched, (576, 384));
            let title = format!("{}. {}", episode.index, episode.title);
            text(p, measure, &title, Rect::new(1253.0, frame.y + 153.0, 563.0, 61.0), 46, false, false);
            let duration = crate::ui::fmt::dur_short(episode.dur_ms.saturating_add(30_000).max(60_000));
            let meta = end(episode).map_or(duration.clone(), |ends| format!("{duration}    {}", msg::jellyfin_detail_ends_at(&ends)));
            text(p, measure, &meta, Rect::new(1253.0, frame.y + 212.0, 563.0, 42.0), 27, false, false);
        }
    }
}
