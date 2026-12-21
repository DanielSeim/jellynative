//! Stock Channels filter dialog. The channel list owns the actual favourite selection.
use crate::screens::registry::AppLike;
use crate::ui::{
    icons::{self, Icon},
    label::{HAlign, Label},
    screen::{Activate, DrawFrame, Hover, Stop},
    theme::{self, size},
    Painter, Rect,
};
use nj_machine::machine::{EntryId, FocusKey};
use nj_platform::i18n::msg;

pub(super) const TOOL: Rect = Rect::new(988.5, 208.0, 75.0, 75.0);
pub(super) const HEADING: u32 = 26;
pub(super) const FAVOURITE: u32 = 27;

pub(super) fn frame(expanded: bool) -> Rect {
    if expanded {
        Rect::new(784.0, 360.0, 351.0, 359.0)
    } else {
        Rect::new(847.0, 439.0, 225.0, 202.0)
    }
}

pub(super) fn rect(elem: u32, expanded: bool) -> Option<Rect> {
    match (elem, expanded) {
        (HEADING, true) => Some(Rect::new(838.0, 414.0, 243.0, 93.2)),
        (HEADING, false) => Some(Rect::new(902.0, 493.0, 116.0, 93.2)),
        (FAVOURITE, true) => Some(Rect::new(838.0, 516.0, 243.0, 149.0)),
        _ => None,
    }
}

pub(super) fn draw_tool(p: Painter, frame: Rect, focused: bool, active: bool) {
    let ink = if focused || active {
        theme::JELLYFIN_HEADER_ACTIVE
    } else {
        theme::JELLYFIN_CARD_TITLE
    };
    let side = if focused { 42.0 } else { 38.0 };
    icons::draw(
        p,
        Icon::Filter,
        Rect::new(frame.cx() - side * 0.5, frame.cy() - side * 0.5, side, side),
        ink,
    );
}

pub(super) fn draw<H: AppLike>(
    f: &mut DrawFrame<'_, '_, H>,
    entry: EntryId,
    expanded: bool,
    favourite: bool,
) {
    let p = f.painter.alpha(f.page_alpha);
    p.rrect(Rect::FULL, 0.0, 0.0, theme::scrim_black(0.55));
    p.rrect(frame(expanded), 8.0, 8.0, theme::JELLYFIN_MOVIE_BACKGROUND);
    let focus = f
        .focus
        .current
        .filter(|key| key.entry == entry)
        .map(|key| key.elem);
    let Some(heading) = rect(HEADING, expanded) else {
        return;
    };
    let selected = focus == Some(HEADING);
    if expanded {
        let visual = if selected {
            heading.scaled(1.2)
        } else {
            heading
        };
        if selected {
            p.rrect(visual, 5.0, 5.0, theme::JELLYFIN_HEADER_ACTIVE);
        }
        let ink = if selected {
            theme::TINT_WHITE
        } else {
            theme::JELLYFIN_CARD_TITLE
        };
        let font = if selected { 36 } else { size::LABEL };
        let text = f
            .measure
            .fit_line(msg::music_album_filters(), visual.w - 68.0, font, false);
        Label::new(text.as_ptr(), font, ink).draw(
            p,
            Rect::new(visual.x + 4.0, visual.y, visual.w - 68.0, visual.h),
        );
        icons::draw(
            p,
            Icon::ChevronUp,
            Rect::new(visual.x + visual.w - 58.0, visual.cy() - 17.0, 34.0, 34.0),
            ink,
        );
    } else {
        let visual = if selected {
            heading.scaled(1.2)
        } else {
            heading
        };
        if selected {
            p.rrect(visual, 5.0, 5.0, theme::JELLYFIN_HEADER_ACTIVE);
        }
        let ink = if selected {
            theme::TINT_WHITE
        } else {
            theme::JELLYFIN_CARD_TITLE
        };
        let text = f.measure.fit_line(
            msg::music_album_filters(),
            visual.w - 24.0,
            size::LABEL,
            false,
        );
        Label::new(text.as_ptr(), size::LABEL, ink)
            .h(HAlign::Center)
            .draw(p, Rect::new(visual.x, visual.y, visual.w - 15.0, visual.h));
        icons::draw(
            p,
            Icon::ChevronDown,
            Rect::new(visual.x + visual.w - 27.0, visual.cy() - 12.0, 24.0, 24.0),
            ink,
        );
    }
    if let Some(row) = rect(FAVOURITE, expanded) {
        p.rrect(row, 0.0, 0.0, theme::JELLYFIN_HEADER);
        let square = Rect::new(row.x + 34.0, row.y + 41.0, 49.0, 49.0);
        let ink = if favourite || focus == Some(FAVOURITE) {
            theme::JELLYFIN_HEADER_ACTIVE
        } else {
            theme::JELLYFIN_CARD_TITLE
        };
        p.rrect(square, 3.0, 3.0, ink);
        if favourite {
            icons::draw(p, Icon::Check, square.inset(6.0), theme::TINT_WHITE);
        } else {
            p.rrect(square.inset(3.0), 1.0, 1.0, theme::JELLYFIN_HEADER);
        }
        let label_frame = Rect::new(row.x + 98.0, row.y + 32.0, row.w - 107.0, 71.0);
        let text = f.measure.fit_line(
            msg::jellyfin_library_favorites(),
            label_frame.w,
            size::LABEL,
            false,
        );
        Label::new(text.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_TITLE).draw(p, label_frame);
    }
    if f.records_stops() {
        for elem in [HEADING, FAVOURITE] {
            if let Some(rect) = rect(elem, expanded) {
                f.stop(
                    p,
                    Stop {
                        key: FocusKey { entry, elem },
                        rect,
                        rest_rect: rect,
                        clip: Rect::FULL,
                        hover: Hover::Focus,
                        activate: Activate::Direct,
                    },
                );
            }
        }
    }
}
