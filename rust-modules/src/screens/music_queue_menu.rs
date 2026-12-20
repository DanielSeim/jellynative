//! Full-screen webOS-style action sheet for the active music queue.
use super::{AppFx, AppLike, Budget, Canon, ContentReq, Cow, Cx, Delivery, Dir, DrawFrame,
    Edge, Effects, Enter, EntryId, FocusKey, FocusTarget, Focusable, Fx, GroupId, GroupSpec,
    Handled, InputKind, InstanceId, Key, LogicalState, Machine, MachineId, Placed, PlayerLike,
    Provenance, Rect, RenderStrategy, Screen, ScreenEvent, ServerId, Step, TextView};
use crate::jf::music::{self, Binding, Listing};
use crate::ui::icons::{self, Icon};
use crate::ui::label::{HAlign, Label};
use crate::ui::screen::{Activate, At, AxisMask, EdgeRule, ElemKind, GroupKind, Hover, Link, Seat, Stop};
use crate::ui::theme;
use nj_platform::i18n::msg;
use std::ffi::CString;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(crate) const SHAPE: &str = "MusicQueueMenu{selected:u32,info:bool,leave_on_return:bool,artist_pending:opt<u64>,artist_failed:bool}";
const BACK: u32 = 1;
const STOP: u32 = 2;
const CLEAR: u32 = 3;
const MIX: u32 = 4;
const INFO: u32 = 5;
const ARTIST: u32 = 6;
const LYRICS: u32 = 7;
const KEYS: [u32; 6] = [STOP, CLEAR, MIX, INFO, ARTIST, LYRICS];
const BACK_GROUP: GroupId = GroupId(0);
const MENU_GROUP: GroupId = GroupId(1);
const BACK_FRAME: Rect = Rect::new(29.4, 21.6, 75.0, 75.0);
const ROW_HEIGHT: f32 = 76.9;
const MENU_FRAME: Rect = Rect::new(778.75, 309.3, 362.5, ROW_HEIGHT * KEYS.len() as f32);

fn row_rect(index: usize) -> Rect {
    Rect::new(MENU_FRAME.x, MENU_FRAME.y + ROW_HEIGHT * index as f32, MENU_FRAME.w, ROW_HEIGHT)
}

fn row_content(elem: u32) -> Option<(Icon, &'static str)> {
    Some(match elem {
        STOP => (Icon::Stop, msg::music_queue_stop()),
        CLEAR => (Icon::QueueClear, msg::music_queue_clear()),
        MIX => (Icon::InstantMix, msg::music_instant_mix()),
        INFO => (Icon::Info, msg::music_media_info()),
        ARTIST => (Icon::LibraryMusic, msg::music_view_album_artist()),
        LYRICS => (Icon::Lyrics, msg::music_view_lyrics()),
        _ => return None,
    })
}

pub(crate) struct QueueMenuScreen {
    entry: EntryId,
    instance: InstanceId,
    sid: ServerId,
    binding: Binding,
    selected: u32,
    info: bool,
    leave_on_return: bool,
    pending_artist: Option<(i64, Receiver<Option<(i64, String)>>)>,
    artist_failed: bool,
}

impl QueueMenuScreen {
    pub(crate) fn new(entry: EntryId, instance: InstanceId, sid: ServerId, binding: Binding) -> Self {
        Self { entry, instance, sid, binding, selected: STOP, info: false,
            leave_on_return: false, pending_artist: None, artist_failed: false }
    }

    fn key(&self, elem: u32) -> FocusKey<u32> { FocusKey { entry: self.entry, elem } }

    fn focus<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        self.selected = elem;
        fx.push(Fx::Deliver(MachineId::Instance(self.instance), Delivery::Screen(
            ScreenEvent::Enter(Enter::Fresh { focus: FocusTarget::Elem(self.key(elem)) }))));
        fx.invalidate(Provenance::Input);
    }

    fn back<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        self.pending_artist = None;
        if self.info {
            self.info = false;
            self.focus(INFO, fx);
        } else {
            fx.push(Fx::App(AppFx::Content(ContentReq::Back)));
        }
    }

    fn view<'a, H: PlayerLike>(&self, cx: &Cx<'a, H>) -> Option<crate::player::music::View<'a>> {
        H::music(cx).filter(|_| music::binding(self.sid) == Some(self.binding))
    }

    fn activate<H: PlayerLike>(&mut self, elem: u32, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) {
        if elem == BACK { self.back(fx); return; }
        if self.info { return; }
        if elem != ARTIST { self.pending_artist = None; }
        let Some(view) = self.view(cx) else { self.back(fx); return; };
        let song = view.row.id;
        let request = match elem {
            STOP => ContentReq::MusicStop,
            CLEAR => ContentReq::MusicClearQueue { song },
            MIX => ContentReq::MusicMixCurrent { song },
            INFO => {
                self.info = true;
                self.focus(BACK, fx);
                return;
            }
            ARTIST => {
                if self.pending_artist.is_some() { return; }
                let (reply, receipt) = mpsc::channel();
                self.pending_artist = Some((song, receipt));
                self.artist_failed = false;
                fx.push(Fx::App(AppFx::MusicAlbumArtistRead { sid: self.sid, binding: self.binding, item: song, album: false, reply }));
                fx.invalidate(Provenance::Input);
                return;
            }
            LYRICS => {
                self.leave_on_return = true;
                ContentReq::Music(super::Page::Lyrics)
            }
            _ => return,
        };
        fx.push(Fx::App(AppFx::Content(request)));
    }

    fn tick<H: PlayerLike>(&mut self, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) {
        let Some((song, receipt)) = &self.pending_artist else { return; };
        let song = *song;
        let result = match receipt.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => return,
        };
        self.pending_artist = None;
        if self.view(cx).is_none_or(|view| view.row.id != song) { fx.invalidate(Provenance::Input); return; }
        if let Some((id, name)) = result {
            self.leave_on_return = true;
            fx.push(Fx::App(AppFx::Content(ContentReq::Music(super::Page::List {
                library: 0, listing: Listing::ArtistAlbums(id), name,
            }))));
        } else {
            self.artist_failed = true;
            fx.invalidate(Provenance::Input);
        }
    }
}

impl<H: PlayerLike> Machine<H> for QueueMenuScreen {
    type Ev = ScreenEvent<H>;
    fn step(&mut self, event: &Self::Ev, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) -> Handled {
        match event {
            ScreenEvent::Mount => self.focus(STOP, fx),
            ScreenEvent::Uncover if self.leave_on_return => { self.leave_on_return = false; self.back(fx); }
            ScreenEvent::FocusMoved { to, .. } => { self.selected = to.elem; fx.invalidate(Provenance::Input); }
            ScreenEvent::Activate(elem) => self.activate(*elem, cx, fx),
            ScreenEvent::Tick(_) => self.tick(cx, fx),
            ScreenEvent::Input(input) if matches!(&input.kind, InputKind::Key { key: Key::Back, edge: Edge::Down, .. }) => self.back(fx),
            _ => return Handled::No,
        }
        Handled::Yes
    }
}

impl<H: AppLike> Focusable<H> for QueueMenuScreen {
    fn groups(&self, _: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        let group = |id, kind, len, extent| GroupSpec { id, kind, len, extent, seat: Seat::Remembered,
            reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4], elem: ElemKind::Bare };
        out.push(group(BACK_GROUP, GroupKind::Free, 1, BACK_FRAME));
        if !self.info { out.push(group(MENU_GROUP, GroupKind::Column, KEYS.len(), MENU_FRAME)); }
    }

    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        if *elem == BACK { Some(BACK_GROUP) }
        else { (!self.info && KEYS.contains(elem)).then_some(MENU_GROUP) }
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        let Some(index) = KEYS.iter().position(|&elem| elem == key.elem) else { return Step::Edge; };
        let next = match dir {
            Dir::Up => index.checked_sub(1).and_then(|index| KEYS.get(index)),
            Dir::Down => KEYS.get(index+1),
            _ => None,
        };
        next.map_or(Step::Edge, |&elem| Step::Move(self.key(elem)))
    }

    fn place(&self, elem: &u32, _: &Cx<'_, H>, _: At) -> Option<Placed> {
        if *elem == BACK { return Some(Placed { rect: BACK_FRAME, rest_rect: BACK_FRAME, clip: Rect::FULL, index: Some(0) }); }
        if self.info { return None; }
        let index = KEYS.iter().position(|key| key == elem)?;
        let rect = row_rect(index);
        Some(Placed { rect, rest_rect: rect, clip: Rect::FULL, index: Some(index as u32) })
    }

    fn reconcile(&self, want: FocusKey<u32>, _: &Cx<'_, H>) -> FocusKey<u32> {
        if want.elem == BACK || (!self.info && KEYS.contains(&want.elem)) { want }
        else { self.key(if self.info { BACK } else { STOP }) }
    }

    fn seat(&self, group: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(if group == BACK_GROUP { BACK } else if KEYS.contains(&self.selected) { self.selected } else { STOP })
    }
}

impl<H: PlayerLike> Screen<H> for QueueMenuScreen {
    fn name(&self) -> &'static str { super::NAME }
    fn state(&self) -> &dyn LogicalState { self }
    fn crumb(&self, _: &Cx<'_, H>) -> Option<Cow<'_, str>> { None }
    fn prepare(&mut self, _: &mut Budget, _: &Cx<'_, H>) {}
    fn render(&self) -> RenderStrategy { RenderStrategy::Page }
    fn strip_reachable(&self) -> bool { false }

    fn links(&self, out: &mut Vec<Link>) {
        if !self.info {
            out.push(Link { from: BACK_GROUP, dir: Dir::Down, to: MENU_GROUP });
            out.push(Link { from: MENU_GROUP, dir: Dir::Up, to: BACK_GROUP });
        }
    }

    fn draw(&mut self, f: &mut DrawFrame<'_, '_, H>) {
        let p = f.painter.alpha(f.page_alpha);
        p.rrect(Rect::FULL, 0.0, 0.0, theme::SURFACE_APP);
        let focus = f.focus.current.filter(|focus| focus.entry == self.entry).map(|key| key.elem);
        let focused_back = focus == Some(BACK);
        let ink = if focused_back { theme::JELLYFIN_HEADER_ACTIVE } else { theme::JELLYFIN_CARD_TITLE };
        icons::draw(p, Icon::BackArrow, Rect::new(BACK_FRAME.cx()-19.0, BACK_FRAME.cy()-19.0, 38.0, 38.0), ink);
        f.stop(p, Stop { key: self.key(BACK), rect: BACK_FRAME, rest_rect: BACK_FRAME,
            clip: Rect::FULL, hover: Hover::Focus, activate: Activate::Direct });
        if self.info {
            if let Some(view) = self.view(f.cx) {
                let info = super::playback_status(view.snapshot.phase);
                let queue = format!("{} / {}", view.snapshot.queue.index, view.snapshot.queue.len);
                let duration = super::time(view.row.duration_ms.max(0) as u64);
                for (i, text) in [msg::music_media_info(), &view.row.name, &view.row.artist, &view.row.album, &info, &duration, &queue].into_iter().enumerate() {
                    let text = TextView::new(text, theme::size::BODY, theme::JELLYFIN_CARD_TITLE)
                        .with_measure(f.measure).h(HAlign::Center).max_lines(1);
                    text.draw(p, Rect::new(360.0, 200.0 + i as f32 * 60.0, 1200.0, 60.0));
                }
            }
            return;
        }
        for (index, elem) in KEYS.into_iter().enumerate() {
            let Some((icon, text)) = row_content(elem) else { continue; };
            let rect = row_rect(index);
            let focused = focus == Some(elem);
            let ink = if focused { theme::TEXT_PRIMARY } else { theme::JELLYFIN_CARD_TITLE };
            if focused { p.rrect(rect, 5.0, 5.0, theme::JELLYFIN_HEADER_ACTIVE); }
            icons::draw(p, icon, Rect::new(rect.x+32.0,rect.cy()-17.0,34.0,34.0), ink);
            if let Ok(text) = CString::new(text) {
                Label::new(text.as_ptr(), theme::size::LABEL, ink).draw(p, Rect::new(rect.x+113.0,rect.y,rect.w-120.0,rect.h));
            }
            f.stop(p, Stop { key: self.key(elem), rect, rest_rect: rect, clip: Rect::FULL,
                hover: Hover::Focus, activate: Activate::Direct });
        }
        if self.artist_failed || self.pending_artist.is_some() {
            let message = if self.artist_failed { msg::music_album_artist_unavailable() } else { msg::music_loading() };
            TextView::new(message, theme::size::LABEL, theme::JELLYFIN_CARD_TITLE)
                .with_measure(f.measure).h(HAlign::Center).draw(p, Rect::new(360.0, MENU_FRAME.y+MENU_FRAME.h+28.0,1200.0,50.0));
        }
    }
}

impl LogicalState for QueueMenuScreen {
    fn write(&self, c: &mut Canon) {
        c.u32(self.selected).bool(self.info).bool(self.leave_on_return)
            .option(self.pending_artist.as_ref().map(|(song,_)| *song), |c,id| { c.u64(id as u64); })
            .bool(self.artist_failed);
    }

    fn probe(&self, out: &mut String) {
        use std::fmt::Write as _;
        let _ = write!(out, "page=queue-menu info={} pending={} selected={}", self.info, self.pending_artist.is_some(), self.selected);
    }
}
