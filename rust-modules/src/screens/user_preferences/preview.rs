//! Rendered subtitle samples, owned and released by the Preferences screen.
use crate::player::{ass::{self, preview::Rasters}, text_style::TextStyle};
use crate::ui::{Painter, Rect};
use std::sync::mpsc;

#[derive(Default)]
pub(super) struct Preview {
    pending: Option<(TextStyle, mpsc::Receiver<Rasters>)>,
    cached: Option<(TextStyle, Rasters)>,
    failed: Option<(TextStyle, ass::Fault)>,
    inline: Vec<u32>,
    full: Vec<u32>,
}

impl Preview {
    /// A slow render can be superseded, but only one request per screen is outstanding.
    pub(super) fn update(&mut self, style: TextStyle) -> bool {
        let mut changed = false;
        if let Some((requested, receiver)) = &self.pending {
            let requested = *requested;
            match receiver.try_recv() {
                Ok(images) => {
                    self.pending = None;
                    if requested == style {
                        self.release_textures();
                        if let Some(fault) = images.inline.error.or(images.full.error) {
                            self.cached = None;
                            self.failed = Some((style, fault));
                        } else {
                            self.failed = None;
                            self.cached = Some((style, images));
                        }
                        changed = true;
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.failed = Some((requested, ass::Fault::RenderFailed));
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        if self.pending.is_none() && !self.ready(style) && self.error(style).is_none() {
            use nj_platform::i18n::msg;
            match ass::preview::request(style, msg::jellyfin_user_subtitle_appearance().into(), msg::jellyfin_user_subtitle_preview_text().into()) {
                Ok(Some(receiver)) => self.pending = Some((style, receiver)),
                Ok(None) => (),
                Err(fault) => { self.failed = Some((style, fault)); changed = true; }
            }
        }
        changed
    }

    pub(super) fn ready(&self, style: TextStyle) -> bool {
        self.cached.as_ref().is_some_and(|(cached, _)| *cached == style)
    }

    pub(super) fn error(&self, style: TextStyle) -> Option<ass::Fault> {
        self.failed.filter(|(failed, _)| *failed == style).map(|(_, fault)| fault)
    }

    /// Only the presentation thread uploads, once per accepted raster result.
    pub(super) fn prepare(&mut self) {
        if let Some((_, images)) = &self.cached {
            if self.inline.is_empty() { self.inline = upload(&images.inline); }
            if self.full.is_empty() { self.full = upload(&images.full); }
        }
    }

    pub(super) fn draw_inline(&self, p: Painter, style: TextStyle, rect: Rect) -> bool {
        let Some((cached, images)) = &self.cached else { return false };
        if *cached != style || self.inline.is_empty() { return false; }
        let regions = &images.inline.rects;
        let Some(left) = regions.iter().map(|r| r.x).min() else { return false };
        let right = regions.iter().map(|r| r.x + r.width).max().unwrap_or(left);
        let top = regions.iter().map(|r| r.y).min().unwrap_or(0);
        let bottom = regions.iter().map(|r| r.y + r.height).max().unwrap_or(top);
        let (w, h) = ((right-left).max(1) as f32, (bottom-top).max(1) as f32);
        let scale = (rect.w / w).min(rect.h / h).min(1.0);
        let (x, y) = (rect.cx() - w*scale/2.0, rect.cy() - h*scale/2.0);
        for (region, id) in regions.iter().zip(&self.inline) {
            p.tex(*id, Rect::new(x+(region.x-left) as f32*scale, y+(region.y-top) as f32*scale,
                region.width as f32*scale, region.height as f32*scale), 0.0, [1.0;4]);
        }
        true
    }

    pub(super) fn draw_full(&self, p: Painter, style: TextStyle) -> bool {
        let Some((cached, images)) = &self.cached else { return false };
        if *cached != style || self.full.is_empty() { return false; }
        for (region, id) in images.full.rects.iter().zip(&self.full) {
            p.tex(*id, Rect::new(region.x as f32, region.y as f32, region.width as f32, region.height as f32), 0.0, [1.0;4]);
        }
        true
    }

    pub(super) fn reset(&mut self) {
        self.pending = None;
        self.cached = None;
        self.failed = None;
        self.release_textures();
    }

    fn release_textures(&mut self) {
        for id in self.inline.drain(..).chain(self.full.drain(..)) { nj_gfx::gfx::delete_tex(id); }
    }
}

fn upload(frame: &ass::Frame) -> Vec<u32> {
    if cfg!(test) { return Vec::new(); }
    frame.rects.iter().map(|r| nj_gfx::gfx::upload_rgba(0, r.width, r.height, r.rgba.as_ptr())).collect()
}
