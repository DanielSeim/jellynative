//! Jellyfin TV album and playlist details with native artwork and scrollable tracks.

use super::{AppLike, EntryId, FocusKey, GroupId, Icon, Rect, ServerId, ALBUM_FAVORITE, ALBUM_MIX, ALBUM_SHUFFLE, ALBUM_MORE, ROW_BASE, TRANSPORT};
use super::library_tabs::{MusicHeader, BACK, HEADER_KEYS};
use crate::jf::music::{TrackListDetail, Row};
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
const MENU: GroupId = GroupId(3);
pub(super) const MENU_QUEUE: u32 = super::BAND - 13;
pub(super) const MENU_NEXT: u32 = super::BAND - 14;
pub(super) const MENU_ARTIST: u32 = super::BAND - 15;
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
    pub detail: Option<&'a TrackListDetail>,
    pub favorite_pending: bool,
    pub playlist: bool,
    pub more_open: bool,
    pub player_available: bool,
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

    fn track_top(&self) -> f32 { if self.playlist { 519.65 } else { TRACK_TOP } }
    fn track_height(&self) -> f32 { if self.playlist { 121.5 } else { TRACK_HEIGHT } }

    fn scroll(&self) -> f32 {
        let index = self.selected.and_then(|elem| {
            if self.footer.is_some_and(|(key, _)| key == elem) { Some(self.rows.len()) }
            else { self.index(elem) }
        });
        index.map_or(0.0, |index| (self.track_top() + (index + 1) as f32 * self.track_height() - (Rect::FULL.h - 18.0)).max(0.0))
    }

    fn shifted(&self, rect: Rect) -> Rect { Rect::new(rect.x, rect.y - self.scroll(), rect.w, rect.h) }

    fn track_frame(&self, index: usize) -> Rect {
        self.shifted(Rect::new(TRACK_X, self.track_top() + index as f32 * self.track_height(), TRACK_WIDTH, self.track_height()))
    }

    pub(super) fn commands(&self) -> impl Iterator<Item = u32> {
        [self.player_available.then_some(MENU_QUEUE), self.player_available.then_some(MENU_NEXT),
            self.detail.filter(|_| !self.playlist).and_then(|detail| detail.artist.as_ref()).map(|_| MENU_ARTIST)]
            .into_iter().flatten()
    }

    fn menu_frame(&self, index: usize) -> Rect {
        let count = self.commands().count();
        let height = 77.0;
        Rect::new(778.75, (Rect::FULL.h - count as f32 * height) / 2.0 + index as f32 * height, 362.5, height)
    }

    fn placement(&self, elem: u32) -> Option<(GroupId, usize, Rect)> {
        if self.more_open {
            let index = self.commands().position(|key| key == elem)?;
            return Some((MENU, index, self.menu_frame(index)));
        }
        if let Some(index) = self.index(elem) { return Some((TRACKS, index, self.track_frame(index))); }
        if self.footer.is_some_and(|(key, _)| key == elem) {
            return Some((TRACKS, self.rows.len(), self.track_frame(self.rows.len())));
        }
        if let Some(index) = HEADER_KEYS.iter().position(|&key| key == elem) {
            return Some((HEADER, index, self.shifted(HEADER_CONTROLS[index])));
        }
        let index = self.tool_keys().position(|key| key == elem)?;
        let top = if self.playlist { 244.58 } else { 298.0 };
        let rect = Rect::new(623.0 + index as f32 * 96.2, top, 96.2, 88.0);
        Some((TOOLS, index, self.shifted(rect)))
    }

    fn tool_keys(&self) -> impl Iterator<Item = u32> {
        let playable = !self.rows.is_empty();
        [playable.then_some(TRANSPORT), (playable && !self.playlist).then_some(ALBUM_MIX),
            playable.then_some(ALBUM_SHUFFLE), (playable && self.detail.is_some()).then_some(ALBUM_FAVORITE),
            (playable && self.detail.is_some() && self.commands().next().is_some()).then_some(ALBUM_MORE)]
            .into_iter().flatten()
    }

    pub(super) fn links(&self, out: &mut Vec<Link>) {
        if self.more_open { return; }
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
        if self.more_open {
            let back = Rect::new(30.0, 29.0, 56.0, 56.0);
            icons::draw(p, Icon::ChevronLeft, back.inset(12.0), theme::JELLYFIN_CARD_TITLE);
            self.stop(f, p, super::BACK, back);
            for (index, elem) in self.commands().enumerate() {
                let rect = self.menu_frame(index);
                if focus == Some(self.key(elem)) { p.rrect(rect, 6.0, 6.0, theme::JELLYFIN_HEADER_ACTIVE); }
                let (label, icon) = match elem {
                    MENU_QUEUE => (msg::music_add_to_queue(), Icon::LibraryPlaylists),
                    MENU_NEXT => (msg::music_play_next(), Icon::LibraryPlaylists),
                    _ => (msg::music_view_album_artist(), Icon::User),
                };
                icons::draw(p, icon, Rect::new(rect.x + 20.0, rect.cy() - 15.0, 30.0, 30.0), theme::JELLYFIN_CARD_TITLE);
                let label = f.measure.fit_line(label, rect.w - 76.0, theme::size::LABEL, false);
                Label::new(label.as_ptr(), theme::size::LABEL, theme::JELLYFIN_CARD_TITLE)
                    .draw(p, Rect::new(rect.x + 65.0, rect.y, rect.w - 76.0, rect.h));
                self.stop(f, p, elem, rect);
            }
            return;
        }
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
            (ALBUM_SHUFFLE, Icon::Shuffle), (ALBUM_FAVORITE, Icon::FavoriteHeart), (ALBUM_MORE, Icon::MoreVertical)] {
            let Some((_, _, rect)) = self.placement(elem) else { continue; };
            if rect.y + rect.h <= 0.0 { continue; }
            let focused = focus == Some(self.key(elem));
            if focused {
                let frame = if self.playlist { Rect::new(rect.x - 9.6, rect.y - 8.8, rect.w + 19.2, rect.h + 17.6) } else { rect };
                p.rrect(frame, 7.0, 7.0, theme::JELLYFIN_HEADER_ACTIVE);
            }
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
        if let Some(row) = source.filter(|_| !self.playlist) {
            text(f, &row.artist, Rect::new(TRACK_X, 187.0, TRACK_WIDTH, 36.0), theme::size::HEADLINE,
                true, HAlign::Left, theme::JELLYFIN_CARD_TITLE);
        }
        if let Some(total) = self.total {
            let count = msg::music_album_track_count(&total.to_string());
            let duration = parent.filter(|row| row.duration_ms > 0).map(|row|
                crate::ui::fmt::dur_short(row.duration_ms.saturating_add(30_000).max(60_000)));
            let meta = duration.map_or_else(|| count.clone(), |duration| format!("{count}    {duration}"));
            text(f, &meta, Rect::new(TRACK_X, if self.playlist { 179.0 } else { 233.0 }, TRACK_WIDTH, 36.0), theme::size::LABEL,
                false, HAlign::Left, theme::JELLYFIN_CARD_TITLE);
        }
        if let Some(detail) = self.detail.filter(|detail| !detail.genres.is_empty()) {
            text(f, msg::music_genres(), Rect::new(TRACK_X, if self.playlist { 465.0 } else { 518.0 }, 184.0, 46.0), theme::size::LABEL,
                false, HAlign::Left, theme::JELLYFIN_CARD_TITLE);
            text(f, &detail.genres.join(" · "), Rect::new(TRACK_X + 184.0, if self.playlist { 465.0 } else { 518.0 }, TRACK_WIDTH - 184.0, 46.0),
                theme::size::LABEL, true, HAlign::Left, theme::JELLYFIN_CARD_TITLE);
        }
        if !status.is_empty() {
            text(f, status, Rect::new(TRACK_X, 455.0, TRACK_WIDTH, 48.0), theme::size::LABEL,
                false, HAlign::Left, theme::JELLYFIN_CARD_TITLE);
        }
        let first = ((scroll - self.track_top()) / self.track_height()).floor().max(0.0) as usize;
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
            let offset = if self.playlist {
                let art = if show_artwork { row.artwork.as_str() } else { "" };
                widgets::card(p, Rect::new(rect.x + 13.5, rect.y + 6.75, 108.0, 108.0),
                    widgets::Art::Jellyfin { sid: sid.raw(), key: art, res: (108, 108), title: &row.name,
                        fallback: widgets::JellyfinCard::Media { icon: Some(Icon::LibraryMusic), watched: false } },
                    0.0, false, 1.0, 0.0);
                142.0
            } else {
                label(&number, Rect::new(rect.x, rect.y, 52.0, rect.h), HAlign::Center, theme::JELLYFIN_CARD_TITLE);
                64.0
            };
            label(&row.name, Rect::new(rect.x + offset, rect.y, rect.w - offset - 120.0, rect.h),
                HAlign::Left, if self.playlist { theme::JELLYFIN_CARD_CAPTION } else { theme::JELLYFIN_CARD_TITLE });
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
        if self.more_open {
            out.push(group(MENU, GroupKind::Column, self.commands().count(), Rect::FULL));
            return;
        }
        let tool_count = self.tool_keys().count();
        out.push(group(HEADER, GroupKind::Row { wrap: false }, HEADER_KEYS.len(), HEADER_FRAME));
        if !self.rows.is_empty() { out.push(group(TOOLS, GroupKind::Row { wrap: false }, tool_count,
            Rect::new(623.0, if self.playlist { 244.58 } else { 298.0 }, 96.2 * tool_count as f32, 88.0))); }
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
            (TOOLS, Dir::Left) => index.checked_sub(1).and_then(|index| self.tool_keys().nth(index)),
            (TOOLS, Dir::Right) => self.tool_keys().nth(index + 1),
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
        if self.more_open { return self.key(if self.commands().any(|key| key == want.elem) { want.elem } else { self.commands().next().unwrap_or(ALBUM_MORE) }); }
        if self.placement(want.elem).is_some() { want }
        else { self.key(self.selected.filter(|key| self.placement(*key).is_some()).unwrap_or(BACK)) }
    }

    fn seat(&self, group: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(match group {
            MENU => self.commands().next().unwrap_or(ALBUM_MORE),
            TOOLS => TRANSPORT,
            TRACKS => if self.rows.is_empty() { self.footer.map_or(BACK, |(elem, _)| elem) } else { ROW_BASE },
            _ => BACK,
        })
    }
}
