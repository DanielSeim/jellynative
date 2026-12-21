//! Stock television deletion confirmation. The first focus is always Cancel.
use crate::catalog::ServerId;
use crate::jf::{media_delete::Outcome, music::Binding};
use crate::screens::registry::{AppFx, AppLike};
use crate::ui::{
    label::{HAlign, Label},
    text_view::TextView,
    theme, Painter, Rect,
};
use nj_machine::machine::{Canon, Effects, Fx, Measure};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use super::stock_leaf::{MENU_DELETE_CANCEL, MENU_DELETE_CONFIRM};

pub(super) struct Dialog {
    pub binding: Binding,
    receipt: Option<Receiver<Outcome>>,
    failed: bool,
}

impl Dialog {
    pub(super) fn new(binding: Binding) -> Self {
        Self {
            binding,
            receipt: None,
            failed: false,
        }
    }
    pub(super) fn pending(&self) -> bool {
        self.receipt.is_some()
    }
    pub(super) fn submit<H: AppLike>(
        &mut self,
        sid: ServerId,
        key: String,
        fx: &mut Effects<'_, H>,
    ) {
        if self.pending() {
            return;
        }
        let (reply, receipt) = mpsc::channel();
        self.receipt = Some(receipt);
        self.failed = false;
        fx.push(Fx::App(AppFx::MediaDelete {
            sid,
            binding: self.binding,
            key,
            reply,
        }));
        fx.invalidate(Provenance::Input);
    }
    pub(super) fn poll<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) -> Option<Outcome> {
        let result = match self.receipt.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Outcome::Unavailable,
            Err(TryRecvError::Empty) => return None,
        };
        self.receipt = None;
        self.failed = result != Outcome::Removed;
        fx.invalidate(Provenance::Input);
        Some(result)
    }
    pub(super) fn write(&self, c: &mut Canon) {
        c.u32(self.binding.0)
            .u32(self.binding.1)
            .bool(self.pending())
            .bool(self.failed);
    }
    pub(super) fn rect(elem: u32, focused: bool) -> Rect {
        let base = if elem == MENU_DELETE_CANCEL {
            Rect::new(749.0, 633.0, 205.0, 85.0)
        } else {
            Rect::new(977.0, 633.0, 189.0, 85.0)
        };
        if focused {
            base.scaled(1.15)
        } else {
            base
        }
    }
    pub(super) fn draw(&self, p: Painter, measure: &dyn Measure, focus: Option<u32>) {
        p.rrect(Rect::FULL, 0.0, 0.0, theme::JELLYFIN_MOVIE_BACKGROUND);
        let title = measure.fit_line(
            msg::jellyfin_media_delete_title(),
            1000.0,
            theme::size::DISPLAY,
            false,
        );
        Label::new(
            title.as_ptr(),
            theme::size::DISPLAY,
            theme::JELLYFIN_CARD_TITLE,
        )
        .h(HAlign::Center)
        .draw(p, Rect::new(460.0, 340.0, 1000.0, 80.0));
        let text = if self.failed {
            msg::jellyfin_media_delete_failed()
        } else {
            msg::jellyfin_media_delete_confirm()
        };
        TextView::new(text, theme::size::LABEL, theme::JELLYFIN_CARD_TITLE)
            .with_measure(measure)
            .h(HAlign::Center)
            .draw(p, Rect::new(525.0, 466.0, 870.0, 120.0));
        for (elem, label) in [
            (MENU_DELETE_CANCEL, msg::settings_cancel()),
            (MENU_DELETE_CONFIRM, msg::jellyfin_media_delete()),
        ] {
            let focused = focus == Some(elem);
            let rect = Self::rect(elem, focused);
            let color = if focused {
                theme::JELLYFIN_HEADER_ACTIVE
            } else if elem == MENU_DELETE_CONFIRM {
                theme::DANGER
            } else {
                theme::JELLYFIN_SEARCH_FIELD
            };
            let p = if self.pending() { p.alpha(0.55) } else { p };
            p.rrect(rect, 6.0, 6.0, color);
            let size = if focused {
                theme::size::HEADLINE
            } else {
                theme::size::LABEL
            };
            let text = measure.fit_line(label, rect.w - 24.0, size, true);
            Label::new(text.as_ptr(), size, theme::TINT_WHITE)
                .bold()
                .h(HAlign::Center)
                .draw(p, rect);
        }
    }
}
