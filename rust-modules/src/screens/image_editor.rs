//! Native Jellyfin television artwork editor: image cards, stock actions and provider search.
use crate::jf::image_editor::{
    Document, Error, Image, ImageType, Mutation, Results, Search, Target,
};
use crate::screens::registry::{AppFx, AppLike, ContentReq};
use crate::ui::{
    frame::Budget,
    icons::{self, Icon},
    label::{HAlign, Label},
    screen::{
        Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Enter, FocusTarget, Focusable,
        GroupKind, GroupSpec, Hover, Placed, RenderStrategy, Screen, ScreenEvent, Seat, Step, Stop,
    },
    text_view::TextView,
    theme, widgets, Painter, Rect,
};
use nj_machine::machine::{
    Canon, Cx, Delivery, Edge, Effects, EntryId, FocusKey, Fx, GroupId, Handled, InputKind,
    InstanceId, Key, LogicalState, Machine, MachineId, Measure,
};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(crate) const SHAPE:&str="ImageEditor{sid:u32,rk:str,binding:(u32,u32),focus:u32,mode:str,images:[{type:str,index:u32,tag:str,path:str,width:?u32,height:?u32}],providers:[str],search:(?str,?str,bool,u32),results:[{type:str,provider:str,url:str,thumbnail:?str,width:?u32,height:?u32,language:?str}],total:u32,pending:bool,failed:bool,changed:bool,scroll:f32}";
const BACK: u32 = 1;
const FIND: u32 = 2;
const BACKDROP_FIND: u32 = 3;
const SOURCE: u32 = 4;
const TYPE: u32 = 5;
const LANGUAGES: u32 = 6;
const PREVIOUS: u32 = 7;
const NEXT: u32 = 8;
const DELETE: u32 = 9;
const LEFT: u32 = 10;
const RIGHT: u32 = 11;
const SEARCH_SELECTED: u32 = 12;
const FIRST: u32 = 100;
const GROUP: GroupId = GroupId(0);
const BACK_FRAME: Rect = Rect::new(21.3, 20.3, 75.0, 75.0);
const VIEW: Rect = Rect::new(0.0, 129.0, 1920.0, 951.0);
const COLS: usize = 5;
const PITCH: f32 = 362.39;
const CARD_H: f32 = 310.75;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Local,
    Actions(usize),
    Remote,
    PickType,
    PickProvider,
}
enum Receipt {
    Read(Receiver<Result<Document, Error>>),
    Mutation(Receiver<Result<Document, Error>>),
    Search(Receiver<Result<Results, Error>>),
}
enum Reply {
    Document(Result<Document, Error>, bool),
    Search(Result<Results, Error>),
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
            Self::Read(rx) => poll(rx).map(|result| Reply::Document(result, false)),
            Self::Mutation(rx) => poll(rx).map(|result| Reply::Document(result, true)),
            Self::Search(rx) => poll(rx).map(Reply::Search),
        }
    }
}
pub(crate) struct ImageEditor {
    entry: EntryId,
    instance: InstanceId,
    target: Target,
    mode: Mode,
    selected: u32,
    doc: Option<Document>,
    search: Search,
    results: Option<Results>,
    receipt: Option<Receipt>,
    failed: bool,
    changed: bool,
    scroll: f32,
}
fn type_label(kind: ImageType) -> &'static str {
    match kind {
        ImageType::Primary => msg::jellyfin_artwork_primary(),
        ImageType::Art => msg::jellyfin_artwork_art(),
        ImageType::Backdrop => msg::jellyfin_artwork_backdrop(),
        ImageType::Banner => msg::jellyfin_artwork_banner(),
        ImageType::Logo => msg::jellyfin_artwork_logo(),
        ImageType::Thumb => msg::jellyfin_artwork_thumb(),
        ImageType::Disc => msg::jellyfin_artwork_disc(),
        ImageType::Box => msg::jellyfin_artwork_box(),
        ImageType::BoxRear => msg::jellyfin_artwork_box_rear(),
        ImageType::Menu => msg::jellyfin_artwork_menu(),
        ImageType::Screenshot => msg::jellyfin_artwork_screenshot(),
    }
}
fn dimensions(width: Option<u32>, height: Option<u32>) -> String {
    match (width, height) {
        (Some(w), Some(h)) => format!("{w} X {h}"),
        _ => String::new(),
    }
}
fn line(
    p: Painter,
    measure: &dyn Measure,
    frame: Rect,
    text: &str,
    size: i32,
    color: [f32; 4],
    center: bool,
) {
    let text = measure.fit_line(text, frame.w, size, false);
    let mut label = Label::new(text.as_ptr(), size, color);
    if center {
        label = label.h(HAlign::Center);
    }
    label.draw(p, frame);
}
fn contained(frame: Rect, w: Option<u32>, h: Option<u32>) -> Rect {
    let Some((w, h)) = w.zip(h).filter(|(w, h)| *w > 0 && *h > 0) else {
        return frame;
    };
    let aspect = w as f32 / h as f32;
    let width = frame.w.min(frame.h * aspect);
    let height = frame.h.min(frame.w / aspect);
    Rect::new(
        frame.cx() - width / 2.0,
        frame.cy() - height / 2.0,
        width,
        height,
    )
}
impl ImageEditor {
    pub(crate) fn new(entry: EntryId, instance: InstanceId, target: Target) -> Self {
        Self {
            entry,
            instance,
            target,
            mode: Mode::Local,
            selected: BACK,
            doc: None,
            search: Search {
                kind: Some(ImageType::Primary),
                ..Search::default()
            },
            results: None,
            receipt: None,
            failed: false,
            changed: false,
            scroll: 0.0,
        }
    }
    fn key(&self, elem: u32) -> FocusKey<u32> {
        FocusKey {
            entry: self.entry,
            elem,
        }
    }
    fn images(&self) -> &[Image] {
        self.doc.as_ref().map_or(&[], |doc| doc.images.as_slice())
    }
    fn standard_count(&self) -> usize {
        self.images()
            .iter()
            .filter(|row| row.image_type != ImageType::Backdrop)
            .count()
    }
    fn backdrop_y(&self) -> f32 {
        206.42 + 102.44 + self.standard_count().div_ceil(COLS) as f32 * CARD_H + 73.28
    }
    fn provider_names(&self) -> Vec<String> {
        self.doc
            .as_ref()
            .map(|doc| {
                doc.providers_for(self.search.kind.unwrap_or(ImageType::Primary))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }
    fn actions(&self, index: usize) -> Vec<u32> {
        let Some(image) = self.images().get(index) else {
            return vec![BACK];
        };
        let mut keys = vec![DELETE];
        if image.image_type == ImageType::Backdrop {
            if image.index() > 0
                && self.images().iter().any(|row| {
                    row.image_type == image.image_type && row.index() + 1 == image.index()
                })
            {
                keys.push(LEFT);
            }
            if self
                .images()
                .iter()
                .any(|row| row.image_type == image.image_type && row.index() == image.index() + 1)
            {
                keys.push(RIGHT);
            }
        }
        if self
            .doc
            .as_ref()
            .is_some_and(|doc| !doc.providers.is_empty())
        {
            keys.push(SEARCH_SELECTED);
        }
        keys
    }
    fn keys(&self) -> Vec<u32> {
        let mut keys = vec![BACK];
        if self.receipt.is_some() || self.failed || self.doc.is_none() {
            return keys;
        }
        match self.mode {
            Mode::Local => {
                if self
                    .doc
                    .as_ref()
                    .is_some_and(|doc| !doc.providers.is_empty())
                {
                    keys.push(FIND);
                }
                keys.extend(FIRST..FIRST + self.standard_count() as u32);
                if self.standard_count() < self.images().len()
                    && self
                        .doc
                        .as_ref()
                        .is_some_and(|doc| !doc.providers.is_empty())
                {
                    keys.push(BACKDROP_FIND);
                }
                keys.extend(
                    FIRST + self.standard_count() as u32..FIRST + self.images().len() as u32,
                );
            }
            Mode::Actions(index) => keys.extend(self.actions(index)),
            Mode::Remote => {
                keys.extend([SOURCE, TYPE, LANGUAGES]);
                if self.search.start > 0 {
                    keys.push(PREVIOUS);
                }
                if let Some(results) = &self.results {
                    if self.search.start + results.images.len() < results.total_record_count {
                        keys.push(NEXT);
                    }
                    keys.extend(FIRST..FIRST + results.images.len() as u32);
                }
            }
            Mode::PickType => keys.extend(FIRST..FIRST + ImageType::ALL.len() as u32),
            Mode::PickProvider => {
                keys.extend(FIRST..FIRST + 1 + self.provider_names().len() as u32)
            }
        }
        keys
    }
    fn frame(&self, elem: u32) -> Option<Rect> {
        if elem == BACK {
            return Some(BACK_FRAME);
        }
        match self.mode {
            Mode::Local => match elem {
                FIND => Some(Rect::new(240.0, 204.7, 69.1, 69.1)),
                BACKDROP_FIND => Some(Rect::new(310.6, self.backdrop_y() - 1.75, 69.1, 69.1)),
                _ => {
                    let index = elem.checked_sub(FIRST)? as usize;
                    self.images().get(index)?;
                    let standard = self.standard_count();
                    let (i, y) = if index < standard {
                        (index, 308.86)
                    } else {
                        (index - standard, self.backdrop_y() + 102.44)
                    };
                    Some(Rect::new(
                        54.0 + (i % COLS) as f32 * PITCH,
                        y + (i / COLS) as f32 * CARD_H,
                        PITCH,
                        CARD_H,
                    ))
                }
            },
            Mode::Actions(index) => {
                let items = self.actions(index);
                let i = items.iter().position(|key| *key == elem)?;
                Some(Rect::new(
                    865.25,
                    (1080.0 - items.len() as f32 * 76.9) / 2.0 + i as f32 * 76.9,
                    189.5,
                    76.9,
                ))
            }
            Mode::Remote => match elem {
                SOURCE => Some(Rect::new(300.0, 260.0, 310.0, 69.4)),
                TYPE => Some(Rect::new(642.0, 260.0, 310.0, 69.4)),
                LANGUAGES => Some(Rect::new(1180.0, 260.0, 450.0, 69.4)),
                PREVIOUS => Some(Rect::new(980.0, 260.0, 75.0, 69.4)),
                NEXT => Some(Rect::new(1070.0, 260.0, 75.0, 69.4)),
                _ => {
                    let i = elem.checked_sub(FIRST)? as usize;
                    self.results.as_ref()?.images.get(i)?;
                    Some(Rect::new(
                        54.0 + (i % COLS) as f32 * PITCH,
                        385.0 + (i / COLS) as f32 * CARD_H,
                        PITCH,
                        CARD_H,
                    ))
                }
            },
            Mode::PickType | Mode::PickProvider => {
                let i = elem.checked_sub(FIRST)? as usize;
                Some(Rect::new(575.0, 220.0 + i as f32 * 76.9, 770.0, 76.9))
            }
        }
    }
    fn placed_frame(&self, elem: u32) -> Option<Rect> {
        let rect = self.frame(elem)?;
        if elem == BACK || matches!(self.mode, Mode::Actions(_)) {
            Some(rect)
        } else {
            Some(Rect::new(rect.x, rect.y - self.scroll, rect.w, rect.h))
        }
    }
    fn scroll_to(&mut self, elem: u32) {
        if elem == BACK {
            self.scroll = 0.0;
            return;
        }
        if let Some(rect) = self.placed_frame(elem) {
            if rect.y < 190.0 {
                self.scroll = (self.scroll + rect.y - 190.0).max(0.0);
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
    fn mode<H: AppLike>(&mut self, mode: Mode, elem: u32, fx: &mut Effects<'_, H>) {
        self.mode = mode;
        self.scroll = 0.0;
        self.focus(elem, fx);
    }
    fn back<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.receipt.is_some() {
            return;
        }
        if self.failed {
            if self.changed {
                fx.push(Fx::App(AppFx::Content(ContentReq::MediaMetadataEdited {
                    sid: self.target.sid,
                    key: self.target.key.clone(),
                    binding: self.target.binding,
                })));
            } else {
                fx.push(Fx::App(AppFx::Content(ContentReq::Back)));
            }
            return;
        }
        match self.mode {
            Mode::Actions(index) => self.mode(Mode::Local, FIRST + index as u32, fx),
            Mode::PickType => self.mode(Mode::Remote, TYPE, fx),
            Mode::PickProvider => self.mode(Mode::Remote, SOURCE, fx),
            Mode::Remote => self.mode(
                Mode::Local,
                if self
                    .doc
                    .as_ref()
                    .is_some_and(|doc| !doc.providers.is_empty())
                {
                    FIND
                } else {
                    BACK
                },
                fx,
            ),
            Mode::Local if self.changed => {
                fx.push(Fx::App(AppFx::Content(ContentReq::MediaMetadataEdited {
                    sid: self.target.sid,
                    key: self.target.key.clone(),
                    binding: self.target.binding,
                })))
            }
            _ => fx.push(Fx::App(AppFx::Content(ContentReq::Back))),
        }
    }
    fn find<H: AppLike>(&mut self, kind: ImageType, fx: &mut Effects<'_, H>) {
        self.search = Search {
            kind: Some(kind),
            ..Search::default()
        };
        self.request_search(fx);
    }
    fn request_search<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        self.mode = Mode::Remote;
        self.scroll = 0.0;
        self.failed = false;
        self.results = None;
        let (reply, rx) = mpsc::channel();
        self.receipt = Some(Receipt::Search(rx));
        fx.push(Fx::App(AppFx::MediaArtworkSearch {
            target: self.target.clone(),
            search: self.search.clone(),
            reply,
        }));
        self.focus(BACK, fx);
    }
    fn mutate<H: AppLike>(&mut self, operation: Mutation, fx: &mut Effects<'_, H>) {
        let (reply, rx) = mpsc::channel();
        self.receipt = Some(Receipt::Mutation(rx));
        fx.push(Fx::App(AppFx::MediaArtworkMutate {
            target: self.target.clone(),
            operation,
            reply,
        }));
        self.mode(Mode::Local, BACK, fx);
    }
    fn activate<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if !self.keys().contains(&elem) {
            return;
        }
        if elem == BACK {
            self.back(fx);
            return;
        }
        match self.mode {
            Mode::Local => match elem {
                FIND => self.find(ImageType::Primary, fx),
                BACKDROP_FIND => self.find(ImageType::Backdrop, fx),
                key => self.mode(Mode::Actions((key - FIRST) as usize), DELETE, fx),
            },
            Mode::Actions(index) => {
                let Some(image) = self.images().get(index).cloned() else {
                    return;
                };
                match elem {
                    DELETE => self.mutate(Mutation::Delete(image), fx),
                    LEFT | RIGHT => {
                        let next = if elem == LEFT {
                            image.index().checked_sub(1)
                        } else {
                            image.index().checked_add(1)
                        };
                        if let Some(other) = next
                            .and_then(|next| {
                                self.images().iter().find(|row| {
                                    row.image_type == ImageType::Backdrop && row.index() == next
                                })
                            })
                            .cloned()
                        {
                            self.mutate(
                                Mutation::Swap {
                                    from: image,
                                    to: other,
                                },
                                fx,
                            );
                        }
                    }
                    SEARCH_SELECTED => self.find(image.image_type, fx),
                    _ => {}
                }
            }
            Mode::Remote => match elem {
                SOURCE => self.mode(Mode::PickProvider, FIRST, fx),
                TYPE => self.mode(Mode::PickType, FIRST, fx),
                LANGUAGES => {
                    self.search.all_languages = !self.search.all_languages;
                    self.search.start = 0;
                    self.request_search(fx);
                }
                PREVIOUS => {
                    self.search.start = self.search.start.saturating_sub(30);
                    self.request_search(fx);
                }
                NEXT => {
                    self.search.start += 30;
                    self.request_search(fx);
                }
                key => {
                    if let Some(image) = self
                        .results
                        .as_ref()
                        .and_then(|r| r.images.get((key - FIRST) as usize))
                        .cloned()
                    {
                        self.mutate(Mutation::Download(image), fx);
                    }
                }
            },
            Mode::PickType => {
                if let Some(kind) = ImageType::ALL.get((elem - FIRST) as usize) {
                    self.search.kind = Some(*kind);
                    self.search.provider = None;
                    self.search.start = 0;
                    self.request_search(fx);
                }
            }
            Mode::PickProvider => {
                self.search.provider = elem
                    .checked_sub(FIRST + 1)
                    .and_then(|i| self.provider_names().get(i as usize).cloned());
                self.search.start = 0;
                self.request_search(fx);
            }
        }
    }
    fn tick<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        let Some(reply) = self.receipt.as_ref().and_then(Receipt::poll) else {
            return;
        };
        self.receipt = None;
        match reply {
            Reply::Document(Ok(doc), changed) => {
                self.doc = Some(doc);
                self.changed |= changed;
                let elem = if self
                    .doc
                    .as_ref()
                    .is_some_and(|doc| !doc.providers.is_empty())
                {
                    FIND
                } else if !self.images().is_empty() {
                    FIRST
                } else {
                    BACK
                };
                self.mode(Mode::Local, elem, fx);
            }
            Reply::Search(Ok(results)) => {
                self.results = Some(results);
                self.mode(Mode::Remote, TYPE, fx);
            }
            _ => {
                self.failed = true;
                self.focus(BACK, fx);
            }
        }
        fx.invalidate(Provenance::Input);
    }
}
impl<H: AppLike> Machine<H> for ImageEditor {
    type Ev = ScreenEvent<H>;
    fn step(&mut self, event: &Self::Ev, _: &Cx<'_, H>, fx: &mut Effects<'_, H>) -> Handled {
        match event {
            ScreenEvent::Mount => {
                let (reply, rx) = mpsc::channel();
                self.receipt = Some(Receipt::Read(rx));
                fx.push(Fx::App(AppFx::MediaArtworkRead {
                    target: self.target.clone(),
                    reply,
                }));
                self.focus(BACK, fx);
            }
            ScreenEvent::FocusMoved { to, .. } => {
                self.selected = to.elem;
                self.scroll_to(to.elem);
                fx.invalidate(Provenance::Input);
            }
            ScreenEvent::Activate(elem) => self.activate(*elem, fx),
            ScreenEvent::Tick(_) => self.tick(fx),
            ScreenEvent::Input(input) => match input.kind {
                InputKind::Key {
                    key: Key::Back,
                    edge: Edge::Down,
                    ..
                } => self.back(fx),
                InputKind::Wheel { dy } if !matches!(self.mode, Mode::Actions(_)) => {
                    let end = self
                        .keys()
                        .into_iter()
                        .filter(|key| *key != BACK)
                        .filter_map(|key| self.frame(key))
                        .map(|r| r.y + r.h)
                        .fold(0.0, f32::max);
                    self.scroll = (self.scroll - dy * 108.0).clamp(0.0, (end - 1060.0).max(0.0));
                    fx.invalidate(Provenance::Input);
                }
                _ => return Handled::No,
            },
            _ => return Handled::No,
        }
        Handled::Yes
    }
}
impl<H: AppLike> Focusable<H> for ImageEditor {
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
        let Some(from) = self.frame(key.elem) else {
            return Step::Edge;
        };
        let next = self
            .keys()
            .into_iter()
            .filter(|elem| *elem != key.elem)
            .filter_map(|elem| {
                let rect = self.frame(elem)?;
                let dx = rect.cx() - from.cx();
                let dy = rect.cy() - from.cy();
                let (primary, cross) = match dir {
                    Dir::Left => (-dx, dy.abs()),
                    Dir::Right => (dx, dy.abs()),
                    Dir::Up => (-dy, dx.abs()),
                    Dir::Down => (dy, dx.abs()),
                };
                // Avoid diagonal moves across an unrelated shelf when a same-line control exists.
                (primary > 2.0).then_some((elem, primary + cross * 2.5))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(elem, _)| elem);
        next.map_or(Step::Edge, |elem| Step::Move(self.key(elem)))
    }
    fn place(&self, elem: &u32, _: &Cx<'_, H>, _: At) -> Option<Placed> {
        if !self.keys().contains(elem) {
            return None;
        }
        let rect = self.placed_frame(*elem)?;
        Some(Placed {
            rect,
            rest_rect: rect,
            clip: if *elem == BACK || matches!(self.mode, Mode::Actions(_)) {
                Rect::FULL
            } else {
                VIEW
            },
            index: self
                .keys()
                .iter()
                .position(|key| key == elem)
                .map(|i| i as u32),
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
impl<H: AppLike> Screen<H> for ImageEditor {
    fn name(&self) -> &'static str {
        "image_editor"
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
            .map(|k| k.elem);
        theme::draw_stock_page(p);
        if !matches!(self.mode, Mode::Actions(_)) {
            theme::draw_stock_header(p, Rect::new(0.0, 0.0, 1920.0, 129.0));
        }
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
        let title = if matches!(self.mode, Mode::Local | Mode::Actions(_)) {
            msg::jellyfin_artwork_title()
        } else {
            msg::jellyfin_artwork_search()
        };
        if !matches!(self.mode, Mode::Actions(_)) {
            TextView::new(title, theme::size::HEADLINE, theme::stock_header_ink())
                .with_measure(f.measure)
                .max_lines(1)
                .draw(p, Rect::new(112.0, 53.0, 1400.0, 43.0));
        }
        let body = p.clipped(VIEW);
        let shifted = |r: Rect| Rect::new(r.x, r.y - self.scroll, r.w, r.h);
        if self.receipt.is_some() || self.failed {
            let text = if self.failed {
                msg::jellyfin_metadata_error()
            } else {
                msg::jellyfin_metadata_loading()
            };
            TextView::new(text, theme::size::LABEL, theme::stock_text())
                .with_measure(f.measure)
                .h(HAlign::Center)
                .draw(body, Rect::new(244.5, 454.0, 1431.0, 100.0));
        } else if matches!(self.mode, Mode::Local) {
            line(
                body,
                f.measure,
                shifted(Rect::new(54.0, 206.42, 500.0, 65.6)),
                msg::jellyfin_artwork_images(),
                theme::size::DISPLAY,
                theme::stock_text(),
                false,
            );
            if self.standard_count() < self.images().len() {
                line(
                    body,
                    f.measure,
                    shifted(Rect::new(54.0, self.backdrop_y(), 500.0, 65.6)),
                    msg::jellyfin_artwork_backdrops(),
                    theme::size::DISPLAY,
                    theme::stock_text(),
                    false,
                );
            }
            for elem in [FIND, BACKDROP_FIND] {
                if self.keys().contains(&elem) {
                    if let Some(rect) = self.placed_frame(elem) {
                        body.rrect(
                            rect,
                            rect.w / 2.0,
                            rect.h / 2.0,
                            if selected == Some(elem) {
                                theme::stock_accent()
                            } else {
                                theme::stock_button()
                            },
                        );
                        icons::draw(body, Icon::Search, rect.inset(15.0), theme::stock_text());
                    }
                }
            }
            for (i, image) in self.images().iter().enumerate() {
                let elem = FIRST + i as u32;
                let Some(frame) = self.placed_frame(elem) else {
                    continue;
                };
                if frame.y + frame.h < VIEW.y || frame.y > 1080.0 {
                    continue;
                }
                let art = image.art(&self.target.key);
                draw_card(
                    body,
                    f.measure,
                    frame,
                    &art,
                    self.target.sid.raw(),
                    type_label(image.image_type),
                    &dimensions(image.width, image.height),
                    image.width,
                    image.height,
                    selected == Some(elem),
                );
            }
        } else if let Mode::Actions(index) = self.mode {
            for elem in self.actions(index) {
                let Some(rect) = self.placed_frame(elem) else {
                    continue;
                };
                let title = match elem {
                    DELETE => msg::jellyfin_artwork_delete(),
                    LEFT => msg::jellyfin_artwork_move_left(),
                    RIGHT => msg::jellyfin_artwork_move_right(),
                    _ => msg::jellyfin_artwork_search(),
                };
                if selected == Some(elem) {
                    body.rrect(rect, 5.0, 5.0, theme::stock_accent());
                }
                line(
                    body,
                    f.measure,
                    rect,
                    title,
                    theme::size::LABEL,
                    theme::stock_text(),
                    true,
                );
            }
        } else if self.mode == Mode::Remote {
            for (elem, label, value) in [
                (
                    SOURCE,
                    msg::jellyfin_artwork_source(),
                    self.search
                        .provider
                        .as_deref()
                        .unwrap_or(msg::jellyfin_artwork_all()),
                ),
                (
                    TYPE,
                    msg::jellyfin_artwork_type(),
                    type_label(self.search.kind.unwrap_or(ImageType::Primary)),
                ),
            ] {
                if let Some(rect) = self.placed_frame(elem) {
                    widgets::draw_tv_form_select(
                        body,
                        f.measure,
                        rect,
                        label,
                        value,
                        selected == Some(elem),
                    );
                }
            }
            if let Some(rect) = self.placed_frame(LANGUAGES) {
                widgets::draw_tv_form_checkbox(
                    body,
                    f.measure,
                    rect,
                    msg::jellyfin_artwork_all_languages(),
                    selected == Some(LANGUAGES),
                    self.search.all_languages,
                );
            }
            for (elem, icon) in [(PREVIOUS, Icon::ChevronLeft), (NEXT, Icon::Chevron)] {
                if self.keys().contains(&elem) {
                    if let Some(rect) = self.placed_frame(elem) {
                        if selected == Some(elem) {
                            body.rrect(rect, 5.0, 5.0, theme::stock_accent());
                        }
                        icons::draw(body, icon, rect.inset(18.0), theme::stock_text());
                    }
                }
            }
            if let Some(results) = &self.results {
                if results.images.is_empty() {
                    line(
                        body,
                        f.measure,
                        Rect::new(244.5, 454.0, 1431.0, 100.0),
                        msg::jellyfin_artwork_no_results(),
                        theme::size::LABEL,
                        theme::stock_text(),
                        true,
                    );
                }
                for (i, image) in results.images.iter().enumerate() {
                    let elem = FIRST + i as u32;
                    let Some(frame) = self.placed_frame(elem) else {
                        continue;
                    };
                    if frame.y + frame.h < VIEW.y || frame.y > 1080.0 {
                        continue;
                    }
                    let detail = [
                        dimensions(image.width, image.height),
                        image.language.clone().unwrap_or_default(),
                    ]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" • ");
                    draw_card(
                        body,
                        f.measure,
                        frame,
                        &image.art(),
                        self.target.sid.raw(),
                        &image.provider_name,
                        &detail,
                        image.width,
                        image.height,
                        selected == Some(elem),
                    );
                }
            }
        } else {
            let options: Vec<String> = if self.mode == Mode::PickType {
                ImageType::ALL
                    .into_iter()
                    .map(|kind| type_label(kind).into())
                    .collect()
            } else {
                std::iter::once(msg::jellyfin_artwork_all().into())
                    .chain(self.provider_names())
                    .collect()
            };
            for (i, title) in options.iter().enumerate() {
                let elem = FIRST + i as u32;
                let Some(rect) = self.placed_frame(elem) else {
                    continue;
                };
                if rect.y + rect.h < VIEW.y || rect.y > 1080.0 {
                    continue;
                }
                let checked = if self.mode == Mode::PickType {
                    ImageType::ALL.get(i).copied() == self.search.kind
                } else {
                    if i == 0 {
                        self.search.provider.is_none()
                    } else {
                        self.search.provider.as_deref() == Some(title)
                    }
                };
                widgets::draw_tv_view_option(
                    body,
                    f.measure,
                    rect,
                    title,
                    selected == Some(elem),
                    checked,
                );
            }
        }
        for elem in self.keys() {
            if let Some(rect) = self.placed_frame(elem) {
                f.stop(
                    p,
                    Stop {
                        key: self.key(elem),
                        rect,
                        rest_rect: rect,
                        clip: if elem == BACK || matches!(self.mode, Mode::Actions(_)) {
                            Rect::FULL
                        } else {
                            VIEW
                        },
                        hover: Hover::Focus,
                        activate: Activate::Direct,
                    },
                );
            }
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn draw_card(
    p: Painter,
    measure: &dyn Measure,
    frame: Rect,
    art: &str,
    sid: u16,
    title: &str,
    detail: &str,
    width: Option<u32>,
    height: Option<u32>,
    focused: bool,
) {
    let outer = Rect::new(frame.x, frame.y + 11.0, frame.w - 32.0, frame.h - 22.0);
    p.rrect(
        outer,
        18.0,
        18.0,
        if focused {
            theme::stock_accent()
        } else {
            theme::stock_panel()
        },
    );
    let image = contained(
        Rect::new(outer.x + 12.0, outer.y + 12.0, outer.w - 24.0, 172.0),
        width,
        height,
    );
    widgets::card(
        p,
        image,
        widgets::Art::Jellyfin {
            sid,
            key: art,
            res: (image.w as i32, image.h as i32),
            title,
            fallback: widgets::JellyfinCard::Media {
                icon: None,
                watched: false,
            },
        },
        0.0,
        false,
        1.0,
        0.0,
    );
    line(
        p,
        measure,
        Rect::new(outer.x, frame.y + 202.9, outer.w, 40.8),
        title,
        theme::size::LABEL,
        theme::stock_text(),
        true,
    );
    line(
        p,
        measure,
        Rect::new(outer.x, frame.y + 244.0, outer.w, 40.0),
        detail,
        theme::size::CAPTION,
        theme::stock_caption(),
        true,
    );
}
impl LogicalState for ImageEditor {
    fn write(&self, c: &mut Canon) {
        c.u32(u32::from(self.target.sid.raw()))
            .str(&self.target.key)
            .u32(self.target.binding.0)
            .u32(self.target.binding.1)
            .u32(self.selected)
            .str(&format!("{:?}", self.mode));
        c.seq(self.images().len());
        for image in self.images() {
            c.str(image.image_type.wire())
                .u32(image.index())
                .str(&image.image_tag)
                .str(&image.path)
                .option(image.width, |c, value| {
                    c.u32(value);
                })
                .option(image.height, |c, value| {
                    c.u32(value);
                });
        }
        let providers = self.provider_names();
        c.seq(providers.len());
        for provider in providers {
            c.str(&provider);
        }
        c.option(self.search.kind, |c, kind| {
            c.str(kind.wire());
        })
        .option(self.search.provider.as_deref(), |c, provider| {
            c.str(provider);
        })
        .bool(self.search.all_languages)
        .u32(self.search.start as u32);
        let results = self
            .results
            .as_ref()
            .map_or(&[][..], |r| r.images.as_slice());
        c.seq(results.len());
        for image in results {
            c.str(image.kind.wire())
                .str(&image.provider_name)
                .str(&image.url)
                .option(image.thumbnail_url.as_deref(), |c, text| {
                    c.str(text);
                })
                .option(image.width, |c, n| {
                    c.u32(n);
                })
                .option(image.height, |c, n| {
                    c.u32(n);
                })
                .option(image.language.as_deref(), |c, text| {
                    c.str(text);
                });
        }
        c.u32(self.results.as_ref().map_or(0, |r| r.total_record_count) as u32)
            .bool(self.receipt.is_some())
            .bool(self.failed)
            .bool(self.changed)
            .f32(self.scroll);
    }
    fn probe(&self, out: &mut String) {
        out.push_str("image_editor");
    }
}
