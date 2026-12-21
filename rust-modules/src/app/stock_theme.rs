//! Load the selected bundled stock background off the render thread. A single worker owns its
//! decoded result until the app admits it into the same bounded texture cache as poster artwork.
use crate::jf::preferences::DisplayTheme;
use crate::ui::{tex, theme::StockTheme};
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Default)]
pub(super) struct State {
    pending: Option<(StockTheme, Receiver<Option<tex::Decoded>>)>,
    attempted_at: Option<u32>,
}

fn selected(choice: DisplayTheme) -> StockTheme {
    match choice {
        DisplayTheme::AppleTv => StockTheme::AppleTv,
        DisplayTheme::BlueRadiance => StockTheme::BlueRadiance,
        DisplayTheme::Dark => StockTheme::Dark,
        DisplayTheme::Light => StockTheme::Light,
        DisplayTheme::PurpleHaze => StockTheme::PurpleHaze,
        DisplayTheme::Wmc => StockTheme::Wmc,
    }
}

fn artwork(theme: StockTheme) -> Option<&'static [u8]> {
    match theme {
        StockTheme::BlueRadiance => Some(include_bytes!("../../../assets/jellyfin-theme-blueradiance.jpg")),
        StockTheme::PurpleHaze => Some(include_bytes!("../../../assets/jellyfin-theme-purplehaze.jpg")),
        _ => None,
    }
}

impl State {
    pub(super) fn tick(&mut self, choice: DisplayTheme, now: u32) {
        let theme = selected(choice);
        let old = StockTheme::current();
        if theme.select() {
            if let Some(key) = old.artwork() {
                tex::free(key, &mut super::adapters::poster::GfxUploader);
            }
            self.attempted_at = None;
            nj_machine::idle::invalidate();
        }
        if let Some((loading, receiver)) = &self.pending {
            match receiver.try_recv() {
                Err(TryRecvError::Empty) => return,
                result => {
                    if *loading == theme {
                        if let (Ok(Some(decoded)), Some(key)) = (result, theme.artwork()) {
                            tex::accept(tex::PosterReady { key, result: Ok(decoded) });
                            nj_machine::idle::invalidate();
                        }
                    }
                    self.pending = None;
                }
            }
        }
        let (Some(key), Some(bytes)) = (theme.artwork(), artwork(theme)) else { return };
        if tex::resident(key) || self.attempted_at.is_some_and(|at| now.wrapping_sub(at) < 5000) { return; }
        self.attempted_at = Some(now);
        let (send, receive) = mpsc::channel();
        if std::thread::Builder::new().name("stock-theme".into()).stack_size(512 * 1024).spawn(move || {
            let decoded = nj_gfx::img::img_decode_owned(bytes).and_then(|(w,h,rgba)| {
                (w == 1920 && h == 1080).then(|| tex::Decoded { w: w as u16, h: h as u16, rgba: rgba.into_boxed_slice() })
            });
            let _ = send.send(decoded);
        }).is_ok() {
            self.pending = Some((theme, receive));
        }
    }
}
