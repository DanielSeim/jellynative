//! Signed administrator subtitle editor for the movie or episode's selected media source.
use crate::jf::{
    music::Binding,
    preferences::Culture,
    subtitles::{
        same_language, Action, Candidate, Error, LocalSubtitle, Outcome, Receipt, Subject, Target,
    },
};
use crate::metadata::subtitle_download::Command;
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
    theme, widgets, Painter, Rect,
};
use nj_machine::machine::{
    Canon, Cx, Delivery, Edge, Effects, EntryId, FocusKey, Fx, GroupId, Handled, InputKind,
    InstanceId, Key, LogicalState, Machine, MachineId, Measure,
};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(crate) const SHAPE: &str = "SubtitleEditor{sid:u32,rk:str,part:str,binding:(u32,u32),focus:u32,rows:[{index:i64,title:str,path:?str,external:bool}],media:str,languages:[{code:str,name:str}],language:u32,picker:bool,results:[{id:?str,title:?str,provider:?str,format:?str,language:?str,forced:?bool,match:?bool,sdh:?bool}],confirm:?u32,pending:?u32,receipt:bool,notice:str,unconfirmed:bool,scroll:f32,changed:bool}";
const BACK: u32 = 1;
const LANGUAGE: u32 = 2;
const SEARCH: u32 = 3;
const RELOAD: u32 = 4;
const CANCEL: u32 = 5;
const DELETE: u32 = 6;
const ROW: u32 = 0x1000;
const CHOICE: u32 = 0x2000;
const RESULT: u32 = 0x10000;
const GROUP: GroupId = GroupId(0);
const BACK_FRAME: Rect = Rect::new(21.3, 27.0, 75.0, 75.0);
const VIEW: Rect = Rect::new(0.0, 129.0, 1920.0, 951.0);
const PITCH: f32 = 101.75;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pending {
    Open,
    Read,
    Delete,
    Search,
    Download,
    Refresh,
}

pub(crate) struct SubtitleEditor {
    entry: EntryId,
    instance: InstanceId,
    target: Target,
    binding: Binding,
    subject: Option<Subject>,
    rows: Vec<LocalSubtitle>,
    media_path: String,
    languages: Vec<Culture>,
    language: usize,
    picker: bool,
    results: Vec<Candidate>,
    confirm: Option<usize>,
    pending: Option<(Pending, Receiver<Result<Outcome, Error>>)>,
    receipt: Option<Receipt>,
    notice: Option<&'static str>,
    unconfirmed: bool,
    selected: u32,
    scroll: f32,
    changed: bool,
}

impl SubtitleEditor {
    pub(crate) fn new(
        entry: EntryId,
        instance: InstanceId,
        target: Target,
        binding: Binding,
    ) -> Self {
        Self {
            entry,
            instance,
            target,
            binding,
            subject: None,
            rows: Vec::new(),
            media_path: String::new(),
            languages: Vec::new(),
            language: 0,
            picker: false,
            results: Vec::new(),
            confirm: None,
            pending: None,
            receipt: None,
            notice: None,
            unconfirmed: false,
            selected: BACK,
            scroll: 0.0,
            changed: false,
        }
    }

    fn key(&self, elem: u32) -> FocusKey<u32> {
        FocusKey {
            entry: self.entry,
            elem,
        }
    }
    fn language_y(&self) -> f32 {
        if self.rows.is_empty() {
            385.0
        } else {
            567.7 + self.rows.len() as f32 * PITCH
        }
    }
    fn search_y(&self) -> f32 {
        self.language_y() + 74.77
    }
    fn reload_visible(&self) -> bool {
        self.unconfirmed || self.receipt.is_some() || self.subject.is_none()
    }
    fn results_y(&self) -> f32 {
        self.search_y() + 119.0 + if self.reload_visible() { 85.0 } else { 0.0 }
    }

    fn keys(&self) -> Vec<u32> {
        if self.confirm.is_some() {
            return vec![CANCEL, DELETE];
        }
        let mut keys = vec![BACK];
        if self.picker {
            keys.extend((0..self.languages.len()).map(|i| CHOICE + i as u32));
        } else {
            keys.extend((0..self.rows.len()).map(|i| ROW + i as u32));
            if !self.languages.is_empty() {
                keys.extend([LANGUAGE, SEARCH]);
            }
            if self.reload_visible() {
                keys.push(RELOAD);
            }
            keys.extend((0..self.results.len()).map(|i| RESULT + i as u32));
        }
        keys
    }

    fn raw_frame(&self, elem: u32) -> Option<Rect> {
        match elem {
            BACK => Some(BACK_FRAME),
            CANCEL if self.confirm.is_some() => Some(Rect::new(754.0, 615.0, 197.0, 85.0)),
            DELETE if self.confirm.is_some() => Some(Rect::new(977.25, 615.0, 189.0, 85.0)),
            LANGUAGE if !self.languages.is_empty() => {
                Some(Rect::new(244.5, self.language_y(), 1337.0, 69.4))
            }
            SEARCH if !self.languages.is_empty() => {
                Some(Rect::new(244.5, self.search_y(), 1431.0, 85.0))
            }
            RELOAD if self.reload_visible() => Some(Rect::new(
                244.5,
                if self.languages.is_empty() {
                    275.0
                } else {
                    self.search_y() + 96.0
                },
                1431.0,
                76.9,
            )),
            key if self.picker
                && key >= CHOICE
                && ((key - CHOICE) as usize) < self.languages.len() =>
            {
                let first = self.selected.saturating_sub(CHOICE).saturating_sub(4);
                let top = 180.0 + (key - CHOICE) as f32 * 76.9 - first as f32 * 76.9;
                Some(Rect::new(340.0, top, 1240.0, 76.9))
            }
            key if key >= RESULT && ((key - RESULT) as usize) < self.results.len() => {
                Some(Rect::new(
                    244.5,
                    self.results_y() + (key - RESULT) as f32 * PITCH,
                    1431.0,
                    PITCH,
                ))
            }
            key if key >= ROW && ((key - ROW) as usize) < self.rows.len() => Some(Rect::new(
                244.5,
                288.8 + (key - ROW) as f32 * PITCH,
                1431.0,
                PITCH,
            )),
            _ => None,
        }
    }

    fn contains(&self, elem: u32) -> bool {
        if self.confirm.is_some() {
            return matches!(elem, CANCEL | DELETE);
        }
        if elem == BACK {
            return true;
        }
        if self.picker {
            return elem
                .checked_sub(CHOICE)
                .is_some_and(|index| (index as usize) < self.languages.len());
        }
        match elem {
            LANGUAGE | SEARCH => !self.languages.is_empty(),
            RELOAD => self.reload_visible(),
            elem if elem >= RESULT => ((elem - RESULT) as usize) < self.results.len(),
            elem if elem >= ROW => ((elem - ROW) as usize) < self.rows.len(),
            _ => false,
        }
    }

    fn frame(&self, elem: u32) -> Option<Rect> {
        if !self.contains(elem) {
            return None;
        }
        let mut frame = self.raw_frame(elem)?;
        if !self.picker && self.confirm.is_none() && elem != BACK {
            frame.y -= self.scroll;
        }
        Some(frame)
    }
    fn scroll_for(&mut self, elem: u32) {
        if self.picker || self.confirm.is_some() || elem == BACK {
            return;
        }
        if let Some(frame) = self.raw_frame(elem) {
            if frame.y - self.scroll < VIEW.y + 60.0 {
                self.scroll = (frame.y - VIEW.y - 60.0).max(0.0);
            }
            let bottom = frame.y + frame.h - self.scroll;
            if bottom > 1040.0 {
                self.scroll += bottom - 1040.0;
            }
        }
    }
    fn focus<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        self.selected = elem;
        self.scroll_for(elem);
        fx.push(Fx::Deliver(
            MachineId::Instance(self.instance),
            Delivery::Screen(ScreenEvent::Enter(Enter::Fresh {
                focus: FocusTarget::Elem(self.key(elem)),
            })),
        ));
        fx.invalidate(Provenance::Input);
    }
    fn issue<H: AppLike>(&mut self, kind: Pending, action: Action, fx: &mut Effects<'_, H>) {
        let (reply, receiver) = mpsc::channel();
        self.pending = Some((kind, receiver));
        fx.push(Fx::App(AppFx::RemoteSubtitle(Command { action, reply })));
        fx.invalidate(Provenance::Input);
    }
    fn open<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.target.part.is_empty() {
            self.notice = Some(msg::jellyfin_subtitles_unavailable());
            return;
        }
        self.notice = Some(msg::jellyfin_subtitles_loading());
        self.issue(
            Pending::Open,
            Action::AdminOpen(self.target.clone(), self.binding),
            fx,
        );
    }
    fn read<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        if let Some(subject) = self.subject.clone() {
            self.issue(Pending::Read, Action::AdminRead(subject), fx);
        } else {
            self.open(fx);
        }
    }
    fn back<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.pending.as_ref().is_some_and(|(kind, _)| {
            matches!(kind, Pending::Delete | Pending::Download | Pending::Refresh)
        }) {
            return;
        }
        if let Some(index) = self.confirm.take() {
            self.focus(ROW + index as u32, fx);
        } else if self.picker {
            self.picker = false;
            self.focus(LANGUAGE, fx);
        } else {
            let request = if self.changed {
                ContentReq::AdminPanelChanged {
                    sid: self.target.sid,
                    key: self.target.rk.clone(),
                    binding: self.binding,
                }
            } else {
                ContentReq::Back
            };
            fx.push(Fx::App(AppFx::Content(request)));
        }
    }
    fn activate<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if elem == BACK || elem == CANCEL {
            self.back(fx);
            return;
        }
        if self.pending.is_some() || !self.contains(elem) {
            return;
        }
        match elem {
            LANGUAGE => {
                self.picker = true;
                self.focus(CHOICE + self.language as u32, fx);
            }
            SEARCH => {
                if let (Some(subject), Some(language)) =
                    (self.subject.clone(), self.languages.get(self.language))
                {
                    self.results.clear();
                    self.notice = Some(msg::jellyfin_subtitles_searching());
                    self.issue(
                        Pending::Search,
                        Action::Search(subject, language.code.clone()),
                        fx,
                    );
                }
            }
            RELOAD => {
                if let Some(receipt) = self.receipt.clone() {
                    self.issue(Pending::Refresh, Action::Refresh(receipt), fx);
                } else {
                    self.read(fx);
                }
            }
            DELETE => {
                if !self.unconfirmed {
                    if let (Some(subject), Some(row)) = (
                        self.subject.clone(),
                        self.confirm.and_then(|i| self.rows.get(i)).cloned(),
                    ) {
                        self.notice = Some(msg::jellyfin_subtitles_loading());
                        self.issue(Pending::Delete, Action::AdminDelete(subject, row), fx);
                    }
                }
            }
            key if self.picker && key >= CHOICE => {
                self.language = (key - CHOICE) as usize;
                self.picker = false;
                self.results.clear();
                self.notice = None;
                self.focus(LANGUAGE, fx);
            }
            key if key >= RESULT => {
                if let (Some(subject), Some(language), Some(candidate)) = (
                    self.subject.clone(),
                    self.languages.get(self.language),
                    self.results.get((key - RESULT) as usize).cloned(),
                ) {
                    self.notice = Some(msg::jellyfin_subtitles_downloading());
                    self.issue(
                        Pending::Download,
                        Action::Download(subject, language.code.clone(), candidate),
                        fx,
                    );
                }
            }
            key if key >= ROW => {
                let index = (key - ROW) as usize;
                if !self.unconfirmed && self.rows.get(index).is_some_and(LocalSubtitle::deletable) {
                    self.notice = None;
                    self.confirm = Some(index);
                    self.focus(CANCEL, fx);
                }
            }
            _ => {}
        }
        fx.invalidate(Provenance::Input);
    }
    fn poll<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        let Some((kind, receiver)) = &self.pending else {
            return;
        };
        let kind = *kind;
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(Error::Unavailable),
            Err(TryRecvError::Empty) => return,
        };
        if matches!(result, Ok(Outcome::Indexing)) {
            self.notice = Some(msg::jellyfin_subtitles_indexing());
            fx.invalidate(Provenance::Input);
            return;
        }
        self.pending = None;
        match result {
            Ok(Outcome::AdminOpened {
                subject,
                languages,
                preferred,
                rows,
                media_path,
            }) => {
                self.subject = Some(subject);
                self.languages = languages;
                self.rows = rows;
                self.media_path = media_path;
                self.language = preferred
                    .and_then(|code| {
                        self.languages
                            .iter()
                            .position(|l| same_language(&l.code, &code))
                    })
                    .unwrap_or(0);
                self.notice = None;
                self.unconfirmed = false;
                self.focus(LANGUAGE, fx);
            }
            Ok(Outcome::AdminRows(rows)) => {
                self.rows = rows;
                self.unconfirmed = false;
                if kind == Pending::Delete {
                    self.changed = true;
                    let previous = self.confirm.take().unwrap_or(0);
                    self.notice = Some(msg::jellyfin_subtitles_editor_deleted());
                    let next = if self.rows.is_empty() {
                        LANGUAGE
                    } else {
                        ROW + previous.min(self.rows.len() - 1) as u32
                    };
                    self.focus(next, fx);
                } else {
                    self.notice = None;
                    self.focus(LANGUAGE, fx);
                }
            }
            Ok(Outcome::Results(results)) => {
                self.results = results;
                self.notice = self.results.is_empty().then(msg::jellyfin_subtitles_empty);
                if !self.results.is_empty() {
                    self.focus(RESULT, fx);
                }
            }
            Ok(Outcome::Available { .. } | Outcome::TracksChanged) => {
                self.changed = true;
                self.receipt = None;
                self.notice = Some(msg::jellyfin_subtitles_ready());
                self.read(fx);
            }
            Ok(Outcome::Awaiting(receipt)) => {
                self.receipt = Some(receipt);
                self.notice = Some(msg::jellyfin_subtitles_pending());
                self.focus(RELOAD, fx);
            }
            Ok(Outcome::Opened { .. } | Outcome::Indexing) => {
                self.notice = Some(msg::jellyfin_subtitles_unavailable())
            }
            Err(error) => {
                if kind == Pending::Delete {
                    self.confirm = None;
                    self.unconfirmed = true;
                    self.notice = Some(msg::jellyfin_subtitles_editor_unconfirmed());
                    self.focus(RELOAD, fx);
                } else {
                    self.notice = Some(error.message());
                }
            }
        }
        fx.invalidate(Provenance::Input);
    }
}

impl<H: AppLike> Machine<H> for SubtitleEditor {
    type Ev = ScreenEvent<H>;
    fn step(&mut self, event: &Self::Ev, _: &Cx<'_, H>, fx: &mut Effects<'_, H>) -> Handled {
        match event {
            ScreenEvent::Mount => self.open(fx),
            ScreenEvent::Tick(_) => self.poll(fx),
            ScreenEvent::FocusMoved { to, .. } => {
                self.selected = to.elem;
                self.scroll_for(to.elem);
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
            _ => return Handled::No,
        }
        Handled::Yes
    }
}
impl<H: AppLike> Focusable<H> for SubtitleEditor {
    fn groups(&self, _: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        out.push(GroupSpec {
            id: GROUP,
            kind: if self.confirm.is_some() {
                GroupKind::Row { wrap: false }
            } else {
                GroupKind::Column
            },
            len: self.keys().len(),
            extent: Rect::FULL,
            seat: Seat::Remembered,
            reachable: AxisMask::BOTH,
            edge: [EdgeRule::Stop; 4],
            elem: ElemKind::Bare,
        });
    }
    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        self.contains(*elem).then_some(GROUP)
    }
    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        let keys = self.keys();
        let confirm = self.confirm.is_some();
        let elem = keys
            .iter()
            .position(|&elem| elem == key.elem)
            .and_then(|i| match dir {
                Dir::Left if confirm => i.checked_sub(1).map(|p| keys[p]),
                Dir::Right if confirm => keys.get(i + 1).copied(),
                Dir::Up if !confirm => i.checked_sub(1).map(|p| keys[p]),
                Dir::Down if !confirm => keys.get(i + 1).copied(),
                _ => None,
            });
        elem.map_or(Step::Edge, |elem| Step::Move(self.key(elem)))
    }
    fn place(&self, elem: &u32, _: &Cx<'_, H>, _: At) -> Option<Placed> {
        let rect = self.frame(*elem)?;
        Some(Placed {
            rect,
            rest_rect: rect,
            clip: if *elem == BACK || self.confirm.is_some() {
                Rect::FULL
            } else {
                VIEW
            },
            index: self.keys().iter().position(|e| e == elem).map(|i| i as u32),
        })
    }
    fn reconcile(&self, want: FocusKey<u32>, _: &Cx<'_, H>) -> FocusKey<u32> {
        if self.contains(want.elem) {
            want
        } else {
            self.key(self.keys()[0])
        }
    }
    fn seat(&self, _: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(if self.contains(self.selected) {
            self.selected
        } else {
            self.keys()[0]
        })
    }
}
fn line(p: Painter, measure: &dyn Measure, frame: Rect, text: &str, size: i32, color: [f32; 4]) {
    let text = measure.fit_line(text, frame.w, size, false);
    Label::new(text.as_ptr(), size, color).draw(p, frame);
}
fn button(
    p: Painter,
    measure: &dyn Measure,
    rect: Rect,
    label: &str,
    focused: bool,
    color: [f32; 4],
) {
    let frame = if focused { rect.scaled(1.2) } else { rect };
    p.rrect(frame, 5.0, 5.0, color);
    let size = if focused {
        theme::size::HEADLINE
    } else {
        theme::size::LABEL
    };
    let text = measure.fit_line(label, frame.w - 24.0, size, true);
    Label::new(text.as_ptr(), size, theme::TINT_WHITE)
        .bold()
        .h(HAlign::Center)
        .draw(p, frame);
}
fn visible(frame: Rect) -> bool {
    frame.y + frame.h > VIEW.y && frame.y < 1080.0
}

impl<H: AppLike> Screen<H> for SubtitleEditor {
    fn name(&self) -> &'static str {
        "subtitle_editor"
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
        if self.confirm.is_some() {
            TextView::new(
                msg::jellyfin_subtitles_editor_confirm(),
                theme::size::DISPLAY,
                theme::stock_text(),
            )
            .with_measure(f.measure)
            .h(HAlign::Center)
            .draw(p, Rect::new(484.0, 376.0, 1000.0, 80.0));
            TextView::new(
                self.notice
                    .unwrap_or_else(msg::jellyfin_subtitles_editor_delete_body),
                theme::size::LABEL,
                theme::stock_text(),
            )
            .with_measure(f.measure)
            .h(HAlign::Center)
            .draw(p, Rect::new(480.0, 492.0, 960.0, 120.0));
            for (elem, label, color) in [
                (CANCEL, msg::settings_cancel(), theme::stock_button()),
                (
                    DELETE,
                    msg::jellyfin_media_delete(),
                    theme::JELLYFIN_DELETE_BUTTON,
                ),
            ] {
                if let Some(rect) = self.frame(elem) {
                    button(
                        p,
                        f.measure,
                        rect,
                        label,
                        selected == Some(elem),
                        if selected == Some(elem) {
                            theme::stock_accent()
                        } else {
                            color
                        },
                    );
                }
            }
        } else {
            theme::draw_stock_header(p, Rect::new(0.0, 0.0, 1920.0, 129.0));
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
            line(
                p,
                f.measure,
                Rect::new(112.0, 43.0, 1400.0, 43.0),
                if self.picker {
                    msg::jellyfin_subtitles_editor_language()
                } else {
                    msg::jellyfin_subtitles_editor_title()
                },
                theme::size::HEADLINE,
                theme::stock_header_ink(),
            );
            let body = p.clipped(VIEW);
            if self.picker {
                for (i, language) in self.languages.iter().enumerate() {
                    let elem = CHOICE + i as u32;
                    if let Some(frame) = self.frame(elem).filter(|r| visible(*r)) {
                        widgets::draw_tv_view_option(
                            body,
                            f.measure,
                            frame,
                            &language.name,
                            selected == Some(elem),
                            self.language == i,
                        );
                    }
                }
            } else {
                if !self.rows.is_empty() {
                    line(
                        body,
                        f.measure,
                        Rect::new(244.5, 182.9 - self.scroll, 1431.0, 65.6),
                        msg::jellyfin_subtitles_editor_my(),
                        theme::size::DISPLAY,
                        theme::stock_text(),
                    );
                }
                for (index, row) in self.rows.iter().enumerate() {
                    let elem = ROW + index as u32;
                    if let Some(rect) = self.frame(elem).filter(|r| visible(*r)) {
                        let focused = selected == Some(elem);
                        if focused {
                            body.rrect(rect, 5.0, 5.0, theme::stock_accent());
                        }
                        let ink = if focused {
                            theme::TINT_WHITE
                        } else {
                            theme::stock_text()
                        };
                        let icon_frame = Rect::new(rect.x + 29.5, rect.cy() - 37.5, 75.0, 75.0);
                        body.rrect(icon_frame, 37.5, 37.5, theme::stock_accent());
                        icons::draw(
                            body,
                            Icon::StockClosedCaption,
                            icon_frame.inset(20.0),
                            theme::TINT_WHITE,
                        );
                        if !focused {
                            body.rrect(
                                Rect::new(rect.x, rect.y + rect.h - 1.0, rect.w, 1.0),
                                0.0,
                                0.0,
                                theme::JELLYFIN_DIALOG_DIVIDER,
                            );
                        }
                        line(
                            body,
                            f.measure,
                            Rect::new(rect.x + 132.0, rect.y + 10.0, rect.w - 148.0, 40.0),
                            &row.title,
                            theme::size::LABEL,
                            ink,
                        );
                        if let Some(path) = &row.path {
                            line(
                                body,
                                f.measure,
                                Rect::new(rect.x + 132.0, rect.y + 54.0, rect.w - 148.0, 36.0),
                                path,
                                theme::size::CAPTION,
                                if focused { ink } else { theme::stock_caption() },
                            );
                        }
                    }
                }
                if let Some(frame) = self.frame(LANGUAGE) {
                    let language = self
                        .languages
                        .get(self.language)
                        .map_or("", |language| language.name.as_str());
                    let y = frame.y;
                    line(
                        body,
                        f.measure,
                        Rect::new(244.5, y - 225.0, 1431.0, 65.6),
                        msg::jellyfin_subtitles_editor_search(),
                        theme::size::DISPLAY,
                        theme::stock_text(),
                    );
                    let file = self
                        .media_path
                        .rsplit(['/', '\\'])
                        .next()
                        .unwrap_or(&self.media_path);
                    line(
                        body,
                        f.measure,
                        Rect::new(244.5, y - 126.0, 70.0, 55.0),
                        msg::jellyfin_subtitles_editor_file(),
                        theme::size::LABEL,
                        theme::stock_caption(),
                    );
                    line(
                        body,
                        f.measure,
                        Rect::new(314.5, y - 126.0, 1361.0, 55.0),
                        file,
                        theme::size::LABEL,
                        theme::stock_text(),
                    );
                    widgets::draw_tv_form_select(
                        body,
                        f.measure,
                        frame,
                        msg::jellyfin_subtitles_editor_language(),
                        language,
                        selected == Some(LANGUAGE),
                    );
                }
                if let Some(rect) = self.frame(SEARCH) {
                    button(
                        body,
                        f.measure,
                        rect,
                        msg::jellyfin_subtitles_editor_submit(),
                        selected == Some(SEARCH),
                        theme::stock_accent(),
                    );
                }
                if let Some(rect) = self.frame(RELOAD) {
                    button(
                        body,
                        f.measure,
                        rect,
                        msg::jellyfin_subtitles_refresh(),
                        selected == Some(RELOAD),
                        theme::stock_button(),
                    );
                }
                for (index, result) in self.results.iter().enumerate() {
                    let elem = RESULT + index as u32;
                    if let Some(rect) = self.frame(elem).filter(|r| visible(*r)) {
                        let focused = selected == Some(elem);
                        if focused {
                            body.rrect(rect, 5.0, 5.0, theme::stock_accent());
                        }
                        let ink = if focused {
                            theme::TINT_WHITE
                        } else {
                            theme::stock_text()
                        };
                        icons::draw(
                            body,
                            Icon::StockClosedCaption,
                            Rect::new(rect.x + 20.0, rect.cy() - 20.0, 40.0, 40.0),
                            ink,
                        );
                        line(
                            body,
                            f.measure,
                            Rect::new(rect.x + 94.0, rect.y + 10.0, rect.w - 120.0, 40.0),
                            result.name.as_deref().unwrap_or(""),
                            theme::size::LABEL,
                            ink,
                        );
                        let detail = [
                            result.provider_name.as_deref(),
                            result.format.as_deref(),
                            result.language.as_deref(),
                        ]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" · ");
                        line(
                            body,
                            f.measure,
                            Rect::new(rect.x + 94.0, rect.y + 54.0, rect.w - 120.0, 36.0),
                            &detail,
                            theme::size::CAPTION,
                            if focused { ink } else { theme::stock_caption() },
                        );
                    }
                }
                if let Some(notice) = self.notice {
                    let y = if self.languages.is_empty() {
                        365.0
                    } else {
                        (self.results_y() - self.scroll).min(1000.0)
                    };
                    TextView::new(notice, theme::size::LABEL, theme::stock_caption())
                        .with_measure(f.measure)
                        .draw(body, Rect::new(244.5, y, 1431.0, 65.0));
                }
            }
        }
        for elem in self.keys() {
            if let Some(rect) = self.frame(elem) {
                let clip = if elem == BACK || self.confirm.is_some() {
                    Rect::FULL
                } else {
                    VIEW
                };
                if clip == Rect::FULL || visible(rect) {
                    f.stop(
                        p,
                        Stop {
                            key: self.key(elem),
                            rect,
                            rest_rect: rect,
                            clip,
                            hover: Hover::Focus,
                            activate: Activate::Direct,
                        },
                    );
                }
            }
        }
    }
}

impl LogicalState for SubtitleEditor {
    fn write(&self, c: &mut Canon) {
        c.u32(u32::from(self.target.sid.raw()))
            .str(&self.target.rk)
            .str(&self.target.part)
            .u32(self.binding.0)
            .u32(self.binding.1)
            .u32(self.selected)
            .seq(self.rows.len());
        for row in &self.rows {
            c.u64(row.index as u64)
                .str(&row.title)
                .option(row.path.as_deref(), |c, path| {
                    c.str(path);
                })
                .bool(row.external);
        }
        c.str(&self.media_path).seq(self.languages.len());
        for language in &self.languages {
            c.str(&language.code).str(&language.name);
        }
        c.u32(self.language as u32)
            .bool(self.picker)
            .seq(self.results.len());
        for result in &self.results {
            for value in [
                result.id.as_deref(),
                result.name.as_deref(),
                result.provider_name.as_deref(),
                result.format.as_deref(),
                result.language.as_deref(),
            ] {
                c.option(value, |c, text| {
                    c.str(text);
                });
            }
            for value in [result.forced, result.is_hash_match, result.hearing_impaired] {
                c.option(value, |c, value| {
                    c.bool(value);
                });
            }
        }
        c.option(self.confirm, |c, index| {
            c.u32(index as u32);
        })
        .option(
            self.pending.as_ref().map(|(kind, _)| *kind as u32),
            |c, kind| {
                c.u32(kind);
            },
        )
        .bool(self.receipt.is_some())
        .str(self.notice.unwrap_or(""))
        .bool(self.unconfirmed)
        .f32(self.scroll)
        .bool(self.changed);
    }
    fn probe(&self, out: &mut String) {
        out.push_str("subtitle_editor");
    }
}
