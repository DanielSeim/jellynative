//! Square artwork results for the music library's Albums tab.

use super::{AppLike, EntryId, FocusKey, GroupId, Icon, Rect, ServerId, ROW_BASE};
use crate::jf::music;
use crate::ui::label::HAlign;
use crate::ui::screen::{Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable,
    GroupKind, GroupSpec, Hover, Placed, Seat, Step, Stop};
use crate::ui::text_view::TextView;
use crate::ui::{card_row, poster_grid, theme, widgets, Env, Painter, View};
use nj_machine::machine::Cx;

const COLS: usize = 6;
const VISIBLE_ROWS: usize = 2;
const SIZE: f32 = 279.0;
const PITCH_X: f32 = 307.0;
const PITCH_Y: f32 = 356.0;
const FRAME: Rect = Rect::new(54.0, 231.0, SIZE + (COLS - 1) as f32 * PITCH_X, 2.0 * PITCH_Y);
const FOOTER: Rect = Rect::new(790.0, 975.0, 340.0, 55.0);
const STATUS: Rect = Rect::new(280.0, 163.0, 560.0, 42.0);
const CONTENT: GroupId = GroupId(0);

pub(super) struct AlbumGrid<'a> {
    pub entry: EntryId,
    pub rows: &'a [music::Row],
    pub selected: Option<u32>,
    pub footer: Option<(u32, &'a str)>,
}

impl AlbumGrid<'_> {
    fn index(&self, elem: u32) -> Option<usize> {
        let index = elem.checked_sub(ROW_BASE)? as usize;
        (index < self.rows.len()).then_some(index)
    }

    fn key(&self, elem: u32) -> FocusKey<u32> {
        FocusKey { entry: self.entry, elem }
    }

    fn selection(&self) -> Option<usize> {
        let selected = self.selected?;
        if self.footer.is_some_and(|(elem, _)| elem == selected) {
            self.rows.len().checked_sub(1)
        } else {
            self.index(selected)
        }
    }

    fn first_row(&self) -> usize {
        self.selection().unwrap_or(0).div_euclid(COLS).saturating_sub(VISIBLE_ROWS - 1)
    }

    fn cell(&self, index: usize) -> Rect {
        let col = index % COLS;
        let row = index / COLS;
        Rect::new(FRAME.x + col as f32 * PITCH_X,
            FRAME.y + (row as f32 - self.first_row() as f32) * PITCH_Y, SIZE, SIZE)
    }

    fn cell_hit(&self, index: usize) -> Rect {
        let card = self.cell(index);
        Rect::new(card.x, card.y, card.w, PITCH_Y - 15.0)
    }

    pub(super) fn draw<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, painter: Painter,
        sid: ServerId, show_artwork: bool, status: &str) {
        TextView::new(status, theme::size::JELLYFIN_CARD_TITLE, theme::JELLYFIN_CARD_TITLE)
            .with_measure(f.measure).h(HAlign::Center).max_lines(1).draw(painter, STATUS);
        let first = self.first_row() * COLS;
        let last = (first + VISIBLE_ROWS * COLS).min(self.rows.len());
        for index in first..last {
            let album = &self.rows[index];
            let key = self.key(ROW_BASE + index as u32);
            let focused = f.focus.current == Some(key);
            let card = self.cell(index);
            draw_music_tile(f, painter, card, sid, album, show_artwork, focused);
            let rect = self.cell_hit(index);
            f.stop(painter, Stop { key, rect, rest_rect: rect, clip: FRAME,
                hover: Hover::Focus, activate: Activate::Direct });
        }
        if let Some((elem, label)) = self.footer {
            let key = self.key(elem);
            if let Ok(label) = std::ffi::CString::new(label) {
                widgets::Button::new(label.as_ptr(), theme::size::JELLYFIN_CARD_TITLE, FOOTER)
                    .style(widgets::ControlStyle::Keyline).focused(f.focus.current == Some(key))
                    .draw(&Env::inert(), painter);
            }
            f.stop(painter, Stop { key, rect: FOOTER, rest_rect: FOOTER, clip: Rect::FULL,
                hover: Hover::Focus, activate: Activate::Direct });
        }
    }
}

pub(super) fn draw_music_tile<H: AppLike>(f: &DrawFrame<'_, '_, H>, painter: Painter,
    card: Rect, sid: ServerId, row: &music::Row, show_artwork: bool, focused: bool) {
    MusicTile { row, subtitle: &row.artist, icon: Icon::LibraryMusic }
        .draw(f, painter, card, sid, show_artwork, focused);
}

pub(super) struct MusicTile<'a> {
    pub row: &'a music::Row,
    pub subtitle: &'a str,
    pub icon: Icon,
}

impl MusicTile<'_> {
    pub fn draw<H: AppLike>(&self, f: &DrawFrame<'_, '_, H>, painter: Painter, card: Rect,
        sid: ServerId, show_artwork: bool, focused: bool) {
        let art = widgets::Art::Jellyfin {
            sid: sid.raw(), key: if show_artwork { &self.row.artwork } else { "" },
            res: (card.w as i32, card.h as i32), title: &self.row.name,
            fallback: widgets::JellyfinCard::Media { icon: Some(self.icon), watched: false },
        };
        let scale = if focused { 1.035 } else { 1.0 };
        widgets::card(painter, card, art, 4.0, focused, scale, f32::from(focused));
        card_row::draw_tile_labels(painter, card.scaled(scale), scale,
            &self.row.name, self.subtitle, true, f.measure);
    }
}

impl<H: AppLike> Focusable<H> for AlbumGrid<'_> {
    fn groups(&self, _: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        let len = self.rows.len() + usize::from(self.footer.is_some());
        if len == 0 { return; }
        out.push(GroupSpec { id: CONTENT, kind: GroupKind::Grid { cols: COLS, holes: &[] },
            seat: Seat::RememberedFirst, reachable: AxisMask::VERTICAL, edge: [EdgeRule::Stop; 4],
            extent: FRAME, len, elem: ElemKind::Bare });
    }

    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        (self.index(*elem).is_some() || self.footer.is_some_and(|(key, _)| key == *elem)).then_some(CONTENT)
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        if let Some(index) = self.index(key.elem) {
            if let Some(next) = poster_grid::neighbour(index, self.rows.len(), COLS, dir) {
                return Step::Move(self.key(ROW_BASE + next as u32));
            }
            if dir == Dir::Down {
                if let Some((elem, _)) = self.footer { return Step::Move(self.key(elem)); }
            }
        } else if dir == Dir::Up && self.footer.is_some_and(|(elem, _)| elem == key.elem)
            && !self.rows.is_empty()
        {
            return Step::Move(self.key(ROW_BASE + self.rows.len() as u32 - 1));
        }
        Step::Edge
    }

    fn place(&self, elem: &u32, _: &Cx<'_, H>, _: At) -> Option<Placed> {
        if let Some(index) = self.index(*elem) {
            let rect = self.cell_hit(index);
            return Some(Placed { rect, rest_rect: rect, clip: FRAME, index: Some(index as u32) });
        }
        self.footer.filter(|(key, _)| key == elem).map(|_| Placed {
            rect: FOOTER, rest_rect: FOOTER, clip: Rect::FULL, index: Some(self.rows.len() as u32),
        })
    }

    fn reconcile(&self, want: FocusKey<u32>, cx: &Cx<'_, H>) -> FocusKey<u32> {
        if self.group_of(&want.elem, cx).is_some() { want } else {
            self.key(self.selected.unwrap_or(ROW_BASE))
        }
    }

    fn seat(&self, _: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(self.selected.unwrap_or(ROW_BASE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_shows_the_selected_card_and_preserves_a_full_preceding_row() {
        let row = music::Row { id: 1, name: String::new(), artwork: String::new(),
            artist: String::new(), album: String::new(), duration_ms: 0, disc: None, track: None, position: 0 };
        let rows = vec![row; 17];
        let mut grid = AlbumGrid { entry: EntryId(1), rows: &rows, selected: Some(ROW_BASE), footer: None };
        assert_eq!(grid.cell(0), Rect::new(54.0, 231.0, 279.0, 279.0));
        assert_eq!(grid.cell(5).x + SIZE, FRAME.x + FRAME.w);
        assert_eq!(grid.cell(6).y, FRAME.y + PITCH_Y);
        grid.selected = Some(ROW_BASE + 16);
        assert_eq!(grid.first_row(), 1);
        assert_eq!(grid.cell(6).y, FRAME.y);
        assert_eq!(grid.cell(16).y, FRAME.y + PITCH_Y);
    }
}
