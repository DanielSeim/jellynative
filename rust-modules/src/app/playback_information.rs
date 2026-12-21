//! The stock TV playback information overlay. It owns no input, and only fetches the signed
//! current source while the viewer explicitly has it open.
use crate::jf::playback_information::{self, MethodName, Row, Snapshot, Target};
use crate::route::{self, PlaybackSession};
use crate::ui::{label::Label, theme, Painter, Rect};
use nj_machine::machine::Measure;
use nj_platform::i18n::msg;
use std::{
    ffi::CStr,
    rc::Rc,
    sync::mpsc::{self, Receiver, TryRecvError},
};

const X: f32 = 40.5;
const Y: f32 = 108.0;
const PAD: f32 = 16.2;
const ROW_H: f32 = 21.9;
const GAP: f32 = 8.1;
const MAX_WIDTH: f32 = 875.0;
const FONT: i32 = theme::size::JELLYFIN_PLAYBACK_INFO;

#[derive(Default)]
pub(super) struct Owner {
    enabled: bool,
    target: Option<Target>,
    pending: Option<Receiver<Option<Snapshot>>>,
    snapshot: Snapshot,
    base: Vec<Row>,
    video: Vec<Row>,
    next_sample: u32,
    next_request: u32,
    dirty: bool,
    layout: Option<Layout>,
}

struct Layout {
    frame: Rect,
    lines: Vec<Line>,
}
struct Line {
    x: f32,
    y: f32,
    label: Rc<CStr>,
    value: Rc<CStr>,
    label_width: f32,
}

fn due(now: u32, at: u32) -> bool {
    at == 0 || now.wrapping_sub(at) < 0x8000_0000
}

fn target(ps: &PlaybackSession) -> Option<Target> {
    if !route::has_url(ps) || route::preview_request(ps) {
        return None;
    }
    let sid = route::cur_sid(ps);
    let binding = crate::jf::favorites::binding(sid)?;
    let transcoding = route::is_transcoding(ps);
    let key = if transcoding {
        route::transcode_session(ps)
    } else {
        route::sess(ps)
    };
    let (source, play_session) = crate::jf::playback::information_identity(&key)?;
    Some(Target {
        sid,
        binding,
        rk: route::cur_rk(ps),
        source,
        play_session,
        audio: (route::cur_audio_sid(ps) > 0)
            .then(|| crate::jf::ids::stream_index(route::cur_audio_sid(ps))),
        transcoding,
    })
}

fn row(label: &'static str, value: impl Into<String>) -> Row {
    Row {
        label,
        value: value.into(),
    }
}

impl Owner {
    pub(super) fn toggle(&mut self) {
        if self.enabled {
            *self = Self::default();
        } else {
            self.enabled = true;
            self.dirty = true;
        }
        nj_machine::idle::invalidate();
    }

    pub(super) fn update(&mut self, ps: &PlaybackSession, player_open: bool, now: u32) {
        if !self.enabled {
            return;
        }
        if !player_open {
            *self = Self::default();
            return;
        }
        if !due(now, self.next_sample) {
            return;
        }
        self.next_sample = now.wrapping_add(500).max(1);
        let current = target(ps);
        if current != self.target {
            self.target = current;
            self.pending = None;
            self.snapshot = Snapshot::default();
            self.next_request = 0;
            self.dirty = true;
        }
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Ok(snapshot) => {
                    if let Some(snapshot) = snapshot {
                        self.snapshot = snapshot;
                        self.dirty = true;
                    }
                    self.pending = None;
                }
                Err(TryRecvError::Disconnected) => self.pending = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if due(now, self.next_request) && self.pending.is_none() {
            if let Some(target) = self
                .target
                .clone()
                .filter(|target| target.transcoding || self.snapshot.original.is_empty())
            {
                self.next_request = now.wrapping_add(10_000).max(1);
                let (sender, receiver) = mpsc::channel();
                if nj_base::task::spawn_small("jf-playback-information", move || {
                    let _ = sender.send(playback_information::read(&target));
                }) {
                    self.pending = Some(receiver);
                }
            }
        }
        let method = self
            .snapshot
            .conversion
            .as_ref()
            .map(|(method, _)| *method)
            .or_else(|| {
                if !route::has_url(ps) {
                    None
                } else if !route::is_transcoding(ps) {
                    Some(MethodName::Direct)
                } else if route::is_remux(ps) {
                    Some(MethodName::Remux)
                } else {
                    Some(MethodName::Transcode)
                }
            });
        let mut base = vec![row(
            msg::jellyfin_player_info_player(),
            crate::catalog::identity::PRODUCT,
        )];
        if let Some(method) = method {
            base.push(row(msg::jellyfin_player_info_play_method(), method.label()));
        }
        let url = route::url(ps);
        if url.starts_with("https://") {
            base.push(row(msg::jellyfin_player_info_protocol(), "https"));
        } else if url.starts_with("http://") {
            base.push(row(msg::jellyfin_player_info_protocol(), "http"));
        }
        base.push(row(
            msg::jellyfin_player_info_stream_type(),
            msg::jellyfin_player_info_video(),
        ));
        let diag = crate::player::diag(ps);
        let mut video = Vec::new();
        if diag.video_w > 0 && diag.video_h > 0 {
            video.push(row(
                msg::jellyfin_player_info_resolution(),
                format!("{}x{}", diag.video_w, diag.video_h),
            ));
        }
        // No decoder-wide cumulative corruption/drop counters are currently exposed by every
        // supported sink. The dash is explicit unavailability, never a fabricated zero.
        video.push(row(msg::jellyfin_player_info_dropped(), "—"));
        video.push(row(msg::jellyfin_player_info_corrupted(), "—"));
        if base != self.base || video != self.video {
            self.base = base;
            self.video = video;
            self.dirty = true;
        }
        if self.dirty {
            nj_machine::idle::invalidate();
        }
    }

    fn rebuild(&mut self, measure: &dyn Measure) {
        let mut groups = vec![
            (msg::jellyfin_player_playback_info(), self.base.as_slice()),
            (
                msg::jellyfin_player_info_video_heading(),
                self.video.as_slice(),
            ),
        ];
        if let Some((method, rows)) = &self.snapshot.conversion {
            if !rows.is_empty() {
                groups.push((method.heading(), rows));
            }
        }
        if !self.snapshot.original.is_empty() {
            groups.push((
                msg::jellyfin_player_info_original_heading(),
                self.snapshot.original.as_slice(),
            ));
        }
        let mut width: f32 = 0.0;
        for (heading, rows) in &groups {
            width = width.max(measure.width_str(heading, FONT, false) + PAD * 4.0);
            for row in *rows {
                width = width.max(
                    measure.width_str(row.label, FONT, false)
                        + GAP
                        + measure.width_str(&row.value, FONT, false)
                        + PAD * 5.0,
                );
            }
        }
        let width = width.clamp(250.0, MAX_WIDTH);
        let mut lines = Vec::new();
        let mut y = Y + PAD;
        for (heading, rows) in groups {
            if rows.is_empty() {
                continue;
            }
            lines.push(Line {
                x: X + PAD,
                y,
                label: measure.fit_line(heading, width - PAD * 4.0, FONT, false),
                value: measure.fit_line("", 1.0, FONT, false),
                label_width: width - PAD * 4.0,
            });
            y += ROW_H;
            for row in rows {
                let avail = width - PAD * 5.0;
                let label_width = measure
                    .width_str(row.label, FONT, false)
                    .min((avail - GAP).max(0.0));
                lines.push(Line {
                    x: X + PAD * 2.0,
                    y,
                    label: measure.fit_line(row.label, label_width, FONT, false),
                    value: measure.fit_line(
                        &row.value,
                        (avail - label_width - GAP).max(0.0),
                        FONT,
                        false,
                    ),
                    label_width,
                });
                y += ROW_H;
            }
            y += PAD;
        }
        self.layout = Some(Layout {
            frame: Rect::new(X, Y, width, (y - Y).min(900.0)),
            lines,
        });
        self.dirty = false;
    }

    pub(super) fn probe(&self, out: &mut String) {
        if self.enabled {
            use std::fmt::Write;
            let conversion = self
                .snapshot
                .conversion
                .as_ref()
                .map_or(0, |(_, rows)| rows.len());
            let _ = write!(
                out,
                " playback_info=1 info_original={} info_conversion={}",
                self.snapshot.original.len(),
                conversion
            );
        }
    }

    pub(super) fn draw(&mut self) {
        if !self.enabled {
            return;
        }
        if self.dirty {
            self.rebuild(&nj_gfx::text::TtfMeasure);
        }
        let Some(layout) = &self.layout else {
            return;
        };
        let p = Painter::root();
        p.rrect(
            layout.frame,
            8.1,
            8.1,
            [28.0 / 255.0, 28.0 / 255.0, 28.0 / 255.0, 0.8],
        );
        p.clip(layout.frame);
        for line in &layout.lines {
            let ink = theme::TINT_WHITE;
            Label::new(line.label.as_ptr(), FONT, ink)
                .draw(p, Rect::new(line.x, line.y, line.label_width, ROW_H));
            if !line.value.to_bytes().is_empty() {
                let x = line.x + line.label_width + GAP;
                Label::new(line.value.as_ptr(), FONT, ink).draw(
                    p,
                    Rect::new(
                        x,
                        line.y,
                        (layout.frame.x + layout.frame.w - PAD - x).max(0.0),
                        ROW_H,
                    ),
                );
            }
        }
        p.clip_clear();
    }
}
