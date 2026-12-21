//! Native idle screen presentation. It retains the page stack and consumes the wake gesture.
use crate::catalog::ServerId;
use crate::jf::preferences::{ScreensaverMode, ScreensaverPreferences};
use crate::ui::{Painter, Rect, theme, tex};
use std::sync::mpsc::{self, Receiver, TryRecvError};

const MODE_REFRESH_MS: u32 = 250;
const IMAGE_WAIT_MS: u32 = 10_000;
const LOGO_PERIOD_MS: u32 = 3_000;
const LOGO_ANIMATION_MS: u32 = 900;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Scope {
    sid: ServerId,
    binding: (u32, u32),
}

#[derive(Clone, Copy)]
pub(super) enum WakeInput {
    Key { sym: u32, down: bool, repeat: bool },
    PointerDown,
    PointerUp,
    Other,
}

#[derive(Default)]
pub(super) struct State {
    scope: Option<Scope>,
    settings: ScreensaverPreferences,
    checked_at: Option<u32>,
    idle_since: u32,
    last_input: u32,
    active_since: Option<u32>,
    swallowed_key: Option<u32>,
    swallowed_pointer: bool,
    backdrops: Vec<String>,
    pending: Option<Receiver<Option<Vec<String>>>>,
    slide: usize,
    requested_at: u32,
    displayed_at: Option<u32>,
    failed_images: usize,
    logo: u32,
    animating: bool,
}

impl State {
    pub(super) fn active(&self) -> bool { self.active_since.is_some() }

    fn reset(&mut self, now: u32) {
        if self.active_since.take().is_some() {
            super::log("screensaver: hidden");
            nj_machine::idle::invalidate();
        }
        self.idle_since = now;
        self.pending = None;
        self.backdrops.clear();
        self.slide = 0;
        self.displayed_at = None;
        self.failed_images = 0;
        self.animating = false;
    }

    pub(super) fn suspend(&mut self, now: u32) {
        self.reset(now);
        self.swallowed_key = None;
        self.swallowed_pointer = false;
    }

    fn refresh_settings(&mut self, now: u32) {
        if self.checked_at.is_some_and(|at| now.wrapping_sub(at) < MODE_REFRESH_MS) { return; }
        self.checked_at = Some(now);
        let sid = crate::catalog::current_server();
        let scope = crate::jf::favorites::binding(sid).map(|binding| Scope { sid, binding });
        let settings = crate::jf::store::current_display_preferences().screensaver;
        if self.scope != scope || self.settings != settings {
            self.reset(now);
            self.scope = scope;
            self.settings = settings;
        }
    }

    fn show(&mut self, now: u32) {
        self.active_since = Some(now);
        self.requested_at = now;
        super::log(&format!("screensaver: showing {:?}", self.settings.mode));
        if self.settings.mode == ScreensaverMode::Backdrop {
            if let Some(scope) = self.scope {
                let (reply, receipt) = mpsc::channel();
                self.pending = Some(receipt);
                nj_base::task::spawn_small("screensaver-artwork", move || {
                    let _ = reply.send(crate::jf::screensaver::backdrops(scope.sid, scope.binding));
                    nj_machine::idle::invalidate();
                });
            }
        }
        nj_machine::idle::invalidate();
    }

    fn advance_slide(&mut self, now: u32, failed: bool) {
        if failed { self.failed_images += 1; } else { self.failed_images = 0; }
        if self.failed_images >= self.backdrops.len() {
            self.backdrops.clear();
            super::log("screensaver: artwork unavailable, using logo");
        } else {
            self.slide = (self.slide + 1) % self.backdrops.len();
        }
        self.requested_at = now;
        self.displayed_at = None;
        nj_machine::idle::invalidate();
    }

    pub(super) fn tick(&mut self, now: u32, last_input: u32, allowed: bool) {
        self.refresh_settings(now);
        if last_input != self.last_input {
            self.last_input = last_input;
            self.idle_since = now;
        }
        if !allowed || self.scope.is_none() || self.settings.mode == ScreensaverMode::None {
            if self.active() { self.reset(now); } else { self.idle_since = now; }
            return;
        }
        if !self.active() {
            if now.wrapping_sub(self.idle_since) >= self.settings.idle_seconds * 1_000 { self.show(now); }
            return;
        }
        if let Some(receipt) = &self.pending {
            match receipt.try_recv() {
                Ok(answer) => {
                    self.backdrops = answer.unwrap_or_default();
                    self.pending = None;
                    self.requested_at = now;
                    nj_machine::idle::invalidate();
                }
                Err(TryRecvError::Disconnected) => { self.pending = None; nj_machine::idle::invalidate(); }
                Err(TryRecvError::Empty) => {}
            }
        }
        if !self.backdrops.is_empty() {
            let elapsed = now.wrapping_sub(self.displayed_at.unwrap_or(self.requested_at));
            let delay = if self.displayed_at.is_some() { self.settings.interval_seconds * 1_000 } else { IMAGE_WAIT_MS };
            if elapsed >= delay { self.advance_slide(now, self.displayed_at.is_none()); }
        } else if self.pending.is_none() {
            let elapsed = now.wrapping_sub(self.active_since.unwrap_or(now));
            let animating = elapsed >= LOGO_PERIOD_MS && elapsed % LOGO_PERIOD_MS < LOGO_ANIMATION_MS;
            if animating || self.animating { nj_machine::idle::invalidate(); }
            self.animating = animating;
        }
    }

    /// One wake gesture is consumed through its release so it cannot activate the retained page.
    pub(super) fn input(&mut self, event: WakeInput, now: u32) -> bool {
        match event {
            WakeInput::Key { sym, down, repeat } if self.swallowed_key == Some(sym) => {
                if !down { self.swallowed_key = None; return true; }
                if repeat { return true; }
                self.swallowed_key = None;
            }
            WakeInput::PointerUp if self.swallowed_pointer => { self.swallowed_pointer = false; return true; }
            WakeInput::PointerDown => self.swallowed_pointer = false,
            _ => {}
        }
        if !self.active() { return false; }
        match event {
            WakeInput::Key { sym, down: true, .. } => self.swallowed_key = Some(sym),
            WakeInput::PointerDown => self.swallowed_pointer = true,
            _ => {}
        }
        self.reset(now);
        true
    }

    pub(super) fn draw(&mut self, now: u32) {
        let painter = Painter::root();
        if let (Some(scope), Some(path)) = (self.scope, self.backdrops.get(self.slide)) {
            let (texture, width, height) = tex::resolve_wh_on(scope.sid.raw(), path, 1920, 1080, false);
            if texture != 0 && width > 0.0 && height > 0.0 {
                let scale = (1920.0 / width).min(1080.0 / height).min(1.0);
                let (width,height) = (width * scale,height * scale);
                painter.tex(texture, Rect::new((1920.0-width)*0.5,(1080.0-height)*0.5,width,height), 0.0, theme::TINT_WHITE);
                self.displayed_at.get_or_insert(now);
            }
            return;
        }
        if self.pending.is_some() { return; }
        painter.rrect(Rect::FULL, 0.0, 0.0, [16.0/255.0,16.0/255.0,16.0/255.0,1.0]);
        if self.logo == 0 {
            let png = include_bytes!("../../../assets/jellynative-header-logo.png");
            if let Some((w,h,rgba)) = nj_gfx::img::img_decode_owned(png) {
                self.logo = nj_gfx::img::img_upload_rgba(rgba.as_ptr(),w as i32,h as i32);
            }
        }
        if self.logo == 0 { return; }
        let elapsed = now.wrapping_sub(self.active_since.unwrap_or(now));
        let animation = elapsed / LOGO_PERIOD_MS;
        let phase = elapsed % LOGO_PERIOD_MS;
        let progress = (phase as f32 / LOGO_ANIMATION_MS as f32).min(1.0);
        let remaining = 1.0-progress;
        let travel = 1160.0*remaining*remaining*remaining;
        let (offset,scale) = if animation > 0 && progress < 1.0 {
            match animation % 3 {
                0 => (0.0,1.0+0.48*progress*remaining),
                1 => (-travel,1.0),
                _ => (travel,1.0),
            }
        } else { (0.0,1.0) };
        let side = 120.0*scale;
        painter.tex(self.logo,Rect::new(823.0+offset-side*0.5,540.0-side*0.5,side,side),0.0,theme::TINT_WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake_gesture_is_consumed_until_release() {
        let _lock = nj_base::testlock::serial();
        let mut state = State { active_since: Some(0), ..Default::default() };
        let key = |down,repeat| WakeInput::Key { sym: 13, down, repeat };
        assert!(state.input(key(true,false),100));
        assert!(!state.active());
        assert!(state.input(key(true,true),101));
        assert!(state.input(key(false,false),102));
        assert!(!state.input(key(true,false),103));
        state.active_since = Some(0);
        assert!(state.input(WakeInput::PointerDown,200));
        assert!(state.input(WakeInput::PointerUp,201));
        assert!(!state.input(WakeInput::PointerDown,202));
    }
}
