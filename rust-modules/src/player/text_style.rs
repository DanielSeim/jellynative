//! Shared caption geometry for synthesized ASS and the HUD's subtitle notices.
//! Values preserve the existing size/position ladder on the 1920x1080 UI canvas.
use crate::catalog::session::{SubtitlePosition, SubtitleSize, SubtitleStylingMode, SubtitleTextAppearance};

pub(crate) const SCR_W: f32 = nj_base::surface::LOGICAL_W;
pub(crate) const SCR_H: f32 = nj_base::surface::LOGICAL_H;
pub(crate) const CAPTION_FACE: f32 = 36.0;
pub(crate) const CAPTION_LINE_PITCH: f32 = 48.0;
const CAPTION_WRAP_W: f32 = 760.0;
const CAPTION_MAX_W: f32 = SCR_W * 0.75;
pub(crate) const SUB_BASE_Y: f32 = SCR_H - 100.0;
pub(crate) const SUB_CEIL_Y: f32 = SCR_H - 300.0;
pub(crate) const HUD_LIFT: f32 = SUB_BASE_Y - SUB_CEIL_Y;
pub(crate) const TOP_MARGIN_V: f32 = 100.0;
// libass measures Inter Bold through its OS/2 win metrics (2929 / 2048),
// while the old caption face used em pixels. Keep that conversion explicit.
const INTER_BOLD_WIN_EM: f64 = 2929.0 / 2048.0;

pub(crate) fn size_scale(size: SubtitleSize) -> f32 {
    match size {
        SubtitleSize::Smaller => 0.8 / 1.36,
        SubtitleSize::Small => 1.0 / 1.36,
        SubtitleSize::Medium => 1.0,
        SubtitleSize::Large => 1.72 / 1.36,
        SubtitleSize::Larger => 2.0 / 1.36,
        SubtitleSize::ExtraLarge => 2.2 / 1.36,
    }
}
pub(crate) fn position_lift(position: SubtitlePosition) -> f32 {
    match position {
        SubtitlePosition::Low => 0.0,
        SubtitlePosition::Middle => 160.0,
        SubtitlePosition::High => 320.0,
    }
}
pub(crate) fn side_margin(scale: f32) -> u32 {
    ((SCR_W - (CAPTION_WRAP_W * scale).min(CAPTION_MAX_W)) / 2.0).round() as u32
}
pub(crate) fn bottom_margin_v(position: SubtitlePosition) -> u32 {
    (97.0 + position_lift(position)).round() as u32
}
pub(crate) fn font_size(scale: f32) -> f64 {
    CAPTION_FACE as f64 * scale as f64 * INTER_BOLD_WIN_EM
}
pub(crate) fn line_spacing(scale: f32) -> f64 {
    CAPTION_LINE_PITCH as f64 * scale as f64 - font_size(scale)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TextStyle {
    pub size: SubtitleSize,
    pub position: SubtitlePosition,
    pub appearance: SubtitleTextAppearance,
}
impl Default for TextStyle {
    fn default() -> Self {
        Self {
            size: SubtitleSize::Medium,
            position: SubtitlePosition::Low,
            appearance: SubtitleTextAppearance::DEFAULT,
        }
    }
}
impl TextStyle {
    pub(crate) fn current() -> Self {
        let appearance = crate::catalog::session::current_subtitle_text();
        if appearance.styling == SubtitleStylingMode::Native { Self::default() }
        else { Self { size: crate::route::subtitle_size(), position: crate::route::subtitle_position(), appearance } }
    }
    pub(crate) fn default_caption_top(&self) -> bool {
        self.appearance.line_position.is_some_and(|position| position.value() >= 0)
    }

    /// The legacy baseline remains available for stored low/middle/high choices. The stock slider
    /// counts 1.35 text-height lines from the selected edge and is bounded to leave room for text.
    pub(crate) fn default_caption_margin(&self) -> u32 {
        let Some(position) = self.appearance.line_position else { return bottom_margin_v(self.position); };
        let line = position.value();
        let distance = if line < 0 { f32::from((line + 1).abs()) } else { f32::from(line) };
        let margin = distance * CAPTION_FACE * 1.35 * self.scale();
        margin.min((SCR_H - 2.0 * CAPTION_LINE_PITCH * self.scale()).max(0.0)).round() as u32
    }

    pub(crate) fn scale(&self) -> f32 {
        size_scale(self.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::session::{self, SubtitleTextColor, SubtitleTextWeight};

    #[test]
    fn native_styling_uses_defaults_and_custom_styling_restores_selected_text_style() {
        let _guard = nj_base::testlock::serial();
        struct Restore(SubtitleTextAppearance);
        impl Drop for Restore {
            fn drop(&mut self) { session::restore_subtitle_text(self.0); }
        }
        let _restore = Restore(session::current_subtitle_text());
        let mut selected = SubtitleTextAppearance { styling: SubtitleStylingMode::Native,
            color: SubtitleTextColor::Yellow, weight: SubtitleTextWeight::Bold, ..Default::default() };
        session::restore_subtitle_text(selected);
        assert_eq!(TextStyle::current(), TextStyle::default());
        selected.styling = SubtitleStylingMode::Custom;
        session::restore_subtitle_text(selected);
        assert_eq!(TextStyle::current().appearance, selected);
    }
}
