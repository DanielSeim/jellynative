//! A bounded viewport of the ordered native music queue.

use super::{BAND, Icon, PLAYER_TYPE};
use crate::catalog::ServerId;
use crate::player::music::View;
use crate::screens::registry::PlayerLike;
use crate::ui::label::HAlign;
use crate::ui::screen::{Activate, Dir, DrawFrame, Hover, Stop};
use crate::ui::text_view::TextView;
use crate::ui::{icons, theme, widgets, Painter, Rect};
use nj_machine::machine::{Canon, EntryId, FocusKey};

const ELEM_BASE: u32 = 0x0010_0000;
const ELEM_END: u32 = BAND - 16;
const ROW_H: f32 = 121.5;
const VISIBLE: usize = 3;

#[derive(Default)]
pub(super) struct QueuePanel {
    revision: u64,
    len: usize,
    current: usize,
    top: usize,
    visible: Vec<crate::jf::music::Row>,
}

impl QueuePanel {
    pub(super) const FRAME: Rect = Rect::new(63.4, 721.5, 1793.3, 358.5);

    pub(super) fn len(&self) -> usize { self.len }

    pub(super) fn index(elem: u32) -> Option<usize> {
        (ELEM_BASE..ELEM_END).contains(&elem).then(|| (elem - ELEM_BASE) as usize)
    }

    pub(super) fn contains(&self, elem: u32) -> bool {
        Self::index(elem).is_some_and(|index| index < self.len)
    }

    fn elem(index: usize) -> u32 { ELEM_BASE + index as u32 }

    pub(super) fn seat(&self) -> u32 { Self::elem(self.current) }

    pub(super) fn selection(&self, elem: u32) -> Option<(u64, usize)> {
        let index = Self::index(elem)?;
        (index < self.len).then_some((self.revision, index))
    }

    pub(super) fn neighbour(&self, elem: u32, dir: Dir) -> Option<u32> {
        let index = Self::index(elem)?;
        let next = match dir {
            Dir::Up => index.checked_sub(1)?,
            Dir::Down => index + 1,
            _ => return None,
        };
        (next < self.len).then(|| Self::elem(next))
    }

    pub(super) fn place(&self, elem: u32) -> Option<Rect> {
        let index = Self::index(elem)?;
        (index < self.len).then(|| Self::row_rect((index as i64 - self.top as i64) as f32))
    }

    fn row_rect(offset: f32) -> Rect {
        Rect::new(Self::FRAME.x, Self::FRAME.y + offset * ROW_H, Self::FRAME.w, ROW_H)
    }

    pub(super) fn sync(&mut self, view: Option<View<'_>>, focus: Option<usize>) -> bool {
        let Some(view) = view.filter(|view| !view.snapshot.queue.loading) else {
            if self.len == 0 { return false; }
            *self = Self::default();
            return true;
        };
        let len = view.snapshot.queue.len.min((ELEM_END - ELEM_BASE) as usize);
        let current = view.snapshot.queue.index.saturating_sub(1).min(len.saturating_sub(1));
        let target = focus.filter(|index| *index < len).unwrap_or(current);
        let top = self.top.clamp(target.saturating_sub(VISIBLE - 1), target).min(len.saturating_sub(VISIBLE));
        let shifted = self.revision != view.revision || self.top != top || self.len != len;
        let redraw = shifted || self.current != current;
        if shifted {
            self.visible.clear();
            self.visible.extend((top..(top + VISIBLE).min(len)).filter_map(|index| view.row_at(index).cloned()));
            self.revision = view.revision;
            self.top = top;
            self.len = len;
        }
        self.current = current;
        redraw
    }

    pub(super) fn draw<H: PlayerLike>(&self, f: &mut DrawFrame<'_, '_, H>, p: Painter, entry: EntryId, sid: ServerId) {
        for (offset, row) in self.visible.iter().enumerate() {
            let index = self.top + offset;
            let key = FocusKey { entry, elem: Self::elem(index) };
            let rect = Self::row_rect(offset as f32);
            if f.focus.current == Some(key) { p.rrect(rect, 0.0, 0.0, theme::JELLYFIN_HEADER); }
            let image = Rect::new(rect.x + 13.5, rect.y + 6.75, 108.0, 108.0);
            if index == self.current {
                icons::draw(p, Icon::PlayingBars, Rect::new(image.cx() - 17.0, image.cy() - 17.0, 34.0, 34.0),
                    theme::JELLYFIN_CARD_TITLE);
            } else if !row.artwork.is_empty() {
                let art = widgets::Art::Jellyfin { sid: sid.raw(), key: &row.artwork, res: (108, 108), title: &row.name,
                    fallback: widgets::JellyfinCard::Media { icon: Some(Icon::LibraryMusic), watched: false } };
                widgets::card(p, image, art, 4.0, false, 1.0, 0.0);
            }
            let y = rect.cy() - 14.0;
            TextView::new(&row.name, PLAYER_TYPE, theme::JELLYFIN_CARD_TITLE)
                .with_measure(f.measure).max_lines(1).break_long_words()
                .draw(p, Rect::new(rect.x + 142.0, y, rect.w - 258.0, 36.0));
            if let Ok(duration) = u64::try_from(row.duration_ms) {
                if duration != 0 {
                    TextView::new(&super::time(duration), PLAYER_TYPE, theme::JELLYFIN_CARD_CAPTION)
                        .with_measure(f.measure).h(HAlign::Right).max_lines(1)
                        .draw(p, Rect::new(rect.x + rect.w - 120.0, y, 87.0, 36.0));
                }
            }
            f.stop(p, Stop { key, rect, rest_rect: rect, clip: Self::FRAME, hover: Hover::Focus, activate: Activate::Direct });
        }
    }

    pub(super) fn write(&self, c: &mut Canon) {
        c.u64(self.top as u64).u64(self.len as u64).u64(self.current as u64).u64(self.revision);
    }
}
