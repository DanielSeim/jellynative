//! Jellyfin TV album detail: parent metadata, artwork and a single scrollable track column.

use super::{AppLike, EntryId, FocusKey, GroupId, Icon, Rect, ServerId, ALBUM_FAVORITE, ALBUM_MIX, ALBUM_SHUFFLE, ROW_BASE, TRANSPORT};
use super::library_tabs::{MusicHeader, ACCOUNT, BACK, HEADER_KEYS, HOME, SEARCH};
use crate::jf::music::{AlbumDetail, Row};
use crate::ui::label::{HAlign, Label};
use crate::ui::screen::{Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable,
    GroupKind, GroupSpec, Hover, Link, Placed, Seat, Step, Stop};
use crate::ui::text_view::TextView;
use crate::ui::{icons, theme, widgets, Env, Painter, View};
use nj_machine::machine::Cx;
use nj_platform::i18n::msg;

const TRACKS: GroupId = GroupId(0);
const TOOLS: GroupId = GroupId(1);
const HEADER: GroupId = GroupId(2);
const TRACK_TOP: f32 = 573.0;
const TRACK_HEIGHT: f32 = 68.75;
const TRACK_X: f32 = 623.0;
const TRACK_WIDTH: f32 = 1193.0;
const HEADER_FRAME: Rect = Rect::new(0.0, 0.0, Rect::FULL.w, 113.0);
const HEADER_CONTROLS: [Rect; 4] = [
    Rect::new(29.0, 22.0, 75.0, 75.0), Rect::new(120.0, 22.0, 75.0, 75.0),
    Rect::new(1583.0, 22.0, 75.0, 75.0), Rect::new(1673.0, 22.0, 75.0, 75.0),
];

pub(super) struct DetailView<'a> {
    pub entry: EntryId,
    pub name: &'a str,
    pub detail: Option<&'a AlbumDetail>,
    pub favorite_pending: bool,
    pub rows: &'a [Row],
    pub total: Option<usize>,
    pub selected: Option<u32>,
    pub footer: Option<(u32, &'a str)>,
}

impl DetailView<'_> {
    fn key(&self, elem: u32) -> FocusKey<u32> { FocusKey { entry: self.entry, elem } }

    fn index(&self, elem: u32) -> Option<usize> {
        let index = elem.checked_sub(ROW_BASE)? as usize;
        (index < self.rows.len()).then_some(index)
    }

    fn scroll(&self) -> f32 {
        let index = self.selected.and_then(|elem| {
            if self.footer.is_some_and(|(key, _)| key == elem) { Some(self.rows.len()) }
            else { self.index(elem) }
        });
        index.map_or(0.0, |index| (TRACK_TOP + (index + 1) as f32 * TRACK_HEIGHT - (Rect::FULL.h - 18.0)).max(0.0))
    }

    fn shifted(&self, rect: Rect) -> Rect { Rect::new(rect.x, rect.y - self.scroll(), rect.w, rect.h) }

    fn track_frame(&self, index: usize) -> Rect {
        self.shifted(Rect::new(TRACK_X, TRACK_TOP + index as f32 * TRACK_HEIGHT, TRACK_WIDTH, TRACK_HEIGHT))
    }

    fn placement(&self, elem: u32) -> Option<(GroupId, usize, Rect)> {
        if let Some(index) = self.index(elem) { return Some((TRACKS, index, self.track_frame(index))); }
        if self.footer.is_some_and(|(key, _)| key == elem) {
            return Some((TRACKS, self.rows.len(), self.track_frame(self.rows.len())));
        }
        if let Some(index) = HEADER_KEYS.iter().position(|&key| key == elem) {
            return Some((HEADER, index, self.shifted(HEADER_CONTROLS[index])));
        }
        let (group, index, rect) = match elem {
            TRANSPORT if !self.rows.is_empty() => (TOOLS, 0, Rect::new(623.0, 298.0, 96.0, 88.0)),
            ALBUM_MIX if !self.rows.is_empty() => (TOOLS, 1, Rect::new(719.0, 298.0, 96.0, 88.0)),
            ALBUM_SHUFFLE if !self.rows.is_empty() => (TOOLS, 2, Rect::new(815.0, 298.0, 96.0, 88.0)),
            ALBUM_FAVORITE if !self.rows.is_empty() && self.detail.is_some() => (TOOLS, 3, Rect::new(911.0, 298.0, 96.0, 88.0)),
            _ => return None,
        };
        Some((group, index, self.shifted(rect)))
    }

    pub(super) fn links(&self, out: &mut Vec<Link>) {
        if !self.rows.is_empty() {
            out.extend([
                Link { from: HEADER, dir: Dir::Down, to: TOOLS },
                Link { from: TOOLS, dir: Dir::Up, to: HEADER },
                Link { from: TOOLS, dir: Dir::Down, to: TRACKS },
                Link { from: TRACKS, dir: Dir::Up, to: TOOLS },
            ]);
        } else if self.footer.is_some() {
            out.push(Link { from: HEADER, dir: Dir::Down, to: TRACKS });
            out.push(Link { from: TRACKS, dir: Dir::Up, to: HEADER });
        }
    }

    fn stop<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, painter: Painter, elem: u32, rect: Rect) {
        f.stop(painter, Stop { key: self.key(elem), rect, rest_rect: rect, clip: Rect::FULL,
            hover: Hover::Focus, activate: Activate::Direct });
    }

    pub(super) fn draw<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, p: Painter,
        sid: ServerId, show_artwork: bool, status: &str, chrome: Option<widgets::TvLibraryChrome<'_>>) {
        let focus = f.focus.current;
        let scroll = self.scroll();
        let text = |f: &DrawFrame<'_, '_, H>, value: &str, rect: Rect, size, bold, alignment, ink| {
            let frame = self.shifted(rect);
            if frame.y + frame.h <= 0.0 { return; }
            let view = TextView::new(value, size, ink).with_measure(f.measure).h(alignment).max_lines(1);
            let view = if bold { view.bold() } else { view };
            view.draw(p, frame);
        };
        if scroll < HEADER_FRAME.h {
            MusicHeader { frame: self.shifted(HEADER_FRAME), controls: HEADER_CONTROLS.map(|rect| self.shifted(rect)),
                clock: self.shifted(Rect::new(1770.0, 22.0, 110.0, 75.0)), icon_size: 36.0,
                clock_size: theme::size::LABEL }.draw(f, p, self.entry,
                    focus.filter(|key| key.entry == self.entry).map(|key| key.elem), chrome);
        }
        for (elem, icon) in [(TRANSPORT, Icon::Play), (ALBUM_MIX, Icon::InstantMix),
            (ALBUM_SHUFFLE, Icon::Shuffle), (ALBUM_FAVORITE, Icon::FavoriteHeart)] {
            let Some((_, _, rect)) = self.placement(elem) else { continue; };
            if rect.y + rect.h <= 0.0 { continue; }
            let focused = focus == Some(self.key(elem));
            if focused { p.rrect(rect, 7.0, 7.0, theme::JELLYFIN_HEADER_ACTIVE); }
            let size = if elem == TRANSPORT { 42.0 } else { 40.0 };
            let favorite = elem == ALBUM_FAVORITE;
            let ink = if favorite && self.detail.is_some_and(|detail| detail.favorite) { theme::DANGER }
                else { theme::JELLYFIN_CARD_TITLE };
            icons::draw(if favorite && self.favorite_pending { p.alpha(0.5) } else { p },
                icon, Rect::new(rect.cx() - size / 2.0, rect.cy() - size / 2.0, size, size), ink);
            self.stop(f, p, elem, rect);
        }
        let parent = self.detail.map(|detail| &detail.row);
        let source = parent.or_else(|| self.rows.first());
        let aspect = self.detail.and_then(|detail| detail.aspect).unwrap_or(1.0).clamp(0.5, 2.0) as f32;
        let cover = self.shifted(Rect::new(96.0, 113.0, 480.0, (480.0 / aspect).min(720.0)));
        if cover.y + cover.h > 0.0 {
            let artwork = source.filter(|_| show_artwork).map_or("", |row| row.artwork.as_str());
            widgets::card(p, cover, widgets::Art::Jellyfin {
                sid: sid.raw(), key: artwork, res: (480, cover.h as i32), title: self.name,
                fallback: widgets::JellyfinCard::Media { icon: Some(Icon::LibraryMusic), watched: false },
            }, 4.0, false, 1.0, 0.0);
        }
        text(f, self.name, Rect::new(TRACK_X, 113.0, TRACK_WIDTH, 66.0), theme::size::DISPLAY,
            true, HAlign::Left, theme::JELLYFIN_CARD_TITLE);
        if let Some(row) = source {
            text(f, &row.artist, Rect::new(TRACK_X, 187.0, TRACK_WIDTH, 36.0), theme::size::HEADLINE,
                true, HAlign::Left, theme::JELLYFIN_CARD_TITLE);
        }
        if let Some(total) = self.total {
            let count = msg::music_album_track_count(&total.to_string());
            let duration = parent.filter(|row| row.duration_ms > 0).map(|row|
                crate::ui::fmt::dur_short(row.duration_ms.saturating_add(30_000).max(60_000)));
            let meta = duration.map_or_else(|| count.clone(), |duration| format!("{count}    {duration}"));
            text(f, &meta, Rect::new(TRACK_X, 233.0, TRACK_WIDTH, 36.0), theme::size::LABEL,
                false, HAlign::Left, theme::JELLYFIN_CARD_TITLE);
        }
        if let Some(detail) = self.detail.filter(|detail| !detail.genres.is_empty()) {
            text(f, msg::music_genres(), Rect::new(TRACK_X, 518.0, 184.0, 46.0), theme::size::LABEL,
                false, HAlign::Left, theme::JELLYFIN_CARD_TITLE);
            text(f, &detail.genres.join(" · "), Rect::new(TRACK_X + 184.0, 518.0, TRACK_WIDTH - 184.0, 46.0),
                theme::size::LABEL, true, HAlign::Left, theme::JELLYFIN_CARD_TITLE);
        }
        if !status.is_empty() {
            text(f, status, Rect::new(TRACK_X, 455.0, TRACK_WIDTH, 48.0), theme::size::LABEL,
                false, HAlign::Left, theme::JELLYFIN_CARD_TITLE);
        }
        let first = ((scroll - TRACK_TOP) / TRACK_HEIGHT).floor().max(0.0) as usize;
        for (index, row) in self.rows.iter().enumerate().skip(first) {
            let rect = self.track_frame(index);
            if rect.y >= Rect::FULL.h { break; }
            let elem = ROW_BASE + index as u32;
            if focus == Some(self.key(elem)) { p.rrect(rect, 6.0, 6.0, theme::JELLYFIN_HEADER); }
            let number = row.track.map_or(index as i64 + 1, |track| track).to_string();
            let duration = (row.duration_ms > 0).then(|| super::time(row.duration_ms as u64)).unwrap_or_default();
            let label = |value: &str, frame: Rect, alignment, ink| {
                let s = f.measure.fit_line(value, frame.w, theme::size::LABEL, false);
                Label::new(s.as_ptr(), theme::size::LABEL, ink).h(alignment).draw(p, frame);
            };
            label(&number, Rect::new(rect.x, rect.y, 52.0, rect.h), HAlign::Center, theme::JELLYFIN_CARD_TITLE);
            label(&row.name, Rect::new(rect.x + 64.0, rect.y, rect.w - 184.0, rect.h),
                HAlign::Left, theme::JELLYFIN_CARD_TITLE);
            label(&duration, Rect::new(rect.x + rect.w - 112.0, rect.y, 78.0, rect.h),
                HAlign::Right, theme::JELLYFIN_CARD_CAPTION);
            self.stop(f, p, elem, rect);
        }
        if let Some((elem, label)) = self.footer {
            let rect = self.track_frame(self.rows.len());
            if rect.y < Rect::FULL.h {
                if let Ok(label) = std::ffi::CString::new(label) {
                    widgets::Button::new(label.as_ptr(), theme::size::LABEL, rect)
                        .style(widgets::ControlStyle::Keyline).focused(focus == Some(self.key(elem)))
                        .draw(&Env::inert(), p);
                }
                self.stop(f, p, elem, rect);
            }
        }
    }
}

impl<H: AppLike> Focusable<H> for DetailView<'_> {
    fn groups(&self, _: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        let group = |id, kind, len, extent| GroupSpec { id, kind, len, extent,
            seat: Seat::First, reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4], elem: ElemKind::Bare };
        out.push(group(HEADER, GroupKind::Row { wrap: false }, HEADER_KEYS.len(), HEADER_FRAME));
        if !self.rows.is_empty() { out.push(group(TOOLS, GroupKind::Row { wrap: false }, 3 + usize::from(self.detail.is_some()),
            Rect::new(623.0, 298.0, if self.detail.is_some() { 384.0 } else { 288.0 }, 88.0))); }
        let count = self.rows.len() + usize::from(self.footer.is_some());
        if count > 0 {
            out.push(GroupSpec { edge: [EdgeRule::Stop, EdgeRule::Stop, EdgeRule::Stop, EdgeRule::Screen],
                ..group(TRACKS, GroupKind::Column, count, Rect::new(TRACK_X, 0.0, TRACK_WIDTH, Rect::FULL.h)) });
        }
    }

    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        self.placement(*elem).map(|(group, _, _)| group)
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        let Some((group, index, _)) = self.placement(key.elem) else { return Step::Edge; };
        let next = match (group, dir) {
            (HEADER, Dir::Left) => index.checked_sub(1).and_then(|index| HEADER_KEYS.get(index)).copied(),
            (HEADER, Dir::Right) => HEADER_KEYS.get(index + 1).copied(),
            (TOOLS, Dir::Left) if key.elem == ALBUM_MIX => Some(TRANSPORT),
            (TOOLS, Dir::Left) if key.elem == ALBUM_SHUFFLE => Some(ALBUM_MIX),
            (TOOLS, Dir::Left) if key.elem == ALBUM_FAVORITE => Some(ALBUM_SHUFFLE),
            (TOOLS, Dir::Right) if key.elem == TRANSPORT => Some(ALBUM_MIX),
            (TOOLS, Dir::Right) if key.elem == ALBUM_MIX => Some(ALBUM_SHUFFLE),
            (TOOLS, Dir::Right) if key.elem == ALBUM_SHUFFLE && self.detail.is_some() => Some(ALBUM_FAVORITE),
            (TRACKS, Dir::Up) if index > 0 => Some(ROW_BASE + (index - 1) as u32),
            (TRACKS, Dir::Down) if index + 1 < self.rows.len() => Some(ROW_BASE + (index + 1) as u32),
            (TRACKS, Dir::Down) if index < self.rows.len() => self.footer.map(|(elem, _)| elem),
            _ => None,
        };
        next.map_or(Step::Edge, |elem| Step::Move(self.key(elem)))
    }

    fn place(&self, elem: &u32, _: &Cx<'_, H>, _: At) -> Option<Placed> {
        let (_, index, rect) = self.placement(*elem)?;
        Some(Placed { rect, rest_rect: rect, clip: Rect::FULL, index: Some(index as u32) })
    }

    fn reconcile(&self, want: FocusKey<u32>, _: &Cx<'_, H>) -> FocusKey<u32> {
        if self.placement(want.elem).is_some() { want }
        else { self.key(self.selected.filter(|key| self.placement(*key).is_some()).unwrap_or(BACK)) }
    }

    fn seat(&self, group: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(match group {
            TOOLS => TRANSPORT,
            TRACKS => if self.rows.is_empty() { self.footer.map_or(BACK, |(elem, _)| elem) } else { ROW_BASE },
            _ => BACK,
        })
    }
}
