//! Native stock television metadata refresh form for a signed administrator.
use crate::catalog::ServerId;
use crate::jf::{
    media_refresh::{Mode, Options, Outcome},
    music::Binding,
};
use crate::screens::registry::{AppFx, AppLike, ContentReq};
use crate::ui::frame::Budget;
use crate::ui::screen::{
    Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Enter, FocusTarget, Focusable,
    GroupKind, GroupSpec, Hover, Placed, RenderStrategy, Screen, ScreenEvent, Seat, Step, Stop,
};
use crate::ui::text_view::TextView;
use crate::ui::{
    icons::{self, Icon},
    label::{HAlign, Label},
    theme, widgets, Rect,
};
use nj_machine::machine::{
    Canon, Cx, Delivery, Edge, Effects, EntryId, FocusKey, Fx, GroupId, Handled, InputKind,
    InstanceId, Key, LogicalState, Machine, MachineId,
};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(crate) const SHAPE: &str = "MetadataRefresh{sid:u32,rk:str,binding:(u32,u32),focus:u32,mode:u32,images:bool,trickplay:bool,picker:bool,pending:bool,result:?u32,queued_at:?u32}";
const BACK: u32 = 1;
const MODE: u32 = 2;
const IMAGES: u32 = 3;
const TRICKPLAY: u32 = 4;
const SUBMIT: u32 = 5;
const FIRST_MODE: u32 = 10;
const GROUP: GroupId = GroupId(0);
const BACK_FRAME: Rect = Rect::new(21.3, 20.3, 75.0, 75.0);
const MODES: [Mode; 3] = [Mode::Scan, Mode::Missing, Mode::All];

pub(crate) struct RefreshScreen {
    entry: EntryId,
    instance: InstanceId,
    sid: ServerId,
    rk: String,
    binding: Binding,
    selected: u32,
    options: Options,
    picker: bool,
    receipt: Option<Receiver<Outcome>>,
    result: Option<Outcome>,
    queued_at: Option<u32>,
}

fn mode_index(mode: Mode) -> u32 {
    match mode {
        Mode::Scan => 0,
        Mode::Missing => 1,
        Mode::All => 2,
    }
}
fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Scan => msg::jellyfin_media_refresh_scan(),
        Mode::Missing => msg::jellyfin_media_refresh_missing(),
        Mode::All => msg::jellyfin_media_refresh_all(),
    }
}

impl RefreshScreen {
    pub(crate) fn new(
        entry: EntryId,
        instance: InstanceId,
        sid: ServerId,
        rk: String,
        binding: Binding,
    ) -> Self {
        Self {
            entry,
            instance,
            sid,
            rk,
            binding,
            selected: MODE,
            options: Options::default(),
            picker: false,
            receipt: None,
            result: None,
            queued_at: None,
        }
    }

    fn key(&self, elem: u32) -> FocusKey<u32> {
        FocusKey {
            entry: self.entry,
            elem,
        }
    }
    fn full(&self) -> bool {
        self.options.mode != Mode::Scan
    }
    fn keys(&self) -> &'static [u32] {
        if self.receipt.is_some() || self.result == Some(Outcome::Queued) {
            &[BACK]
        } else if self.picker {
            &[BACK, FIRST_MODE, FIRST_MODE + 1, FIRST_MODE + 2]
        } else if self.full() {
            &[BACK, MODE, IMAGES, TRICKPLAY, SUBMIT]
        } else {
            &[BACK, MODE, SUBMIT]
        }
    }

    fn frame(&self, elem: u32) -> Option<Rect> {
        if !self.keys().contains(&elem) {
            return None;
        }
        Some(match elem {
            BACK => BACK_FRAME,
            MODE => Rect::new(244.5, 238.4, 1431.0, 69.4),
            IMAGES => Rect::new(244.5, 355.0, 1431.0, 63.4),
            TRICKPLAY => Rect::new(244.5, 467.1, 1431.0, 63.4),
            SUBMIT => Rect::new(798.0, if self.full() { 692.5 } else { 468.4 }, 324.0, 85.0),
            key => Rect::new(620.0, 424.6 + (key - FIRST_MODE) as f32 * 76.9, 680.0, 76.9),
        })
    }

    fn focus<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        self.selected = elem;
        fx.push(Fx::Deliver(
            MachineId::Instance(self.instance),
            Delivery::Screen(ScreenEvent::Enter(Enter::Fresh {
                focus: FocusTarget::Elem(self.key(elem)),
            })),
        ));
        fx.invalidate(Provenance::Input);
    }

    fn back<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.receipt.is_some() {
            return;
        }
        if self.picker {
            self.picker = false;
            self.focus(MODE, fx);
        } else {
            let request = if self.result == Some(Outcome::Queued) {
                ContentReq::AdminPanelChanged {
                    sid: self.sid,
                    key: self.rk.clone(),
                    binding: self.binding,
                }
            } else {
                ContentReq::Back
            };
            fx.push(Fx::App(AppFx::Content(request)));
        }
    }

    fn activate<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if !self.keys().contains(&elem) {
            return;
        }
        match elem {
            BACK => self.back(fx),
            MODE => {
                self.picker = true;
                self.focus(FIRST_MODE + mode_index(self.options.mode), fx);
            }
            IMAGES => self.options.replace_images = !self.options.replace_images,
            TRICKPLAY => self.options.regenerate_trickplay = !self.options.regenerate_trickplay,
            SUBMIT => {
                let (reply, receipt) = mpsc::channel();
                self.receipt = Some(receipt);
                self.result = None;
                fx.push(Fx::App(AppFx::MediaRefresh {
                    sid: self.sid,
                    binding: self.binding,
                    key: self.rk.clone(),
                    options: self.options,
                    reply,
                }));
                self.focus(BACK, fx);
            }
            key => {
                self.options.mode = MODES[(key - FIRST_MODE) as usize];
                self.picker = false;
                self.focus(MODE, fx);
            }
        }
        fx.invalidate(Provenance::Input);
    }
}

impl<H: AppLike> Machine<H> for RefreshScreen {
    type Ev = ScreenEvent<H>;
    fn step(&mut self, event: &Self::Ev, _: &Cx<'_, H>, fx: &mut Effects<'_, H>) -> Handled {
        match event {
            ScreenEvent::Mount => self.focus(MODE, fx),
            ScreenEvent::FocusMoved { to, .. } => {
                self.selected = to.elem;
                fx.invalidate(Provenance::Input);
            }
            ScreenEvent::Activate(elem) => self.activate(*elem, fx),
            ScreenEvent::Input(input)
                if matches!(
                    input.kind,
                    InputKind::Key {
                        key: Key::Back,
                        edge: Edge::Down,
                        ..
                    }
                ) =>
            {
                self.back(fx)
            }
            ScreenEvent::Tick(tick) => {
                if let Some(receipt) = &self.receipt {
                    let result = match receipt.try_recv() {
                        Ok(result) => Some(result),
                        Err(TryRecvError::Disconnected) => Some(Outcome::Unavailable),
                        Err(TryRecvError::Empty) => None,
                    };
                    if let Some(result) = result {
                        self.receipt = None;
                        self.result = Some(result);
                        if result == Outcome::Queued {
                            self.queued_at = Some(tick.ms);
                        } else {
                            self.focus(SUBMIT, fx);
                        }
                        fx.invalidate(Provenance::Input);
                    }
                }
                if self
                    .queued_at
                    .is_some_and(|at| tick.ms.wrapping_sub(at) >= 1400)
                {
                    self.queued_at = None;
                    self.back(fx);
                }
            }
            _ => return Handled::No,
        }
        Handled::Yes
    }
}

impl<H: AppLike> Focusable<H> for RefreshScreen {
    fn groups(&self, _: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        out.push(GroupSpec {
            id: GROUP,
            kind: GroupKind::Column,
            len: self.keys().len(),
            extent: Rect::FULL,
            seat: Seat::Remembered,
            reachable: AxisMask::BOTH,
            edge: [EdgeRule::Stop; 4],
            elem: ElemKind::Bare,
        });
    }
    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        self.keys().contains(elem).then_some(GROUP)
    }
    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        let keys = self.keys();
        let elem = keys
            .iter()
            .position(|&elem| elem == key.elem)
            .and_then(|i| match dir {
                Dir::Up => i.checked_sub(1).map(|p| keys[p]),
                Dir::Down => keys.get(i + 1).copied(),
                _ => None,
            });
        elem.map_or(Step::Edge, |elem| Step::Move(self.key(elem)))
    }
    fn place(&self, elem: &u32, _: &Cx<'_, H>, _: At) -> Option<Placed> {
        let rect = self.frame(*elem)?;
        Some(Placed {
            rect,
            rest_rect: rect,
            clip: Rect::FULL,
            index: self.keys().iter().position(|e| e == elem).map(|i| i as u32),
        })
    }
    fn reconcile(&self, want: FocusKey<u32>, _: &Cx<'_, H>) -> FocusKey<u32> {
        if self.keys().contains(&want.elem) {
            want
        } else {
            self.key(self.keys()[0])
        }
    }
    fn seat(&self, _: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(if self.keys().contains(&self.selected) {
            self.selected
        } else {
            self.keys()[0]
        })
    }
}

impl<H: AppLike> Screen<H> for RefreshScreen {
    fn name(&self) -> &'static str {
        "metadata_refresh"
    }
    fn state(&self) -> &dyn LogicalState {
        self
    }
    fn crumb(&self, _: &Cx<'_, H>) -> Option<std::borrow::Cow<'_, str>> {
        None
    }
    fn prepare(&mut self, _: &mut Budget, _: &Cx<'_, H>) {}
    fn render(&self) -> RenderStrategy {
        RenderStrategy::Page
    }
    fn strip_reachable(&self) -> bool {
        false
    }
    fn draw(&mut self, f: &mut DrawFrame<'_, '_, H>) {
        let p = f.painter.alpha(f.page_alpha);
        let selected = f
            .focus
            .current
            .filter(|focus| focus.entry == self.entry)
            .map(|key| key.elem);
        theme::draw_stock_page(p);
        theme::draw_stock_header(p, Rect::new(0.0, 0.0, Rect::FULL.w, 129.0));
        icons::draw(
            p,
            Icon::BackArrow,
            BACK_FRAME.inset(18.0),
            if selected == Some(BACK) {
                theme::stock_accent()
            } else {
                theme::stock_header_ink()
            },
        );
        let title = if self.picker {
            msg::jellyfin_media_refresh_mode()
        } else {
            msg::jellyfin_media_refresh_title()
        };
        TextView::new(title, theme::size::HEADLINE, theme::stock_header_ink())
            .with_measure(f.measure)
            .max_lines(1)
            .draw(p, Rect::new(112.0, 53.0, 1400.0, 43.0));
        if self.picker {
            for (index, mode) in MODES.into_iter().enumerate() {
                let elem = FIRST_MODE + index as u32;
                if let Some(rect) = self.frame(elem) {
                    widgets::draw_tv_view_option(
                        p,
                        f.measure,
                        rect,
                        mode_label(mode),
                        selected == Some(elem),
                        mode == self.options.mode,
                    );
                }
            }
        } else if self.receipt.is_some() || self.result == Some(Outcome::Queued) {
            let text = if self.receipt.is_some() {
                msg::jellyfin_media_refresh_pending()
            } else {
                msg::jellyfin_media_refresh_queued()
            };
            TextView::new(text, theme::size::LABEL, theme::stock_text())
                .with_measure(f.measure)
                .h(HAlign::Center)
                .draw(p, Rect::new(244.5, 454.0, 1431.0, 100.0));
        } else {
            if let Some(rect) = self.frame(MODE) {
                widgets::draw_tv_form_select(
                    p,
                    f.measure,
                    rect,
                    msg::jellyfin_media_refresh_mode(),
                    mode_label(self.options.mode),
                    selected == Some(MODE),
                );
            }
            for (elem, label, checked) in [
                (
                    IMAGES,
                    msg::jellyfin_media_refresh_images(),
                    self.options.replace_images,
                ),
                (
                    TRICKPLAY,
                    msg::jellyfin_media_refresh_trickplay(),
                    self.options.regenerate_trickplay,
                ),
            ] {
                if let Some(rect) = self.frame(elem) {
                    widgets::draw_tv_form_checkbox(
                        p,
                        f.measure,
                        rect,
                        label,
                        selected == Some(elem),
                        checked,
                    );
                }
            }
            let help_y = if self.full() { 587.0 } else { 363.0 };
            TextView::new(
                msg::jellyfin_media_refresh_help(),
                theme::size::LABEL,
                theme::stock_caption(),
            )
            .with_measure(f.measure)
            .draw(p, Rect::new(244.5, help_y, 1431.0, 100.0));
            if let Some(rect) = self.frame(SUBMIT) {
                let focused = selected == Some(SUBMIT);
                let paint = if focused { rect.scaled(1.15) } else { rect };
                p.rrect(paint, 5.0, 5.0, theme::stock_accent());
                let label = f.measure.fit_line(
                    msg::jellyfin_media_refresh_submit(),
                    paint.w - 32.0,
                    theme::size::LABEL,
                    true,
                );
                Label::new(label.as_ptr(), theme::size::LABEL, theme::TINT_WHITE)
                    .bold()
                    .h(HAlign::Center)
                    .draw(p, paint);
                if let Some(result) = self.result {
                    let text = if result == Outcome::Refused {
                        msg::jellyfin_media_refresh_refused()
                    } else {
                        msg::jellyfin_media_refresh_failed()
                    };
                    TextView::new(text, theme::size::LABEL, theme::stock_text())
                        .with_measure(f.measure)
                        .h(HAlign::Center)
                        .draw(p, Rect::new(244.5, rect.y + rect.h + 28.0, 1431.0, 100.0));
                }
            }
        }
        for &elem in self.keys() {
            if let Some(rect) = self.frame(elem) {
                f.stop(
                    p,
                    Stop {
                        key: self.key(elem),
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

impl LogicalState for RefreshScreen {
    fn write(&self, c: &mut Canon) {
        c.u32(u32::from(self.sid.raw()))
            .str(&self.rk)
            .u32(self.binding.0)
            .u32(self.binding.1)
            .u32(self.selected)
            .u32(mode_index(self.options.mode))
            .bool(self.options.replace_images)
            .bool(self.options.regenerate_trickplay)
            .bool(self.picker)
            .bool(self.receipt.is_some())
            .option(self.result, |c, result| {
                c.u32(match result {
                    Outcome::Queued => 0,
                    Outcome::Refused => 1,
                    Outcome::Unavailable => 2,
                });
            })
            .option(self.queued_at, |c, at| {
                c.u32(at);
            });
    }
    fn probe(&self, out: &mut String) {
        out.push_str("metadata_refresh");
    }
}
