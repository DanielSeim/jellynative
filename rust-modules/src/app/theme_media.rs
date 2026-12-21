//! Stock background theme media is scoped to the visible signed detail entry. The existing
//! original-audio owner and bounded native preview lifecycle retain exclusive playback authority.
use super::App;
use crate::{
    catalog::ServerId,
    jf::{
        music::{Binding, Row},
        preferences::ThemeMediaPreferences,
        theme_media::{self, Media, ThemeMedia, Video},
    },
    screens::registry::{AppArg, ContentArg},
};
use nj_machine::machine::{EntryId, InputOwner, InstanceId};
use std::{
    collections::VecDeque,
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Target {
    entry: EntryId,
    instance: InstanceId,
    sid: ServerId,
    binding: Binding,
    rk: String,
    choices: ThemeMediaPreferences,
}

#[derive(Default)]
pub(super) struct State {
    target: Option<Target>,
    pending: Option<Receiver<Option<ThemeMedia>>>,
    owner: Option<String>,
    songs: Option<Vec<Row>>,
    videos: VecDeque<Video>,
    video_started: bool,
}

fn target(app: &App) -> Option<Target> {
    let entry = app.pages.nav.top_page()?;
    let AppArg::Content(ContentArg::Detail { sid, rk }) = &entry.arg else {
        return None;
    };
    let choices = crate::jf::store::current_display_preferences().theme_media;
    if !choices.songs && !choices.videos {
        return None;
    }
    let binding = crate::jf::music::binding(*sid)?;
    Some(Target {
        entry: entry.id,
        instance: entry.inst.as_ref()?.id,
        sid: *sid,
        binding,
        rk: rk.clone(),
        choices,
    })
}

fn user_playback(app: &App) -> bool {
    app.bridge.syncplay.member()
        || (app.bridge.music.snapshot().is_some() && !app.bridge.music.is_theme())
        || ((app.adapters.player.is_live() || crate::route::play_pending())
            && !crate::route::is_preview(&app.player.session)
            && !crate::player::preview::theme_active())
}

impl State {
    fn stop_media(&mut self, app: &mut App) {
        app.bridge.music.stop_theme();
        if crate::player::preview::theme_active() {
            super::content::halt_preview_now(&mut app.player.session, &mut app.adapters.player);
        }
        self.owner = None;
        self.songs = None;
        self.videos.clear();
        self.video_started = false;
    }

    fn next_media(&mut self, app: &mut App, target: &Target, now: u32) {
        if crate::player::preview::occupies()
            || app.adapters.player.is_live()
            || user_playback(app)
            || app.pages.nav.input_owner() != Some(InputOwner::Entry(target.entry))
        {
            return;
        }
        if let Some(rows) = self.songs.take() {
            app.bridge
                .music
                .start_theme(target.sid, target.binding, rows);
            return;
        }
        let Some(video) = self.videos.pop_front() else {
            return;
        };
        if super::content::start_theme_video(app, target.instance, target.sid, &video, now) {
            self.video_started = true;
        } else {
            self.videos.clear();
        }
    }

    fn tick(&mut self, app: &mut App, now: u32) {
        // Controlled UI replay has no live signed theme-media adapter. Its regular synthetic
        // fixture remains deterministic, while the actual signed runtime exercises this path.
        if !matches!(app.rec, super::recorder::Recplay::Off)
            || !app.window_activity.allow_present(true)
        {
            self.stop_media(app);
            self.target = None;
            self.pending = None;
            return;
        }
        if app.bridge.music.is_theme()
            && matches!(
                app.route(),
                AppArg::Music {
                    page: crate::screens::music::Page::Playing(_)
                        | crate::screens::music::Page::Lyrics,
                    ..
                }
            )
        {
            // The stock theme player exposes a Player shortcut. Once the viewer deliberately
            // opens the native player, its queue belongs to that explicit interaction.
            app.bridge.music.adopt_theme();
        }
        let desired = target(app);
        if desired != self.target {
            self.pending = None;
            self.songs = None;
            let same_account_detail =
                self.target
                    .as_ref()
                    .zip(desired.as_ref())
                    .is_some_and(|(old, new)| {
                        old.sid == new.sid
                            && old.binding == new.binding
                            && old.choices == new.choices
                    });
            if !same_account_detail || self.video_started {
                self.stop_media(app);
            }
            self.target = desired.clone();
            let Some(target) = desired else {
                return;
            };
            if user_playback(app) {
                return;
            }
            let (send, receive) = mpsc::channel();
            if nj_base::task::spawn_small("theme-media", move || {
                let result =
                    theme_media::load(target.sid, target.binding, &target.rk, target.choices);
                let _ = send.send(result);
                nj_machine::idle::invalidate();
            }) {
                self.pending = Some(receive);
            }
            return;
        }
        let Some(target) = desired else {
            return;
        };
        if user_playback(app) {
            self.pending = None;
            self.stop_media(app);
            return;
        }
        let answer = match self.pending.as_ref().map(Receiver::try_recv) {
            Some(Ok(answer)) => {
                self.pending = None;
                Some(answer)
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.pending = None;
                Some(None)
            }
            _ => None,
        };
        if let Some(answer) = answer {
            let Some(answer) = answer else {
                self.stop_media(app);
                return;
            };
            if self.owner.as_deref() == Some(answer.owner.as_str()) && app.bridge.music.is_theme() {
                return; // the parent and child share the same signed theme song owner
            }
            self.stop_media(app);
            self.owner = Some(answer.owner);
            match answer.media {
                Media::Songs(rows) => {
                    self.songs = Some(rows);
                }
                Media::Videos(videos) => {
                    self.videos = videos.into();
                }
            }
        }
        self.next_media(app, &target, now);
    }
}

pub(super) fn tick(app: &mut App, now: u32) {
    let mut state = std::mem::take(&mut app.theme_media);
    state.tick(app, now);
    app.theme_media = state;
}
