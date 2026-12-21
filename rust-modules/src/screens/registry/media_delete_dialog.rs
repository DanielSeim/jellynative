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

pub(crate) const MENU_DELETE_CANCEL: u32 = 28;
pub(crate) const MENU_DELETE_CONFIRM: u32 = 29;

pub(crate) struct Dialog {
    pub binding: Binding,
    receipt: Option<Receiver<Outcome>>,
    failed: bool,
}

impl Dialog {
    pub(crate) fn new(binding: Binding) -> Self {
        Self {
            binding,
            receipt: None,
            failed: false,
        }
    }
    pub(crate) fn pending(&self) -> bool {
        self.receipt.is_some()
    }
    pub(crate) fn submit<H: AppLike>(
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
    pub(crate) fn poll<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) -> Option<Outcome> {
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
    pub(crate) fn write(&self, c: &mut Canon) {
        c.u32(self.binding.0)
            .u32(self.binding.1)
            .bool(self.pending())
            .bool(self.failed);
    }
    pub(crate) fn rect(elem: u32, focused: bool) -> Rect {
        let base = if elem == MENU_DELETE_CANCEL {
            Rect::new(754.0, 633.0, 197.0, 85.0)
        } else {
            Rect::new(977.0, 633.0, 189.0, 85.0)
        };
        if focused {
            base.scaled(1.2)
        } else {
            base
        }
    }
    pub(crate) fn draw(&self, p: Painter, measure: &dyn Measure, focus: Option<u32>) {
        theme::draw_stock_page(p);
        let title = measure.fit_line(msg::jellyfin_media_delete_title(), 1000.0, 46, false);
        Label::new(title.as_ptr(), 46, theme::stock_text())
            .h(HAlign::Center)
            .draw(p, Rect::new(484.0, 340.0, 1000.0, 80.0));
        let text = if self.failed {
            msg::jellyfin_media_delete_failed()
        } else {
            msg::jellyfin_media_delete_confirm()
        };
        TextView::new(text, theme::size::LABEL, theme::stock_text())
            .with_measure(measure)
            .h(HAlign::Center)
            .draw(p, Rect::new(525.0, 474.0, 870.0, 120.0));
        for (elem, label) in [
            (MENU_DELETE_CANCEL, msg::settings_cancel()),
            (MENU_DELETE_CONFIRM, msg::jellyfin_media_delete()),
        ] {
            let focused = focus == Some(elem);
            let rect = Self::rect(elem, focused);
            let color = if focused {
                theme::stock_accent()
            } else if elem == MENU_DELETE_CONFIRM {
                theme::JELLYFIN_DELETE_BUTTON
            } else {
                theme::stock_button()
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
