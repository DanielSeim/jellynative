//! Cover grids for the music library's browsable categories.

use super::{AppLike, EntryId, FocusKey, GroupId, Icon, Rect, ServerId, ROW_BASE};
use crate::jf::music::{self, Category};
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

struct GridGeometry {
    x: f32,
    y: f32,
    size: f32,
    pitch_x: f32,
    pitch_y: f32,
}

impl GridGeometry {
    fn frame(&self) -> Rect {
        Rect::new(self.x, self.y, self.size + (COLS - 1) as f32 * self.pitch_x,
            VISIBLE_ROWS as f32 * self.pitch_y)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind { Album, Artist, Playlist, Genre }

impl Kind {
    pub fn from_category(category: Category) -> Option<Self> {
        match category {
            Category::Albums => Some(Self::Album),
            Category::AlbumArtists | Category::Artists => Some(Self::Artist),
            Category::Playlists => Some(Self::Playlist),
            Category::Genres => Some(Self::Genre),
            Category::Suggestions | Category::Tracks => None,
        }
    }

    fn geometry(self) -> GridGeometry {
        // Measured on Jellyfin 10.11.11 with the TV browser layout at 1920 × 1080.
        match self {
            Self::Album => GridGeometry { x: FRAME.x, y: FRAME.y, size: SIZE,
                pitch_x: PITCH_X, pitch_y: PITCH_Y },
            Self::Artist => GridGeometry { x: 76.0, y: 334.0, size: 227.0,
                pitch_x: 285.5, pitch_y: 352.0 },
            Self::Playlist | Self::Genre => GridGeometry { x: 76.0, y: 232.0, size: 240.5,
                pitch_x: 299.0, pitch_y: 365.0 },
        }
    }

    fn tile(self, row: &music::Row) -> MusicTile<'_> {
        let icon = match self {
            Self::Artist => Icon::User,
            Self::Playlist => Icon::LibraryPlaylists,
            Self::Album | Self::Genre => Icon::LibraryMusic,
        };
        MusicTile { row, subtitle: if self == Self::Album { &row.artist } else { "" }, icon }
    }
}

const FOOTER: Rect = Rect::new(790.0, 975.0, 340.0, 55.0);
const STATUS: Rect = Rect::new(280.0, 163.0, 560.0, 42.0);
const CONTENT: GroupId = GroupId(0);

pub(super) struct MusicGrid<'a> {
    pub entry: EntryId,
    pub kind: Kind,
    pub rows: &'a [music::Row],
    pub selected: Option<u32>,
    pub footer: Option<(u32, &'a str)>,
}

impl MusicGrid<'_> {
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
        let geometry = self.kind.geometry();
        let row_len = self.rows.len().saturating_sub(row * COLS).min(COLS);
        let leading = if self.kind == Kind::Playlist {
            (COLS - row_len) as f32 * geometry.pitch_x / 2.0
        } else { 0.0 };
        Rect::new(geometry.x + leading + col as f32 * geometry.pitch_x,
            geometry.y + (row as f32 - self.first_row() as f32) * geometry.pitch_y,
            geometry.size, geometry.size)
    }

    fn cell_hit(&self, index: usize) -> Rect {
        let card = self.cell(index);
        Rect::new(card.x, card.y, card.w, self.kind.geometry().pitch_y - 15.0)
    }

    pub(super) fn draw<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, painter: Painter,
        sid: ServerId, show_artwork: bool, status: &str) {
        TextView::new(status, theme::size::JELLYFIN_CARD_TITLE, theme::JELLYFIN_CARD_TITLE)
            .with_measure(f.measure).h(HAlign::Center).max_lines(1).draw(painter, STATUS);
        let first = self.first_row() * COLS;
        let last = (first + VISIBLE_ROWS * COLS).min(self.rows.len());
        for index in first..last {
            let row = &self.rows[index];
            let key = self.key(ROW_BASE + index as u32);
            let focused = f.focus.current == Some(key);
            let card = self.cell(index);
            self.kind.tile(row).draw(f, painter, card, sid, show_artwork, focused);
            let rect = self.cell_hit(index);
            f.stop(painter, Stop { key, rect, rest_rect: rect, clip: self.kind.geometry().frame(),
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
    Kind::Album.tile(row).draw(f, painter, card, sid, show_artwork, focused);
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

impl<H: AppLike> Focusable<H> for MusicGrid<'_> {
    fn groups(&self, _: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        let len = self.rows.len() + usize::from(self.footer.is_some());
        if len == 0 { return; }
        out.push(GroupSpec { id: CONTENT, kind: GroupKind::Grid { cols: COLS, holes: &[] },
            // The form already retains the selected card. The focus engine remembers the same
            // group across category changes, where an old card or footer key may be invalid.
            seat: Seat::First, reachable: AxisMask::VERTICAL, edge: [EdgeRule::Stop; 4],
            extent: self.kind.geometry().frame(), len, elem: ElemKind::Bare });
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
            return Some(Placed { rect, rest_rect: rect, clip: self.kind.geometry().frame(), index: Some(index as u32) });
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
    fn the_same_grid_positions_artists_genres_and_centered_playlists() {
        let row = music::Row { id: 1, name: String::new(), artwork: String::new(),
            artist: String::new(), album: String::new(), duration_ms: 0, disc: None, track: None, position: 0 };
        let rows = [row];
        let mut grid = MusicGrid { entry: EntryId(1), kind: Kind::Artist, rows: &rows,
            selected: Some(ROW_BASE), footer: None };
        assert_eq!(grid.cell(0), Rect::new(76.0, 334.0, 227.0, 227.0));
        grid.kind = Kind::Genre;
        assert_eq!(grid.cell(0), Rect::new(76.0, 232.0, 240.5, 240.5));
        grid.kind = Kind::Playlist;
        assert_eq!(grid.cell(0), Rect::new(823.5, 232.0, 240.5, 240.5));
    }

    #[test]
    fn the_grid_shows_the_selected_card_and_preserves_a_full_preceding_row() {
        let row = music::Row { id: 1, name: String::new(), artwork: String::new(),
            artist: String::new(), album: String::new(), duration_ms: 0, disc: None, track: None, position: 0 };
        let rows = vec![row; 17];
        let mut grid = MusicGrid { entry: EntryId(1), kind: Kind::Album, rows: &rows, selected: Some(ROW_BASE), footer: None };
        assert_eq!(grid.cell(0), Rect::new(54.0, 231.0, 279.0, 279.0));
        assert_eq!(grid.cell(5).x + SIZE, FRAME.x + FRAME.w);
        assert_eq!(grid.cell(6).y, FRAME.y + PITCH_Y);
        grid.selected = Some(ROW_BASE + 16);
        assert_eq!(grid.first_row(), 1);
        assert_eq!(grid.cell(6).y, FRAME.y);
        assert_eq!(grid.cell(16).y, FRAME.y + PITCH_Y);
    }
}
