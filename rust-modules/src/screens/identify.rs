//! Native stock movie identification using the signed administrator's own Jellyfin server.
use crate::jf::identify::{Candidate, Criteria, Error, Form, Target};
use crate::screens::registry::{AppFx, AppLike, ContentReq};
use crate::ui::{
    frame::Budget,
    icons::{self, Icon},
    label::{HAlign, Label},
    screen::{
        Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Enter, FocusTarget, Focusable,
        GroupKind, GroupSpec, Hover, Placed, RenderStrategy, Screen, ScreenEvent, Seat, Step, Stop,
    },
    text_buffer::TextBuffer,
    text_view::TextView,
    theme, widgets, Rect,
};
use nj_machine::machine::{
    Canon, Cx, Delivery, Edge, Effects, EntryId, FocusKey, Fx, GroupId, Handled, InputKind,
    InstanceId, Key, LogicalState, Machine, MachineId, TextEdit,
};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(crate) const NAME: &str = "identify";
pub(crate) const SHAPE:&str="Identify{sid:u32,rk:str,binding:(u32,u32),focus:u32,mode:str,providers:[{key:str,name:str,kind:?str}],values:[str],editing:?(u32,str,u32),results:[{name:str,year:?u32,provider:str,image:str}],replace_images:bool,pending:bool,notice:?str,scroll:f32}";
const BACK: u32 = 1;
const SUBMIT: u32 = 2;
const IMAGES: u32 = 3;
const FIRST: u32 = 100;
const RESULT: u32 = 1000;
const GROUP: GroupId = GroupId(0);
const BACK_FRAME: Rect = Rect::new(21.3, 20.3, 75.0, 75.0);
const VIEW: Rect = Rect::new(0.0, 129.0, 1920.0, 951.0);
const X: f32 = 244.5;
const W: f32 = 1431.0;
const ROW: f32 = 157.53;
const COLS: usize = 5;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Form,
    Results,
    Confirm(usize),
}
enum Receipt {
    Read(Receiver<Result<Form, Error>>),
    Search(Receiver<Result<Vec<Candidate>, Error>>),
    Apply(Receiver<Result<(), Error>>),
}
enum Reply {
    Read(Result<Form, Error>),
    Search(Result<Vec<Candidate>, Error>),
    Apply(Result<(), Error>),
}
impl Receipt {
    fn poll(&self) -> Option<Reply> {
        fn poll<T>(rx: &Receiver<Result<T, Error>>) -> Option<Result<T, Error>> {
            match rx.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Disconnected) => Some(Err(Error::Unavailable)),
                Err(TryRecvError::Empty) => None,
            }
        }
        match self {
            Self::Read(rx) => poll(rx).map(Reply::Read),
            Self::Search(rx) => poll(rx).map(Reply::Search),
            Self::Apply(rx) => poll(rx).map(Reply::Apply),
        }
    }
}
pub(crate) struct IdentifyScreen {
    entry: EntryId,
    instance: InstanceId,
    target: Target,
    form: Option<Form>,
    values: Vec<String>,
    mode: Mode,
    selected: u32,
    editing: Option<(u32, TextBuffer)>,
    results: Vec<Candidate>,
    replace_images: bool,
    receipt: Option<Receipt>,
    notice: Option<&'static str>,
    scroll: f32,
}
impl IdentifyScreen {
    pub(crate) fn new(entry: EntryId, instance: InstanceId, target: Target) -> Self {
        Self {
            entry,
            instance,
            target,
            form: None,
            values: Vec::new(),
            mode: Mode::Form,
            selected: BACK,
            editing: None,
            results: Vec::new(),
            replace_images: true,
            receipt: None,
            notice: None,
            scroll: 0.0,
        }
    }
    fn key(&self, elem: u32) -> FocusKey<u32> {
        FocusKey {
            entry: self.entry,
            elem,
        }
    }
    fn keys(&self) -> Vec<u32> {
        let mut keys = vec![BACK];
        if self.receipt.is_some() || self.form.is_none() {
            return keys;
        }
        match self.mode {
            Mode::Form => {
                keys.extend(FIRST..FIRST + self.values.len() as u32);
                keys.push(SUBMIT);
            }
            Mode::Results => keys.extend(RESULT..RESULT + self.results.len() as u32),
            Mode::Confirm(_) => keys.extend([IMAGES, SUBMIT]),
        }
        keys
    }
    fn frame(&self, elem: u32) -> Option<Rect> {
        if elem == BACK {
            return Some(BACK_FRAME);
        }
        if !self.keys().contains(&elem) {
            return None;
        }
        let rect = match self.mode {
            Mode::Form => {
                let base = if self.form.as_ref().is_some_and(|form| form.path.is_empty()) {
                    258.0
                } else {
                    376.08
                };
                if elem == SUBMIT {
                    Rect::new(
                        798.0,
                        base + self.values.len() as f32 * ROW - 2.7,
                        324.0,
                        85.0,
                    )
                } else {
                    Rect::new(X, base + (elem - FIRST) as f32 * ROW, W, 65.75)
                }
            }
            Mode::Results => {
                let i = (elem - RESULT) as usize;
                Rect::new(
                    54.0 + (i % COLS) as f32 * 362.39,
                    260.0 + (i / COLS) as f32 * 520.0,
                    330.0,
                    505.0,
                )
            }
            Mode::Confirm(_) => {
                if elem == IMAGES {
                    Rect::new(X, 550.0, W, 69.4)
                } else {
                    Rect::new(798.0, 680.0, 324.0, 85.0)
                }
            }
        };
        Some(Rect::new(rect.x, rect.y - self.scroll, rect.w, rect.h))
    }
    fn scroll_to(&mut self, elem: u32) {
        if elem == BACK {
            self.scroll = 0.0;
            return;
        }
        if let Some(rect) = self.frame(elem) {
            if rect.y < 210.0 {
                self.scroll = (self.scroll + rect.y - 210.0).max(0.0);
            } else if rect.y + rect.h > 1060.0 {
                self.scroll += rect.y + rect.h - 1060.0;
            }
        }
    }
    fn focus<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        self.selected = elem;
        self.scroll_to(elem);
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
        if self.editing.is_some() {
            self.finish(fx, true);
            return;
        }
        fx.push(Fx::App(AppFx::Content(ContentReq::Back)));
    }
    fn finish<H: AppLike>(&mut self, fx: &mut Effects<'_, H>, notify: bool) {
        if let Some((elem, buffer)) = self.editing.take() {
            let index = (elem - FIRST) as usize;
            if let Some(value) = self.values.get_mut(index) {
                *value = buffer.into_text();
            }
            if notify {
                fx.push(Fx::Deliver(
                    MachineId::Instance(self.instance),
                    Delivery::Keyboard { up: false },
                ));
            }
            fx.invalidate(Provenance::Input);
        }
    }
    fn begin<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if let Some(value) = self.values.get((elem - FIRST) as usize) {
            self.editing = Some((elem, TextBuffer::new(value.clone(), value.len())));
            self.notice = None;
            fx.push(Fx::Deliver(
                MachineId::Instance(self.instance),
                Delivery::Keyboard { up: true },
            ));
            fx.invalidate(Provenance::Input);
        }
    }
    fn search<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        let Some(form) = self.form.clone() else {
            return;
        };
        let name = self.values.first().cloned().unwrap_or_default();
        let year = match self.values.get(1).map(|value| value.trim()) {
            Some(value) if !value.is_empty() => match value.parse::<u32>() {
                Ok(year) if (1800..=9999).contains(&year) => Some(year),
                _ => {
                    self.notice = Some(msg::jellyfin_metadata_invalid());
                    self.focus(FIRST + 1, fx);
                    return;
                }
            },
            _ => None,
        };
        let ids = form
            .providers
            .iter()
            .zip(self.values.iter().skip(2))
            .filter(|(_, value)| !value.trim().is_empty())
            .map(|(provider, value)| (provider.key.clone(), value.clone()))
            .collect::<std::collections::BTreeMap<_, _>>();
        if name.trim().is_empty() && ids.is_empty() {
            self.notice = Some(msg::jellyfin_identify_required());
            self.focus(FIRST, fx);
            return;
        }
        let criteria = Criteria { name, year, ids };
        let (reply, rx) = mpsc::channel();
        self.receipt = Some(Receipt::Search(rx));
        self.notice = None;
        fx.push(Fx::App(AppFx::MediaIdentifySearch {
            form,
            criteria,
            reply,
        }));
        self.focus(BACK, fx);
    }
    fn activate<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if self.editing.is_some() {
            self.finish(fx, true);
            return;
        }
        if !self.keys().contains(&elem) {
            return;
        }
        if elem == BACK {
            self.back(fx);
            return;
        }
        match self.mode {
            Mode::Form => {
                if elem == SUBMIT {
                    self.search(fx)
                } else {
                    self.begin(elem, fx)
                }
            }
            Mode::Results => {
                let index = (elem - RESULT) as usize;
                if self.results.get(index).is_some() {
                    self.mode = Mode::Confirm(index);
                    self.replace_images = true;
                    self.scroll = 0.0;
                    self.focus(SUBMIT, fx);
                }
            }
            Mode::Confirm(index) => {
                if elem == IMAGES {
                    self.replace_images = !self.replace_images;
                } else if elem == SUBMIT {
                    if let Some(candidate) = self.results.get(index).cloned() {
                        let (reply, rx) = mpsc::channel();
                        self.receipt = Some(Receipt::Apply(rx));
                        fx.push(Fx::App(AppFx::MediaIdentifyApply {
                            candidate,
                            replace_images: self.replace_images,
                            reply,
                        }));
                        self.focus(BACK, fx);
                    }
                }
            }
        }
        fx.invalidate(Provenance::Input);
    }
    fn tick<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        let Some(reply) = self.receipt.as_ref().and_then(Receipt::poll) else {
            return;
        };
        self.receipt = None;
        match reply {
            Reply::Read(Ok(form)) => {
                self.values = vec![String::new(); form.providers.len() + 2];
                self.form = Some(form);
                self.focus(FIRST, fx);
            }
            Reply::Search(Ok(results)) => {
                self.results = results;
                self.mode = Mode::Results;
                self.scroll = 0.0;
                self.focus(
                    if self.results.is_empty() {
                        BACK
                    } else {
                        RESULT
                    },
                    fx,
                );
            }
            Reply::Apply(Ok(())) => {
                fx.push(Fx::App(AppFx::Content(ContentReq::MediaMetadataEdited {
                    sid: self.target.sid,
                    key: self.target.key.clone(),
                    binding: self.target.binding,
                })))
            }
            Reply::Search(Err(Error::Invalid)) => {
                self.notice = Some(msg::jellyfin_identify_required());
                self.focus(FIRST, fx);
            }
            _ => {
                self.notice = Some(msg::jellyfin_metadata_error());
                self.form = None;
                self.focus(BACK, fx);
            }
        }
        fx.invalidate(Provenance::Input);
    }
    fn label(&self, index: usize) -> String {
        match index {
            0 => msg::jellyfin_identify_name().into(),
            1 => msg::jellyfin_identify_year().into(),
            i => self
                .form
                .as_ref()
                .and_then(|form| form.providers.get(i - 2))
                .map(|provider| {
                    let mut name = provider.name.clone();
                    if let Some(kind) = provider.kind.as_deref().filter(|kind| !kind.is_empty()) {
                        name.push(' ');
                        name.push_str(if kind == "Collection" {
                            msg::jellyfin_identify_collection()
                        } else {
                            kind
                        });
                    }
                    msg::jellyfin_identify_provider().replace('\u{fffc}', &name)
                })
                .unwrap_or_default(),
        }
    }
}
impl<H: AppLike> Machine<H> for IdentifyScreen {
    type Ev = ScreenEvent<H>;
    fn step(&mut self, event: &Self::Ev, _: &Cx<'_, H>, fx: &mut Effects<'_, H>) -> Handled {
        match event {
            ScreenEvent::Mount => {
                let (reply, rx) = mpsc::channel();
                self.receipt = Some(Receipt::Read(rx));
                fx.push(Fx::App(AppFx::MediaIdentifyRead {
                    target: self.target.clone(),
                    reply,
                }));
                self.focus(BACK, fx);
            }
            ScreenEvent::WillLeave(_) | ScreenEvent::Unmount | ScreenEvent::Cover => {
                if self.editing.take().is_some() {
                    fx.push(Fx::Deliver(
                        MachineId::Instance(self.instance),
                        Delivery::Keyboard { up: false },
                    ));
                }
            }
            ScreenEvent::FocusMoved { to, .. } => {
                self.selected = to.elem;
                self.scroll_to(to.elem);
                fx.invalidate(Provenance::Input);
            }
            ScreenEvent::Activate(elem) => self.activate(*elem, fx),
            ScreenEvent::Tick(_) => self.tick(fx),
            ScreenEvent::Input(input) => match &input.kind {
                InputKind::SystemKeyboard(false) => self.finish(fx, false),
                InputKind::Text(edit) if self.editing.is_some() => {
                    if let Some((_, buffer)) = &mut self.editing {
                        buffer.edit(edit);
                    }
                    fx.invalidate(Provenance::Input);
                }
                InputKind::Key { key, edge, sym, .. } if *edge != Edge::Up => {
                    if let Some((_, buffer)) = &mut self.editing {
                        if *sym == crate::ui::consts::SDLK_BACKSPACE {
                            buffer.edit(&TextEdit::Backspace);
                        } else if *sym == crate::ui::consts::SDLK_CLEAR {
                            buffer.edit(&TextEdit::Clear);
                        } else {
                            match key {
                                Key::Back | Key::Ok => self.finish(fx, true),
                                Key::Left => buffer.edit(&TextEdit::Left),
                                Key::Right => buffer.edit(&TextEdit::Right),
                                Key::Up | Key::Down => {
                                    self.finish(fx, true);
                                    return Handled::No;
                                }
                                _ => return Handled::No,
                            }
                        }
                        fx.invalidate(Provenance::Input);
                    } else if *key == Key::Back {
                        self.back(fx);
                    } else {
                        return Handled::No;
                    }
                }
                InputKind::Wheel { dy } if self.editing.is_none() => {
                    let end = self
                        .keys()
                        .into_iter()
                        .filter(|key| *key != BACK)
                        .filter_map(|key| self.frame(key))
                        .map(|rect| rect.y + rect.h + self.scroll)
                        .fold(0.0, f32::max);
                    self.scroll = (self.scroll - *dy * 108.0).clamp(0.0, (end - 1060.0).max(0.0));
                    fx.invalidate(Provenance::Input);
                }
                _ => return Handled::No,
            },
            _ => return Handled::No,
        }
        Handled::Yes
    }
}
impl<H: AppLike> Focusable<H> for IdentifyScreen {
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
        let elem = if self.mode == Mode::Results && key.elem >= RESULT {
            let i = (key.elem - RESULT) as usize;
            match dir {
                Dir::Left => (i % COLS > 0).then(|| key.elem - 1),
                Dir::Right => {
                    (i % COLS + 1 < COLS && i + 1 < self.results.len()).then(|| key.elem + 1)
                }
                Dir::Up => {
                    if i >= COLS {
                        Some(key.elem - COLS as u32)
                    } else {
                        Some(BACK)
                    }
                }
                Dir::Down => (i + COLS < self.results.len()).then(|| key.elem + COLS as u32),
            }
        } else {
            keys.iter()
                .position(|k| *k == key.elem)
                .and_then(|i| match dir {
                    Dir::Up => i.checked_sub(1).map(|p| keys[p]),
                    Dir::Down => keys.get(i + 1).copied(),
                    _ => None,
                })
        };
        elem.map_or(Step::Edge, |elem| Step::Move(self.key(elem)))
    }
    fn place(&self, elem: &u32, _: &Cx<'_, H>, _: At) -> Option<Placed> {
        let rect = self.frame(*elem)?;
        Some(Placed {
            rect,
            rest_rect: rect,
            clip: if *elem == BACK { Rect::FULL } else { VIEW },
            index: self.keys().iter().position(|k| k == elem).map(|i| i as u32),
        })
    }
    fn reconcile(&self, want: FocusKey<u32>, _: &Cx<'_, H>) -> FocusKey<u32> {
        if self.keys().contains(&want.elem) {
            want
        } else {
            self.key(BACK)
        }
    }
    fn seat(&self, _: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(if self.keys().contains(&self.selected) {
            self.selected
        } else {
            BACK
        })
    }
}
impl<H: AppLike> Screen<H> for IdentifyScreen {
    fn name(&self) -> &'static str {
        NAME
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
        TextView::new(
            msg::jellyfin_identify_title(),
            theme::size::HEADLINE,
            theme::stock_header_ink(),
        )
        .with_measure(f.measure)
        .max_lines(1)
        .draw(p, Rect::new(112.0, 53.0, 1400.0, 43.0));
        let body = p.clipped(VIEW);
        if self.receipt.is_some() || self.form.is_none() {
            if let Some(text) = self.notice.or_else(|| {
                self.receipt
                    .is_some()
                    .then_some(msg::jellyfin_metadata_loading())
            }) {
                TextView::new(text, theme::size::LABEL, theme::stock_text())
                    .with_measure(f.measure)
                    .h(HAlign::Center)
                    .draw(body, Rect::new(X, 454.0, W, 100.0));
            }
        } else if self.mode == Mode::Form {
            TextView::new(
                msg::jellyfin_identify_help(),
                theme::size::LABEL,
                theme::stock_text(),
            )
            .with_measure(f.measure)
            .draw(body, Rect::new(X, 169.58 - self.scroll, W, 64.0));
            if let Some(form) = self.form.as_ref().filter(|form| !form.path.is_empty()) {
                TextView::new(
                    msg::jellyfin_metadata_path(),
                    theme::size::LABEL,
                    theme::stock_text(),
                )
                .with_measure(f.measure)
                .max_lines(1)
                .draw(body, Rect::new(X, 242.0 - self.scroll, W, 42.0));
                TextView::new(&form.path, theme::size::LABEL, theme::stock_caption())
                    .with_measure(f.measure)
                    .max_lines(2)
                    .draw(body, Rect::new(X, 280.0 - self.scroll, W, 75.0));
            }
            for (i, value) in self.values.iter().enumerate() {
                let elem = FIRST + i as u32;
                let Some(frame) = self.frame(elem) else {
                    continue;
                };
                if frame.y + frame.h < VIEW.y || frame.y > 1080.0 {
                    continue;
                }
                let focused = selected == Some(elem);
                let label = self.label(i);
                let text = f
                    .measure
                    .fit_line(&label, frame.w, theme::size::LABEL, false);
                Label::new(text.as_ptr(), theme::size::LABEL, theme::stock_text())
                    .draw(body, Rect::new(frame.x, frame.y - 47.0, frame.w, 44.0));
                body.rrect(frame, 5.0, 5.0, theme::stock_field());
                if focused {
                    body.rring(frame, 5.0, 2.0, theme::stock_select_focus());
                }
                let edit =
                    self.editing
                        .as_ref()
                        .filter(|(key, _)| *key == elem)
                        .map(|(_, buffer)| {
                            let mut text = buffer.text().to_owned();
                            text.insert(buffer.caret(), '|');
                            text
                        });
                TextView::new(
                    edit.as_deref().unwrap_or(value),
                    theme::size::LABEL,
                    theme::stock_text(),
                )
                .with_measure(f.measure)
                .max_lines(1)
                .draw(body, frame.inset(11.0));
            }
        } else if self.mode == Mode::Results {
            TextView::new(
                msg::jellyfin_identify_results(),
                theme::size::DISPLAY,
                theme::stock_text(),
            )
            .with_measure(f.measure)
            .max_lines(1)
            .draw(body, Rect::new(54.0, 175.125 - self.scroll, 1812.0, 65.6));
            for (i, result) in self.results.iter().enumerate() {
                let elem = RESULT + i as u32;
                let Some(rect) = self.frame(elem) else {
                    continue;
                };
                if rect.y + rect.h < VIEW.y || rect.y > 1080.0 {
                    continue;
                }
                let art = result.art();
                let image = Rect::new(rect.x + 15.0, rect.y + 10.0, rect.w - 30.0, 360.0);
                widgets::card(
                    body,
                    image,
                    widgets::Art::Jellyfin {
                        sid: self.target.sid.raw(),
                        key: &art,
                        res: (image.w as i32, image.h as i32),
                        title: &result.name,
                        fallback: widgets::JellyfinCard::Media {
                            icon: None,
                            watched: false,
                        },
                    },
                    6.0,
                    selected == Some(elem),
                    1.05,
                    0.0,
                );
                for (line, text) in [
                    &result.name,
                    &result.provider,
                    &result.year.map(|year| year.to_string()).unwrap_or_default(),
                ]
                .into_iter()
                .enumerate()
                {
                    let label = f
                        .measure
                        .fit_line(text, rect.w - 16.0, theme::size::LABEL, false);
                    Label::new(label.as_ptr(), theme::size::LABEL, theme::stock_text())
                        .h(HAlign::Center)
                        .draw(
                            body,
                            Rect::new(rect.x, rect.y + 380.0 + line as f32 * 40.0, rect.w, 40.0),
                        );
                }
            }
        } else if let Mode::Confirm(index) = self.mode {
            if let Some(result) = self.results.get(index) {
                let art = result.art();
                let image = Rect::new(X, 220.0, 160.0, 240.0);
                widgets::card(
                    body,
                    image,
                    widgets::Art::Jellyfin {
                        sid: self.target.sid.raw(),
                        key: &art,
                        res: (160, 240),
                        title: &result.name,
                        fallback: widgets::JellyfinCard::Media {
                            icon: None,
                            watched: false,
                        },
                    },
                    4.0,
                    false,
                    1.0,
                    0.0,
                );
                TextView::new(&result.name, theme::size::HEADLINE, theme::stock_text())
                    .with_measure(f.measure)
                    .max_lines(2)
                    .draw(body, Rect::new(X + 210.0, 265.0, W - 210.0, 100.0));
                if let Some(year) = result.year {
                    TextView::new(&year.to_string(), theme::size::LABEL, theme::stock_text())
                        .with_measure(f.measure)
                        .draw(body, Rect::new(X + 210.0, 370.0, W - 210.0, 45.0));
                }
                if let Some(rect) = self.frame(IMAGES) {
                    widgets::draw_tv_form_checkbox(
                        body,
                        f.measure,
                        rect,
                        msg::jellyfin_identify_replace_images(),
                        selected == Some(IMAGES),
                        self.replace_images,
                    );
                }
            }
        }
        if let Some(rect) = self.frame(SUBMIT) {
            let focused = selected == Some(SUBMIT);
            let paint = if focused { rect.scaled(1.15) } else { rect };
            body.rrect(paint, 5.0, 5.0, theme::stock_accent());
            let text = if self.mode == Mode::Form {
                msg::jellyfin_identify_search()
            } else {
                msg::jellyfin_identify_submit()
            };
            let text = f
                .measure
                .fit_line(text, paint.w - 32.0, theme::size::LABEL, true);
            Label::new(text.as_ptr(), theme::size::LABEL, theme::TINT_WHITE)
                .bold()
                .h(HAlign::Center)
                .draw(body, paint);
        }
        if let Some(notice) = self
            .notice
            .filter(|_| self.form.is_some() && self.receipt.is_none())
        {
            let rect = Rect::new(X, 1000.0, W, 65.0);
            p.rrect(rect, 5.0, 5.0, theme::stock_button());
            TextView::new(notice, theme::size::LABEL, theme::stock_text())
                .with_measure(f.measure)
                .h(HAlign::Center)
                .draw(p, rect);
        }
        for elem in self.keys() {
            if let Some(rect) = self.frame(elem) {
                f.stop(
                    p,
                    Stop {
                        key: self.key(elem),
                        rect,
                        rest_rect: rect,
                        clip: if elem == BACK { Rect::FULL } else { VIEW },
                        hover: Hover::Focus,
                        activate: Activate::Direct,
                    },
                );
            }
        }
    }
}
impl LogicalState for IdentifyScreen {
    fn write(&self, c: &mut Canon) {
        c.u32(u32::from(self.target.sid.raw()))
            .str(&self.target.key)
            .u32(self.target.binding.0)
            .u32(self.target.binding.1)
            .u32(self.selected)
            .str(&format!("{:?}", self.mode));
        let providers = self
            .form
            .as_ref()
            .map_or(&[][..], |form| form.providers.as_slice());
        c.seq(providers.len());
        for provider in providers {
            c.str(&provider.key)
                .str(&provider.name)
                .option(provider.kind.as_deref(), |c, kind| {
                    c.str(kind);
                });
        }
        c.seq(self.values.len());
        for value in &self.values {
            c.str(value);
        }
        c.option(self.editing.as_ref(), |c, (elem, buffer)| {
            c.u32(*elem).str(buffer.text()).u32(buffer.caret() as u32);
        });
        c.seq(self.results.len());
        for result in &self.results {
            c.str(&result.name)
                .option(result.year, |c, year| {
                    c.u32(year);
                })
                .str(&result.provider)
                .str(&result.image);
        }
        c.bool(self.replace_images)
            .bool(self.receipt.is_some())
            .option(self.notice, |c, notice| {
                c.str(notice);
            })
            .f32(self.scroll);
    }
    fn probe(&self, out: &mut String) {
        out.push_str(NAME);
    }
}
