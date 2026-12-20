//! Cover grids for the music library's browsable categories.

use super::{AppLike, EntryId, FocusKey, GroupId, Icon, Rect, ServerId, ROW_BASE};
use crate::jf::music::{self, Category};
use crate::ui::label::{HAlign, Label};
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
    cols: usize,
    visible_rows: usize,
}

impl GridGeometry {
    fn frame(&self) -> Rect {
        Rect::new(self.x, self.y, self.size + (self.cols - 1) as f32 * self.pitch_x,
            self.visible_rows as f32 * self.pitch_y)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind { Album, Artist, ArtistCard, ArtistList, Playlist, Genre }

#[derive(Clone, Copy, Default, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum ArtistView { List = 0, #[default] Poster = 1, PosterCard = 2 }

impl ArtistView {
    pub const ALL: [Self; 3] = [Self::List, Self::Poster, Self::PosterCard];

    pub fn kind(self) -> Kind {
        match self { Self::List => Kind::ArtistList, Self::Poster => Kind::Artist, Self::PosterCard => Kind::ArtistCard }
    }
}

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
                pitch_x: PITCH_X, pitch_y: PITCH_Y, cols: COLS, visible_rows: VISIBLE_ROWS },
            Self::Artist => GridGeometry { x: 76.0, y: 334.0, size: 227.0,
                pitch_x: 285.5, pitch_y: 352.0, cols: COLS, visible_rows: VISIBLE_ROWS },
            Self::ArtistCard => GridGeometry { x: 76.0, y: 334.0, size: 227.0,
                pitch_x: 285.5, pitch_y: 335.0, cols: COLS, visible_rows: VISIBLE_ROWS },
            Self::ArtistList => GridGeometry { x: 63.0, y: 310.0, size: 1713.0,
                pitch_x: 0.0, pitch_y: 121.5, cols: 1, visible_rows: 5 },
            Self::Playlist | Self::Genre => GridGeometry { x: 76.0, y: 232.0, size: 240.5,
                pitch_x: 299.0, pitch_y: 365.0, cols: COLS, visible_rows: VISIBLE_ROWS },
        }
    }

    fn tile(self, row: &music::Row) -> MusicTile<'_> {
        let icon = match self {
            Self::Artist | Self::ArtistCard | Self::ArtistList => Icon::User,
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
    pub artist_count: Option<(usize, usize)>,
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
        let geometry = self.kind.geometry();
        self.selection().unwrap_or(0).div_euclid(geometry.cols).saturating_sub(geometry.visible_rows - 1)
    }

    fn cell(&self, index: usize) -> Rect {
        let geometry = self.kind.geometry();
        let col = index % geometry.cols;
        let row = index / geometry.cols;
        let row_len = self.rows.len().saturating_sub(row * geometry.cols).min(geometry.cols);
        let leading = if self.kind == Kind::Playlist {
            (COLS - row_len) as f32 * geometry.pitch_x / 2.0
        } else { 0.0 };
        Rect::new(geometry.x + leading + col as f32 * geometry.pitch_x,
            geometry.y + (row as f32 - self.first_row() as f32) * geometry.pitch_y,
            geometry.size, if self.kind == Kind::ArtistList { geometry.pitch_y } else { geometry.size })
    }

    fn clip(&self) -> Rect {
        let frame = self.kind.geometry().frame();
        if self.kind == Kind::ArtistCard {
            Rect::new(frame.x - 13.0, frame.y - 13.0, frame.w + 26.0, frame.h + 13.0)
        } else { frame }
    }

    fn cell_hit(&self, index: usize) -> Rect {
        let card = self.cell(index);
        match self.kind {
            Kind::ArtistList => card,
            Kind::ArtistCard => Rect::new(card.x - 13.0, card.y - 13.0, card.w + 26.0, 314.0),
            _ => Rect::new(card.x, card.y, card.w, self.kind.geometry().pitch_y - 15.0),
        }
    }

    pub(super) fn draw<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, painter: Painter,
        sid: ServerId, show_artwork: bool, status: &str) {
        TextView::new(status, theme::size::JELLYFIN_CARD_TITLE, theme::JELLYFIN_CARD_TITLE)
            .with_measure(f.measure).h(HAlign::Center).max_lines(1).draw(painter, STATUS);
        let geometry = self.kind.geometry();
        let first = self.first_row() * geometry.cols;
        let last = (first + geometry.visible_rows * geometry.cols).min(self.rows.len());
        for index in first..last {
            let row = &self.rows[index];
            let key = self.key(ROW_BASE + index as u32);
            let focused = f.focus.current == Some(key);
            let card = self.cell(index);
            let tile = self.kind.tile(row);
            let rect = self.cell_hit(index);
            match self.kind {
                Kind::ArtistList => tile.draw_list(f, painter, rect, sid, show_artwork, focused),
                Kind::ArtistCard => tile.draw_poster_card(f, painter, card, rect, sid, show_artwork, focused),
                _ => tile.draw(f, painter, card, sid, show_artwork, focused),
            }
            f.stop(painter, Stop { key, rect, rest_rect: rect, clip: self.clip(),
                hover: Hover::Focus, activate: Activate::Direct });
        }
        if let Some((loaded, total)) = self.artist_count.filter(|_| self.footer.is_none() && last == self.rows.len()) {
            let rows = (last.saturating_sub(first)).div_ceil(geometry.cols);
            let y = geometry.y + rows as f32 * geometry.pitch_y
                + if self.kind == Kind::ArtistList { 26.0 } else { 0.0 };
            if y + 42.0 <= Rect::FULL.h {
                let count = nj_platform::i18n::msg::music_artist_range(&usize::from(loaded > 0).to_string(), &loaded.to_string(), &total.to_string());
                let frame = Rect::new(790.0, y, 340.0, 42.0);
                let label = f.measure.fit_line(&count, frame.w, theme::size::JELLYFIN_CARD_TITLE, false);
                Label::new(label.as_ptr(), theme::size::JELLYFIN_CARD_TITLE, theme::JELLYFIN_CARD_TITLE)
                    .h(HAlign::Center).draw(painter, frame);
            }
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
        let art = self.art(card, sid, show_artwork);
        let scale = if focused { 1.035 } else { 1.0 };
        widgets::card(painter, card, art, 4.0, focused, scale, f32::from(focused));
        card_row::draw_tile_labels(painter, card.scaled(scale), scale,
            &self.row.name, self.subtitle, true, f.measure);
    }

    fn art(&self, card: Rect, sid: ServerId, show_artwork: bool) -> widgets::Art<'_> {
        widgets::Art::Jellyfin {
            sid: sid.raw(), key: if show_artwork { &self.row.artwork } else { "" },
            res: (card.w as i32, card.h as i32), title: &self.row.name,
            fallback: widgets::JellyfinCard::Media { icon: Some(self.icon), watched: false },
        }
    }

    fn draw_list<H: AppLike>(&self, f: &DrawFrame<'_, '_, H>, painter: Painter, rect: Rect,
        sid: ServerId, show_artwork: bool, focused: bool) {
        if focused { painter.rrect(rect, 5.0, 5.0, theme::JELLYFIN_HEADER); }
        let card = Rect::new(rect.x + 13.5, rect.y + 6.75, 108.0, 108.0);
        widgets::card(painter, card, self.art(card, sid, show_artwork), 4.0, false, 1.0, 0.0);
        let label = Rect::new(card.x + card.w + 20.0, rect.y, rect.w - 245.0, rect.h);
        let text = f.measure.fit_line(&self.row.name, label.w, theme::size::JELLYFIN_CARD_TITLE, false);
        Label::new(text.as_ptr(), theme::size::JELLYFIN_CARD_TITLE, theme::JELLYFIN_CARD_TITLE).draw(painter, label);
        if self.row.duration_ms > 0 {
            let duration = crate::ui::fmt::dur_short(self.row.duration_ms);
            let duration_frame = Rect::new(rect.x + rect.w - 200.0, rect.y, 166.0, rect.h);
            let text = f.measure.fit_line(&duration, duration_frame.w, theme::size::JELLYFIN_CARD_TITLE, false);
            Label::new(text.as_ptr(), theme::size::JELLYFIN_CARD_TITLE, theme::JELLYFIN_CARD_CAPTION)
                .h(HAlign::Right).draw(painter, duration_frame);
        }
    }

    fn draw_poster_card<H: AppLike>(&self, f: &DrawFrame<'_, '_, H>, painter: Painter, card: Rect,
        panel: Rect, sid: ServerId, show_artwork: bool, focused: bool) {
        painter.rrect(panel, 19.0, 19.0, theme::JELLYFIN_HEADER);
        widgets::card(painter, card, self.art(card, sid, show_artwork), 4.0, focused, 1.0, f32::from(focused));
        let label = Rect::new(card.x + 21.0, card.y + card.h + 6.0, card.w - 32.0, 48.0);
        let text = f.measure.fit_line(&self.row.name, label.w, theme::size::JELLYFIN_CARD_TITLE, false);
        Label::new(text.as_ptr(), theme::size::JELLYFIN_CARD_TITLE, theme::JELLYFIN_CARD_TITLE).draw(painter, label);
    }
}

impl<H: AppLike> Focusable<H> for MusicGrid<'_> {
    fn groups(&self, _: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        let len = self.rows.len() + usize::from(self.footer.is_some());
        if len == 0 { return; }
        out.push(GroupSpec { id: CONTENT, kind: GroupKind::Grid { cols: self.kind.geometry().cols, holes: &[] },
            // The form already retains the selected card. The focus engine remembers the same
            // group across category changes, where an old card or footer key may be invalid.
            seat: Seat::First, reachable: AxisMask::VERTICAL, edge: [EdgeRule::Stop; 4],
            extent: self.clip(), len, elem: ElemKind::Bare });
    }

    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        (self.index(*elem).is_some() || self.footer.is_some_and(|(key, _)| key == *elem)).then_some(CONTENT)
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        if let Some(index) = self.index(key.elem) {
            if let Some(next) = poster_grid::neighbour(index, self.rows.len(), self.kind.geometry().cols, dir) {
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
            return Some(Placed { rect, rest_rect: rect, clip: self.clip(), index: Some(index as u32) });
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
            selected: Some(ROW_BASE), footer: None, artist_count: None };
        assert_eq!(grid.cell(0), Rect::new(76.0, 334.0, 227.0, 227.0));
        grid.kind = ArtistView::PosterCard.kind();
        assert_eq!(grid.cell_hit(0), Rect::new(63.0, 321.0, 253.0, 314.0));
        grid.kind = ArtistView::List.kind();
        assert_eq!(grid.cell(0), Rect::new(63.0, 310.0, 1713.0, 121.5));
        assert_eq!(grid.cell(1).y, 431.5);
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
        let mut grid = MusicGrid { entry: EntryId(1), kind: Kind::Album, rows: &rows, selected: Some(ROW_BASE), footer: None, artist_count: None };
        assert_eq!(grid.cell(0), Rect::new(54.0, 231.0, 279.0, 279.0));
        assert_eq!(grid.cell(5).x + SIZE, FRAME.x + FRAME.w);
        assert_eq!(grid.cell(6).y, FRAME.y + PITCH_Y);
        grid.selected = Some(ROW_BASE + 16);
        assert_eq!(grid.first_row(), 1);
        assert_eq!(grid.cell(6).y, FRAME.y);
        assert_eq!(grid.cell(16).y, FRAME.y + PITCH_Y);
    }
}
