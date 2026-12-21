//! Native DVR shelves, timer forms and recording folders. Every selected target retains its
//! signed account and actual server ID until the background operation returns.
use crate::catalog::ServerId;
use crate::jf::livetv::{
    dvr::browse::{Catalogue, Edit, Edited, Kind, Listing, Section, Settings, Tab, Tile},
    Error,
};
use crate::screens::registry::{AppFx, AppLike, ContentArg, ContentReq};
use crate::ui::text_buffer::TextBuffer;
use crate::ui::{
    card_row, fmt,
    icons::{self, Icon},
    label::{HAlign, Label},
    screen::{Activate, Dir, DrawFrame, Hover, Stop},
    theme::{self, size},
    widgets::{self, Art, JellyfinCard},
    Painter, Rect,
};
use nj_machine::machine::{
    Canon, Delivery, Edge, Effects, EntryId, FocusKey, Fx, InputKind, InstanceId, Key, MachineId,
    TextEdit,
};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;
use std::sync::mpsc::{self, Receiver, TryRecvError};

const FIRST: u32 = crate::ui::dispatch::STRIP_BASE - 16384;
const MORE: u32 = FIRST - 1;
const PREV: u32 = FIRST - 2;
const NEXT: u32 = FIRST - 3;
const RETRY: u32 = FIRST - 4;
const FIELD_FIRST: u32 = FIRST - 32;
const CANCEL: u32 = FIELD_FIRST + 9;
const KEEP: u32 = FIELD_FIRST + 10;
const CONFIRM: u32 = FIELD_FIRST + 11;
const CHOICE_FIRST: u32 = FIELD_FIRST - 128;
const CHOICE_VISIBLE: usize = 9;
pub(super) const CLIP: Rect = Rect::new(0.0, 117.0, 1920.0, 963.0);

struct Group {
    title: Option<String>,
    cards: Vec<Tile>,
    columns: usize,
    horizontal: bool,
    scheduled: bool,
    centered: bool,
    left: usize,
}
struct Page {
    listing: Listing,
    title: Option<String>,
    groups: Vec<Group>,
    total: usize,
    start: usize,
    received: usize,
    managed: bool,
    top: usize,
    origin: Option<u32>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ChoiceField {
    Record,
    Channels,
    AirTime,
    Keep,
}

impl ChoiceField {
    fn from_row(row: u32) -> Option<Self> {
        Some(match row {
            0 => Self::Record,
            2 => Self::Channels,
            3 => Self::AirTime,
            4 => Self::Keep,
            _ => return None,
        })
    }
    fn row(self) -> u32 {
        match self {
            Self::Record => 0,
            Self::Channels => 2,
            Self::AirTime => 3,
            Self::Keep => 4,
        }
    }
    fn count(self) -> usize {
        if self == Self::Keep {
            51
        } else {
            2
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Record => msg::jellyfin_livetv_record(),
            Self::Channels => msg::jellyfin_livetv_channels_label(),
            Self::AirTime => msg::jellyfin_livetv_air_time(),
            Self::Keep => msg::jellyfin_livetv_keep_up_to(),
        }
    }
    fn selected(self, settings: &Settings) -> usize {
        match self {
            Self::Record => usize::from(!settings.new_only),
            Self::Channels => usize::from(settings.any_channel),
            Self::AirTime => usize::from(settings.any_time),
            Self::Keep => settings.keep_up_to.clamp(0, 50) as usize,
        }
    }
    fn label(self, settings: &Settings, index: usize) -> String {
        match self {
            Self::Record => if index == 0 {
                msg::jellyfin_livetv_new_only()
            } else {
                msg::jellyfin_livetv_all_episodes()
            }
            .to_owned(),
            Self::Channels => {
                if index == 1 {
                    msg::jellyfin_livetv_all_channels().to_owned()
                } else if settings.channel.is_empty() {
                    msg::jellyfin_livetv_one_channel().to_owned()
                } else {
                    msg::jellyfin_livetv_channel_only(&settings.channel)
                }
            }
            Self::AirTime => {
                if index == 1 {
                    msg::jellyfin_livetv_anytime().to_owned()
                } else {
                    settings
                        .start
                        .map(clock)
                        .map(|time| msg::jellyfin_livetv_around_time(&time))
                        .unwrap_or_default()
                }
            }
            Self::Keep => match index {
                0 => msg::jellyfin_livetv_keep_unlimited().to_owned(),
                1 => msg::jellyfin_livetv_one_episode().to_owned(),
                count => msg::jellyfin_livetv_episode_count(&count.to_string()),
            },
        }
    }
    fn select(self, settings: &mut Settings, index: usize) {
        match self {
            Self::Record => settings.new_only = index == 0,
            Self::Channels => settings.any_channel = index == 1,
            Self::AirTime => settings.any_time = index == 1,
            Self::Keep => settings.keep_up_to = index as i64,
        }
    }
}

struct Choice {
    field: ChoiceField,
    top: usize,
}
impl Choice {
    fn rect(&self, index: usize, drawn: bool) -> Rect {
        let count = self.field.count().min(CHOICE_VISIBLE);
        let top = if drawn {
            self.top
        } else {
            self.top.min(index).max(index.saturating_sub(count - 1))
        };
        let y = (1080.0 - count as f32 * 76.0) * 0.5;
        Rect::new(610.0, y + (index as f32 - top as f32) * 76.0, 700.0, 76.0)
    }
}

struct PaddingInput {
    row: u32,
    text: TextBuffer,
    invalid: bool,
}

struct Editor {
    kind: Kind,
    id: String,
    settings: Option<Settings>,
    draft: Option<Settings>,
    choice: Option<Choice>,
    padding_input: Option<PaddingInput>,
    closing: bool,
    allow_cancel: bool,
    receipt: Option<Receiver<Result<Edited, Error>>>,
    failed: bool,
    confirm: bool,
    first: usize,
    origin: u32,
}
pub(super) struct Browser {
    instance: InstanceId,
    sid: ServerId,
    binding: Option<(u32, u32)>,
    pages: Vec<Page>,
    receipt: Option<Receiver<Result<Catalogue, Error>>>,
    requested: usize,
    failed: bool,
    editor: Option<Editor>,
    pending: Option<u32>,
}

fn heading(section: Section) -> Option<&'static str> {
    match section {
        Section::Latest => Some(msg::jellyfin_livetv_latest_recordings()),
        Section::Folders => Some(msg::jellyfin_livetv_recording_folders()),
        Section::Active => Some(msg::jellyfin_livetv_active_recordings()),
        _ => None,
    }
}
fn date(time: i64) -> String {
    fmt::date_of_day(time, true)
}
fn clock(time: i64) -> String {
    fmt::time_of_day(time, fmt::local_offset_s(time))
}

impl Page {
    fn new(listing: Listing, title: Option<String>, origin: Option<u32>) -> Self {
        Self {
            listing,
            title,
            groups: Vec::new(),
            total: 0,
            start: 0,
            received: 0,
            managed: false,
            top: 0,
            origin,
        }
    }
    fn replace(&mut self, catalogue: Catalogue) {
        self.total = catalogue.total;
        self.start = catalogue.start;
        self.received = catalogue.received;
        self.managed = catalogue.can_manage;
        self.top = 0;
        self.groups.clear();
        for shelf in catalogue.shelves {
            if shelf.cards.is_empty() {
                continue;
            }
            if shelf.section == Section::Scheduled {
                for card in shelf.cards {
                    let title = card.start.map(date);
                    if let Some(group) = self
                        .groups
                        .last_mut()
                        .filter(|group| group.scheduled && group.title == title)
                    {
                        group.cards.push(card);
                    } else {
                        self.groups.push(Group {
                            title,
                            cards: vec![card],
                            columns: 4,
                            horizontal: true,
                            scheduled: true,
                            centered: false,
                            left: 0,
                        });
                    }
                }
            } else if shelf.section == Section::Active {
                self.groups.push(Group {
                    title: heading(Section::Active).map(str::to_owned),
                    cards: shelf.cards,
                    columns: 4,
                    horizontal: true,
                    scheduled: false,
                    centered: false,
                    left: 0,
                });
            } else {
                let columns = if shelf.section == Section::Series {
                    6
                } else {
                    4
                };
                let title = if matches!(self.listing, Listing::Tab(_)) {
                    heading(shelf.section).map(str::to_owned)
                } else {
                    None
                };
                let mut cards = shelf.cards.into_iter();
                let mut first = true;
                loop {
                    let row: Vec<_> = cards.by_ref().take(columns).collect();
                    if row.is_empty() {
                        break;
                    }
                    self.groups.push(Group {
                        title: if first { title.clone() } else { None },
                        cards: row,
                        columns,
                        horizontal: false,
                        scheduled: false,
                        centered: shelf.section == Section::Series
                            || !matches!(self.listing, Listing::Tab(_)),
                        left: 0,
                    });
                    first = false;
                }
            }
        }
    }
    fn position(&self, elem: u32) -> Option<(usize, usize)> {
        let mut index = elem.checked_sub(FIRST)? as usize;
        for (group, row) in self.groups.iter().enumerate() {
            if index < row.cards.len() {
                return Some((group, index));
            }
            index -= row.cards.len();
        }
        None
    }
    fn elem(&self, group: usize, index: usize) -> u32 {
        FIRST
            + (self.groups[..group]
                .iter()
                .map(|row| row.cards.len())
                .sum::<usize>()
                + index) as u32
    }
    fn group_height(group: &Group) -> f32 {
        let cards = if group.columns == 6 {
            544.0
        } else if group.scheduled {
            360.0
        } else if group.horizontal {
            435.0
        } else {
            380.0
        };
        cards + if group.title.is_some() { 100.0 } else { 0.0 }
    }
    fn y(&self, group: usize, top: usize) -> f32 {
        let before = |index: usize| {
            self.groups[..index]
                .iter()
                .map(Self::group_height)
                .sum::<f32>()
        };
        208.0 + before(group) - before(top)
    }
    fn art_rect(&self, group: usize, index: usize, drawn: bool) -> Rect {
        let row = &self.groups[group];
        let top = if drawn { self.top } else { group };
        let left = if drawn {
            row.left
        } else {
            row.left
                .min(index)
                .max(index.saturating_sub(row.columns - 1))
        };
        let (width, height, pitch) = if row.columns == 6 {
            (241.0, 362.0, 299.0)
        } else {
            (393.0, 221.0, 451.0)
        };
        let origin = if row.centered {
            76.0 + (row.columns - row.cards.len()) as f32 * pitch * 0.5
        } else {
            76.0
        };
        Rect::new(
            origin + (index as f32 - left as f32) * pitch,
            self.y(group, top)
                + 24.0
                + if row.title.is_some() {
                    if row.horizontal {
                        73.0
                    } else {
                        89.0
                    }
                } else {
                    0.0
                },
            width,
            height,
        )
    }
    fn focus(&mut self, elem: u32) {
        if let Some((group, index)) = self.position(elem) {
            self.top = group;
            let row = &mut self.groups[group];
            row.left = row
                .left
                .min(index)
                .max(index.saturating_sub(row.columns - 1));
        }
    }
    fn actions(&self) -> Vec<u32> {
        let mut actions = Vec::new();
        if self.listing == Listing::Tab(Tab::Recordings)
            && self.groups.iter().any(|group| {
                group.title.as_deref() == Some(msg::jellyfin_livetv_latest_recordings())
            })
        {
            actions.push(MORE);
        }
        if !matches!(self.listing, Listing::Tab(_)) {
            if self.start > 0 {
                actions.push(PREV);
            }
            if self.received > 0 && self.start + self.received < self.total {
                actions.push(NEXT);
            }
        }
        actions
    }
    fn neighbour(&self, elem: u32, dir: Dir) -> Option<u32> {
        let actions = self.actions();
        if let Some(index) = actions.iter().position(|key| *key == elem) {
            return match dir {
                Dir::Left => index.checked_sub(1).map(|i| actions[i]),
                Dir::Right => actions.get(index + 1).copied(),
                Dir::Down => self.groups.first().map(|_| FIRST),
                _ => None,
            };
        }
        let (group, index) = self.position(elem)?;
        match dir {
            Dir::Left => index.checked_sub(1).map(|i| self.elem(group, i)),
            Dir::Right => {
                (index + 1 < self.groups[group].cards.len()).then(|| self.elem(group, index + 1))
            }
            Dir::Up => {
                if group > 0 {
                    Some(self.elem(group - 1, index.min(self.groups[group - 1].cards.len() - 1)))
                } else {
                    actions.first().copied()
                }
            }
            Dir::Down => self
                .groups
                .get(group + 1)
                .map(|next| self.elem(group + 1, index.min(next.cards.len() - 1))),
        }
    }
}

impl Browser {
    pub(super) fn new(instance: InstanceId, sid: ServerId, binding: Option<(u32, u32)>) -> Self {
        Self {
            instance,
            sid,
            binding,
            pages: Vec::new(),
            receipt: None,
            requested: 0,
            failed: false,
            editor: None,
            pending: None,
        }
    }
    pub(super) fn open<H: AppLike>(&mut self, tab: Tab, fx: &mut Effects<'_, H>) {
        self.pages = vec![Page::new(Listing::Tab(tab), None, None)];
        self.editor = None;
        self.receipt = None;
        self.pending = None;
        self.request(0, fx);
    }
    pub(super) fn reset(&mut self, sid: ServerId, binding: Option<(u32, u32)>) {
        *self = Self::new(self.instance, sid, binding);
    }
    pub(super) fn confirming(&self) -> bool {
        self.editor.as_ref().is_some_and(|editor| editor.confirm)
    }
    pub(super) fn editor_open(&self) -> bool {
        self.editor.is_some()
    }
    pub(super) fn title(&self) -> Option<&str> {
        if let Some(editor) = &self.editor {
            if let Some(choice) = &editor.choice {
                return Some(choice.field.title());
            }
            return Some(if editor.kind == Kind::SeriesTimer {
                msg::jellyfin_livetv_series_options()
            } else {
                msg::jellyfin_livetv_recording_options()
            });
        }
        self.pages.last().and_then(|page| page.title.as_deref())
    }
    fn request<H: AppLike>(&mut self, start: usize, fx: &mut Effects<'_, H>) {
        if self.receipt.is_some() {
            return;
        }
        let Some(page) = self.pages.last() else {
            return;
        };
        let Some(binding) = self.binding else {
            self.failed = true;
            return;
        };
        self.failed = false;
        self.requested = start;
        let (reply, receipt) = mpsc::channel();
        self.receipt = Some(receipt);
        fx.push(Fx::App(AppFx::LiveDvrCatalogue {
            sid: self.sid,
            binding,
            listing: page.listing.clone(),
            start,
            reply,
        }));
        fx.invalidate(Provenance::Input);
    }
    fn edit<H: AppLike>(&mut self, command: Edit, fx: &mut Effects<'_, H>) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(binding) = self.binding else {
            editor.failed = true;
            return;
        };
        if editor.receipt.is_some() {
            return;
        }
        let (reply, receipt) = mpsc::channel();
        editor.receipt = Some(receipt);
        editor.failed = false;
        fx.push(Fx::App(AppFx::LiveDvrEdit {
            sid: self.sid,
            binding,
            command,
            reply,
        }));
        fx.invalidate(Provenance::Input);
    }
    pub(super) fn media_deleted<H: AppLike>(
        &mut self,
        key: &str,
        binding: (u32, u32),
        fx: &mut Effects<'_, H>,
    ) {
        if self.binding != Some(binding) || self.editor.is_some() {
            return;
        }
        let mut changed = false;
        for page in &mut self.pages {
            for group in &mut page.groups {
                let before = group.cards.len();
                group
                    .cards
                    .retain(|card| card.kind != Kind::Recording || card.id != key);
                changed |= before != group.cards.len();
            }
            page.groups.retain(|group| !group.cards.is_empty());
        }
        if changed {
            let start = self.pages.last().map_or(0, |page| page.start);
            self.receipt = None;
            self.request(start, fx);
        }
    }

    pub(super) fn poll<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        if let Some(receipt) = &self.receipt {
            let result = match receipt.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Disconnected) => Some(Err(Error::Failed)),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.receipt = None;
                match result {
                    Ok(catalogue) => {
                        if let Some(page) = self.pages.last_mut() {
                            page.replace(catalogue);
                        }
                        if self
                            .pages
                            .last()
                            .is_some_and(|page| !matches!(page.listing, Listing::Tab(_)))
                        {
                            self.pending = self.first();
                        }
                    }
                    Err(_) => {
                        self.failed = true;
                        self.pending = Some(RETRY);
                    }
                }
                fx.invalidate(Provenance::Input);
            }
        }
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(receipt) = &editor.receipt else {
            return;
        };
        let result = match receipt.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(Error::Failed),
            Err(TryRecvError::Empty) => return,
        };
        editor.receipt = None;
        match result {
            Ok(Edited::Settings(settings)) => {
                if editor.closing {
                    let origin = editor.origin;
                    if let Some(page) = self.pages.last_mut() {
                        if let Some((group, index)) = page.position(origin) {
                            let card = &mut page.groups[group].cards[index];
                            card.any_time = settings.any_time;
                            card.any_channel = settings.any_channel;
                        }
                    }
                    self.editor = None;
                    self.pending = Some(origin);
                } else {
                    editor.draft = Some(settings.clone());
                    editor.settings = Some(settings);
                    self.pending = Some(FIELD_FIRST);
                }
            }
            Ok(Edited::Cancelled) => {
                self.editor = None;
                self.pending = None;
                self.request(0, fx);
            }
            Err(_) => {
                editor.closing = false;
                editor.failed = true;
            }
        }
        fx.invalidate(Provenance::Input);
    }
    pub(super) fn pending(&self) -> Option<u32> {
        self.pending
    }
    pub(super) fn clear_pending(&mut self, elem: u32) {
        if self.pending == Some(elem) {
            self.pending = None;
        }
    }
    pub(super) fn first(&self) -> Option<u32> {
        if let Some(editor) = &self.editor {
            return if let (Some(choice), Some(settings)) = (&editor.choice, &editor.draft) {
                Some(CHOICE_FIRST + choice.field.selected(settings) as u32)
            } else if editor.confirm {
                Some(KEEP)
            } else if editor.settings.is_some() {
                Some(FIELD_FIRST)
            } else if editor.failed {
                Some(RETRY)
            } else {
                None
            };
        }
        if self.failed {
            return Some(RETRY);
        }
        let page = self.pages.last()?;
        page.groups
            .first()
            .map(|_| FIRST)
            .or_else(|| page.actions().first().copied())
    }
    pub(super) fn count(&self) -> usize {
        if let Some(editor) = &self.editor {
            return if let Some(choice) = &editor.choice {
                choice.field.count()
            } else if editor.confirm {
                2
            } else if editor.settings.is_some() {
                Self::fields(editor.kind) + usize::from(editor.allow_cancel)
            } else if editor.failed {
                1
            } else {
                0
            };
        }
        self.pages.last().map_or(0, |page| {
            page.groups
                .iter()
                .map(|group| group.cards.len())
                .sum::<usize>()
                + page.actions().len()
                + usize::from(self.failed)
        })
    }
    fn fields(kind: Kind) -> usize {
        if kind == Kind::SeriesTimer {
            7
        } else {
            2
        }
    }
    pub(super) fn contains(&self, elem: u32) -> bool {
        if let Some(editor) = &self.editor {
            return if let Some(choice) = &editor.choice {
                elem.checked_sub(CHOICE_FIRST)
                    .is_some_and(|index| (index as usize) < choice.field.count())
            } else if editor.confirm {
                matches!(elem, KEEP | CONFIRM)
            } else if editor.settings.is_some() {
                elem >= FIELD_FIRST && elem < FIELD_FIRST + Self::fields(editor.kind) as u32
                    || elem == CANCEL && editor.allow_cancel
            } else {
                editor.failed && elem == RETRY
            };
        }
        self.failed && elem == RETRY
            || self
                .pages
                .last()
                .is_some_and(|page| page.position(elem).is_some() || page.actions().contains(&elem))
    }
    pub(super) fn rect(&self, elem: u32, drawn: bool) -> Option<Rect> {
        if !self.contains(elem) {
            return None;
        }
        if let Some(editor) = &self.editor {
            if let Some(choice) = &editor.choice {
                return Some(choice.rect((elem - CHOICE_FIRST) as usize, drawn));
            }
            if editor.confirm {
                return Some(if elem == KEEP {
                    Rect::new(630.0, 578.0, 340.0, 87.0)
                } else {
                    Rect::new(980.0, 578.0, 310.0, 87.0)
                });
            }
            if elem == RETRY {
                return Some(Rect::new(245.0, 240.0, 300.0, 75.0));
            }
            let row = if elem == CANCEL {
                Self::fields(editor.kind)
            } else {
                (elem - FIELD_FIRST) as usize
            };
            let top = if drawn {
                editor.first
            } else {
                editor.first.min(row).max(row.saturating_sub(4))
            };
            let field = if editor.kind == Kind::Timer {
                row + 5
            } else {
                row
            };
            let width = if field == 5 {
                1253.0
            } else if field == 6 {
                1274.0
            } else {
                1430.0
            };
            let height = if field == 1 { 110.0 } else { 65.0 };
            let positions = [225.0, 345.0, 533.0, 692.0, 850.0, 1009.0, 1167.0, 1325.0];
            let y = if editor.kind == Kind::Timer {
                222.0 + (row as f32 - top as f32) * 158.0
            } else {
                225.0 + positions[row] - positions[top]
            };
            return Some(Rect::new(245.0, y, width, height));
        }
        let page = self.pages.last()?;
        if let Some((group, index)) = page.position(elem) {
            return Some(page.art_rect(group, index, drawn));
        }
        Some(match elem {
            MORE => Rect::new(63.0, 203.0, 520.0, 80.0),
            PREV => Rect::new(750.0, 157.0, 75.0, 75.0),
            NEXT => Rect::new(1095.0, 157.0, 75.0, 75.0),
            _ => Rect::new(740.0, 208.0, 440.0, 75.0),
        })
    }
    pub(super) fn focus(&mut self, elem: u32) {
        self.clear_pending(elem);
        if let Some(editor) = self.editor.as_mut() {
            if let Some(choice) = &mut editor.choice {
                if let Some(index) = elem
                    .checked_sub(CHOICE_FIRST)
                    .filter(|index| (*index as usize) < choice.field.count())
                {
                    let index = index as usize;
                    choice.top = choice
                        .top
                        .min(index)
                        .max(index.saturating_sub(CHOICE_VISIBLE - 1));
                }
                return;
            }
            let row = if elem == CANCEL {
                Self::fields(editor.kind)
            } else if elem >= FIELD_FIRST && elem < FIELD_FIRST + Self::fields(editor.kind) as u32 {
                (elem - FIELD_FIRST) as usize
            } else {
                return;
            };
            editor.first = editor.first.min(row).max(row.saturating_sub(4));
            return;
        }
        if let Some(page) = self.pages.last_mut() {
            page.focus(elem);
        }
    }
    pub(super) fn neighbour(&self, elem: u32, dir: Dir) -> Option<u32> {
        if let Some(editor) = &self.editor {
            if let Some(choice) = &editor.choice {
                let index = elem.checked_sub(CHOICE_FIRST)? as usize;
                return match dir {
                    Dir::Up => index.checked_sub(1),
                    Dir::Down => (index + 1 < choice.field.count()).then_some(index + 1),
                    _ => None,
                }
                .map(|index| CHOICE_FIRST + index as u32);
            }
            if editor.confirm {
                return match (elem, dir) {
                    (KEEP, Dir::Right) => Some(CONFIRM),
                    (CONFIRM, Dir::Left) => Some(KEEP),
                    _ => None,
                };
            }
            let fields = Self::fields(editor.kind) as u32;
            return match dir {
                Dir::Up if elem == CANCEL => Some(FIELD_FIRST + fields - 1),
                Dir::Up if elem > FIELD_FIRST && elem < FIELD_FIRST + fields => Some(elem - 1),
                Dir::Down if elem + 1 == FIELD_FIRST + fields && editor.allow_cancel => {
                    Some(CANCEL)
                }
                Dir::Down if elem >= FIELD_FIRST && elem + 1 < FIELD_FIRST + fields => {
                    Some(elem + 1)
                }
                _ => None,
            };
        }
        self.pages.last()?.neighbour(elem, dir)
    }
    pub(super) fn back<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) -> bool {
        if let Some(editor) = &mut self.editor {
            if editor.receipt.is_some() {
                return true;
            }
            if let Some(choice) = editor.choice.take() {
                self.pending = Some(FIELD_FIRST + choice.field.row());
                fx.invalidate(Provenance::Input);
                return true;
            }
            if editor.padding_input.is_some() {
                self.close_padding(false, fx);
                return true;
            }
            if editor.confirm {
                editor.confirm = false;
                self.pending = Some(CANCEL);
                fx.invalidate(Provenance::Input);
                return true;
            }
            if let (Some(before), Some(after)) = (&editor.settings, &editor.draft) {
                if before != after {
                    let command = Edit::Save {
                        before: before.clone(),
                        after: after.clone(),
                    };
                    editor.closing = true;
                    self.edit(command, fx);
                    return true;
                }
            }
            let origin = editor.origin;
            self.editor = None;
            self.pending = Some(origin);
            fx.invalidate(Provenance::Input);
            return true;
        }
        if self.pages.len() > 1 {
            let page = self.pages.pop().expect("nested recording page");
            self.pending = page.origin;
            self.receipt = None;
            self.failed = false;
            fx.invalidate(Provenance::Input);
            return true;
        }
        false
    }

    pub(super) fn open_editor<H: AppLike>(
        &mut self,
        kind: Kind,
        id: String,
        origin: u32,
        allow_cancel: bool,
        fx: &mut Effects<'_, H>,
    ) {
        self.editor = Some(Editor {
            kind,
            id: id.clone(),
            settings: None,
            draft: None,
            choice: None,
            padding_input: None,
            closing: false,
            allow_cancel,
            receipt: None,
            failed: false,
            confirm: false,
            first: 0,
            origin,
        });
        self.pending = None;
        self.edit(Edit::Load { kind, id }, fx);
    }

    fn close_padding<H: AppLike>(&mut self, commit: bool, fx: &mut Effects<'_, H>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let Some(input) = &mut editor.padding_input else {
            return;
        };
        if commit {
            let value = input
                .text
                .text()
                .parse::<i64>()
                .ok()
                .and_then(|minutes| minutes.checked_mul(60))
                .filter(|seconds| (0..=i64::from(i32::MAX)).contains(seconds));
            let Some(seconds) = value else {
                input.invalid = true;
                fx.invalidate(Provenance::Input);
                return;
            };
            if let Some(draft) = &mut editor.draft {
                let field = if editor.kind == Kind::Timer {
                    input.row + 5
                } else {
                    input.row
                };
                if field == 5 {
                    draft.pre_seconds = seconds;
                } else {
                    draft.post_seconds = seconds;
                }
            }
        }
        let row = input.row;
        editor.padding_input = None;
        self.pending = Some(FIELD_FIRST + row);
        fx.push(Fx::Deliver(
            MachineId::Instance(self.instance),
            Delivery::Keyboard { up: false },
        ));
        fx.invalidate(Provenance::Input);
    }
    pub(super) fn input<H: AppLike, K>(
        &mut self,
        kind: &InputKind<K>,
        fx: &mut Effects<'_, H>,
    ) -> bool {
        let Some(input) = self
            .editor
            .as_mut()
            .and_then(|editor| editor.padding_input.as_mut())
        else {
            return false;
        };
        match kind {
            InputKind::SystemKeyboard(false) => {
                self.close_padding(false, fx);
                return true;
            }
            InputKind::Text(edit) => {
                match edit {
                    TextEdit::Commit(value)
                        if !value.is_empty()
                            && value.bytes().all(|byte| byte.is_ascii_digit())
                            && input.text.text().len() + value.len() <= 8 =>
                    {
                        input.text.insert(value)
                    }
                    TextEdit::Commit(_) => {}
                    _ => input.text.edit(edit),
                }
                input.invalid = false;
            }
            InputKind::Key { key, edge, sym, .. } if *edge != Edge::Up => {
                if *sym == crate::ui::consts::SDLK_BACKSPACE {
                    input.text.edit(&TextEdit::Backspace);
                } else if *key == Key::Back {
                    self.close_padding(false, fx);
                    return true;
                } else if *key == Key::Ok {
                    self.close_padding(true, fx);
                    return true;
                } else if *key == Key::Left {
                    input.text.edit(&TextEdit::Left);
                } else if *key == Key::Right {
                    input.text.edit(&TextEdit::Right);
                }
                input.invalid = false;
            }
            InputKind::Key { .. } | InputKind::SystemKeyboard(true) => {}
            _ => return false,
        }
        fx.invalidate(Provenance::Input);
        true
    }

    pub(super) fn adjust<H: AppLike>(
        &mut self,
        elem: u32,
        dir: i64,
        fx: &mut Effects<'_, H>,
    ) -> bool {
        let Some(editor) = self.editor.as_ref() else {
            return false;
        };
        if editor.confirm
            || editor.receipt.is_some()
            || editor.choice.is_some()
            || editor.padding_input.is_some()
        {
            return false;
        }
        let Some(before) = editor.draft.clone() else {
            return false;
        };
        let Some(field) = elem
            .checked_sub(FIELD_FIRST)
            .filter(|index| (*index as usize) < Self::fields(editor.kind))
        else {
            return false;
        };
        let mut after = before.clone();
        let field = if editor.kind == Kind::Timer {
            field + 5
        } else {
            field
        };
        match field {
            5 => after.pre_seconds = (after.pre_seconds + dir * 60).clamp(0, i64::from(i32::MAX)),
            6 => after.post_seconds = (after.post_seconds + dir * 60).clamp(0, i64::from(i32::MAX)),
            _ => return false,
        }
        if after != before {
            if let Some(editor) = self.editor.as_mut() {
                editor.draft = Some(after);
            }
            fx.invalidate(Provenance::Input);
        }
        true
    }
    pub(super) fn activate<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if let Some(editor) = &mut self.editor {
            if editor.receipt.is_some() {
                return;
            }
            if elem == RETRY {
                let command = Edit::Load {
                    kind: editor.kind,
                    id: editor.id.clone(),
                };
                self.edit(command, fx);
                return;
            }
            if elem == CANCEL && editor.allow_cancel {
                editor.confirm = true;
                self.pending = Some(KEEP);
                fx.invalidate(Provenance::Input);
                return;
            }
            if elem == KEEP && editor.confirm {
                editor.confirm = false;
                self.pending = Some(CANCEL);
                fx.invalidate(Provenance::Input);
                return;
            }
            if elem == CONFIRM && editor.confirm {
                let command = Edit::Cancel {
                    kind: editor.kind,
                    id: editor.id.clone(),
                };
                self.edit(command, fx);
                return;
            }
            if let Some(choice) = &editor.choice {
                let Some(index) = elem
                    .checked_sub(CHOICE_FIRST)
                    .filter(|index| (*index as usize) < choice.field.count())
                else {
                    return;
                };
                let field = choice.field;
                if let Some(draft) = &mut editor.draft {
                    field.select(draft, index as usize);
                }
                editor.choice = None;
                self.pending = Some(FIELD_FIRST + field.row());
                fx.invalidate(Provenance::Input);
                return;
            }
            if editor.padding_input.is_some() {
                self.close_padding(true, fx);
                return;
            }
            let Some(row) = elem
                .checked_sub(FIELD_FIRST)
                .filter(|row| (*row as usize) < Self::fields(editor.kind))
            else {
                return;
            };
            let Some(draft) = &editor.draft else {
                return;
            };
            if editor.kind == Kind::SeriesTimer {
                if let Some(field) = ChoiceField::from_row(row) {
                    let selected = field.selected(draft);
                    editor.choice = Some(Choice {
                        field,
                        top: selected.saturating_sub(CHOICE_VISIBLE - 1),
                    });
                    self.pending = Some(CHOICE_FIRST + selected as u32);
                    fx.invalidate(Provenance::Input);
                    return;
                }
            }
            let field = if editor.kind == Kind::Timer {
                row + 5
            } else {
                row
            };
            if field >= 5 {
                let minutes = if field == 5 {
                    draft.pre_seconds
                } else {
                    draft.post_seconds
                } / 60;
                let text = minutes.to_string();
                let caret = text.len();
                editor.padding_input = Some(PaddingInput {
                    row,
                    text: TextBuffer::new(text, caret),
                    invalid: false,
                });
                fx.push(Fx::Deliver(
                    MachineId::Instance(self.instance),
                    Delivery::Keyboard { up: true },
                ));
                fx.invalidate(Provenance::Input);
                return;
            }
            if field == 1 {
                if let Some(draft) = &mut editor.draft {
                    draft.skip_existing = !draft.skip_existing;
                    fx.invalidate(Provenance::Input);
                }
            }
            return;
        }
        if self.receipt.is_some() {
            return;
        }
        if elem == RETRY {
            self.request(self.requested, fx);
            return;
        }
        let Some(page) = self.pages.last() else {
            return;
        };
        if elem == MORE || elem == PREV || elem == NEXT {
            if elem == MORE {
                self.pages.push(Page::new(
                    Listing::Latest,
                    Some(msg::jellyfin_livetv_all_recordings().into()),
                    Some(elem),
                ));
                self.request(0, fx);
            } else {
                let start = if elem == PREV {
                    page.start.saturating_sub(300)
                } else {
                    page.start + page.received
                };
                self.request(start, fx);
            }
            return;
        }
        let Some((group, index)) = page.position(elem) else {
            return;
        };
        let card = page.groups[group].cards[index].clone();
        match card.kind {
            Kind::Recording => {
                if self.binding.is_some() && crate::jf::favorites::binding(self.sid) == self.binding
                {
                    fx.push(Fx::App(AppFx::Content(ContentReq::Push(
                        ContentArg::Detail {
                            sid: self.sid,
                            rk: card.id,
                        },
                    ))));
                }
            }
            Kind::Folder => {
                self.pages.push(Page::new(
                    Listing::Folder(card.id),
                    Some(card.name),
                    Some(elem),
                ));
                self.request(0, fx);
            }
            Kind::Timer | Kind::SeriesTimer if page.managed => {
                self.open_editor(card.kind, card.id, elem, true, fx);
            }
            _ => {}
        }
        fx.invalidate(Provenance::Input);
    }
    pub(super) fn probe(&self, elem: u32) -> String {
        if let Some(editor) = &self.editor {
            return format!(
                " dvr_editor={:?} timer={} pending={} confirm={} field={} choice={:?} padding_edit={} padding_invalid={}",
                editor.kind,
                editor.id,
                u8::from(editor.receipt.is_some()),
                u8::from(editor.confirm),
                elem,
                editor.choice.as_ref().map(|choice| choice.field),
                u8::from(editor.padding_input.is_some()),
                u8::from(editor.padding_input.as_ref().is_some_and(|input| input.invalid))
            );
        }
        let Some(page) = self.pages.last() else {
            return String::new();
        };
        let id = page
            .position(elem)
            .map(|(group, index)| page.groups[group].cards[index].id.as_str())
            .unwrap_or("-");
        format!(
            " dvr_count={} dvr_item={} dvr_loading={}",
            page.groups
                .iter()
                .map(|group| group.cards.len())
                .sum::<usize>(),
            id,
            u8::from(self.receipt.is_some())
        )
    }

    fn stop<H: AppLike>(
        &self,
        f: &mut DrawFrame<'_, '_, H>,
        p: Painter,
        entry: EntryId,
        elem: u32,
        rect: Rect,
    ) {
        if f.records_stops() {
            f.stop(
                p,
                Stop {
                    key: FocusKey { entry, elem },
                    rect,
                    rest_rect: rect,
                    clip: CLIP,
                    hover: Hover::Focus,
                    activate: Activate::Direct,
                },
            );
        }
    }

    fn draw_card<H: AppLike>(
        &self,
        f: &mut DrawFrame<'_, '_, H>,
        p: Painter,
        entry: EntryId,
        card: &Tile,
        rect: Rect,
        elem: u32,
        focused: bool,
        scheduled: bool,
        active: bool,
    ) {
        let artwork = Art::Jellyfin {
            sid: self.sid.raw(),
            key: &card.artwork,
            res: (rect.w as i32, rect.h as i32),
            title: &card.name,
            fallback: JellyfinCard::Media {
                icon: if card.kind == Kind::Folder {
                    Some(Icon::LibraryTv)
                } else {
                    None
                },
                watched: false,
            },
        };
        if scheduled {
            let frame = Rect::new(rect.x - 13.0, rect.y - 13.0, rect.w + 26.0, rect.h + 116.0);
            p.rrect(
                if focused { frame.inset(-3.0) } else { frame },
                18.0,
                18.0,
                if focused {
                    theme::JELLYFIN_HEADER_ACTIVE
                } else {
                    theme::JELLYFIN_HEADER
                },
            );
        }
        card_row::draw_webos_tile(p, artwork, rect, focused, None);
        if matches!(card.kind, Kind::Timer | Kind::SeriesTimer) {
            let dot = Rect::new(rect.x + rect.w - 42.0, rect.y + 13.0, 29.0, 29.0);
            p.rrect(dot, 14.5, 14.5, theme::DANGER);
        }
        let start = card.start.map(clock).unwrap_or_default();
        let times = if card.kind == Kind::SeriesTimer && card.any_time {
            msg::jellyfin_livetv_anytime().into()
        } else if let Some(end) = card.end {
            format!("{start} - {}", clock(end))
        } else {
            start
        };
        let channel = if card.kind == Kind::SeriesTimer && card.any_channel {
            msg::jellyfin_livetv_all_channels()
        } else {
            &card.channel
        };
        if scheduled {
            let logo = Rect::new(rect.x + 18.0, rect.y + rect.h, 85.0, 90.0);
            let art = Art::Jellyfin {
                sid: self.sid.raw(),
                key: &card.channel_art,
                res: (85, 90),
                title: channel,
                fallback: JellyfinCard::Media {
                    icon: Some(Icon::LibraryLiveTv),
                    watched: false,
                },
            };
            widgets::card(p, logo, art, 0.0, false, 1.0, 0.0);
            let frame = Rect::new(rect.x + 120.0, rect.y + rect.h, rect.w - 124.0, 42.0);
            let name = f.measure.fit_line(&card.name, frame.w, size::LABEL, false);
            Label::new(name.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_TITLE).draw(p, frame);
            let text = f.measure.fit_line(&times, frame.w, size::CAPTION, false);
            Label::new(text.as_ptr(), size::CAPTION, theme::JELLYFIN_CARD_CAPTION)
                .draw(p, Rect::new(frame.x, frame.y + 34.0, frame.w, 42.0));
        } else if card.kind == Kind::SeriesTimer {
            card_row::draw_webos_tile_label_lines(
                p,
                rect,
                &card.name,
                [times.as_str(), channel],
                f.measure,
            );
        } else if active {
            card_row::draw_webos_tile_label_lines(
                p,
                rect,
                &card.name,
                [card.secondary.as_str(), times.as_str(), channel],
                f.measure,
            );
        } else {
            card_row::draw_webos_tile_labels(p, rect, &card.name, &card.secondary, f.measure);
        }
        self.stop(
            f,
            p,
            entry,
            elem,
            Rect::new(rect.x - 13.0, rect.y - 13.0, rect.w + 26.0, rect.h + 116.0),
        );
    }

    fn draw_editor<H: AppLike>(
        &self,
        f: &mut DrawFrame<'_, '_, H>,
        entry: EntryId,
        editor: &Editor,
        focused: Option<u32>,
    ) {
        let p = f.painter.alpha(f.page_alpha);
        let Some(settings) = &editor.draft else {
            let label = if editor.failed {
                msg::settings_retry()
            } else {
                msg::jellyfin_livetv_loading()
            };
            let text = f.measure.fit_line(label, 1200.0, size::LABEL, false);
            let rect = Rect::new(245.0, 240.0, 1200.0, 75.0);
            Label::new(text.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_TITLE).draw(p, rect);
            if editor.failed {
                self.stop(f, p, entry, RETRY, rect);
            }
            return;
        };
        if let Some(choice) = &editor.choice {
            let selected = choice.field.selected(settings);
            let end = (choice.top + CHOICE_VISIBLE).min(choice.field.count());
            let _scope = f.clip(p, CLIP);
            for index in choice.top..end {
                let elem = CHOICE_FIRST + index as u32;
                let rect = choice.rect(index, true);
                let label = choice.field.label(settings, index);
                widgets::draw_tv_view_option(
                    p,
                    f.measure,
                    rect,
                    &label,
                    focused == Some(elem),
                    index == selected,
                );
                self.stop(f, p, entry, elem, rect);
            }
            return;
        }
        let row_count = Self::fields(editor.kind);
        let yes = if settings.new_only {
            msg::jellyfin_livetv_new_only()
        } else {
            msg::jellyfin_livetv_all_episodes()
        };
        let channel = if settings.any_channel {
            msg::jellyfin_livetv_all_channels().to_owned()
        } else if settings.channel.is_empty() {
            msg::jellyfin_livetv_one_channel().to_owned()
        } else {
            msg::jellyfin_livetv_channel_only(&settings.channel)
        };
        let air = if settings.any_time {
            msg::jellyfin_livetv_anytime().to_owned()
        } else {
            settings
                .start
                .map(clock)
                .map(|time| msg::jellyfin_livetv_around_time(&time))
                .unwrap_or_default()
        };
        let keep = match settings.keep_up_to {
            0 => msg::jellyfin_livetv_keep_unlimited().to_owned(),
            1 => msg::jellyfin_livetv_one_episode().to_owned(),
            count => msg::jellyfin_livetv_episode_count(&count.to_string()),
        };
        let pre = (settings.pre_seconds / 60).to_string();
        let post = (settings.post_seconds / 60).to_string();
        let fields = [
            (msg::jellyfin_livetv_record(), yes),
            (msg::jellyfin_livetv_skip_existing(), ""),
            (msg::jellyfin_livetv_channels_label(), channel.as_str()),
            (msg::jellyfin_livetv_air_time(), air.as_str()),
            (msg::jellyfin_livetv_keep_up_to(), keep.as_str()),
            (msg::jellyfin_livetv_start_padding(), pre.as_str()),
            (msg::jellyfin_livetv_stop_padding(), post.as_str()),
        ];
        let _scope = f.clip(p, CLIP);
        let p = p.clipped(CLIP);
        for row in
            editor.first..(editor.first + 5).min(row_count + usize::from(editor.allow_cancel))
        {
            let elem = if row == row_count {
                CANCEL
            } else {
                FIELD_FIRST + row as u32
            };
            let Some(rect) = self.rect(elem, true).or_else(|| {
                if editor.confirm {
                    Some(Rect::new(
                        245.0,
                        239.0 + (row as f32 - editor.first as f32) * 156.0,
                        1430.0,
                        69.0,
                    ))
                } else {
                    None
                }
            }) else {
                continue;
            };
            let on = focused == Some(elem);
            if elem == CANCEL {
                widgets::draw_tv_view_option(
                    p,
                    f.measure,
                    rect,
                    msg::jellyfin_livetv_cancel_recording(),
                    on,
                    false,
                );
            } else {
                let field = if editor.kind == Kind::Timer {
                    row + 5
                } else {
                    row
                };
                let (title, value) = fields[field];
                if field == 1 {
                    widgets::draw_tv_form_checkbox(
                        p,
                        f.measure,
                        Rect::new(rect.x, rect.y, rect.w, 49.0),
                        title,
                        on,
                        settings.skip_existing,
                    );
                    let help = f.measure.fit_line(
                        msg::jellyfin_livetv_skip_existing_help(),
                        rect.w,
                        size::LABEL,
                        false,
                    );
                    Label::new(help.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_CAPTION)
                        .draw(p, Rect::new(rect.x, rect.y + 55.0, rect.w, 49.0));
                } else if field < 5 {
                    widgets::draw_tv_form_select(p, f.measure, rect, title, value, on);
                } else {
                    let input = editor
                        .padding_input
                        .as_ref()
                        .filter(|input| input.row as usize == row);
                    let value = input.map_or(value, |input| input.text.text());
                    let text = f.measure.fit_line(title, rect.w, size::LABEL, false);
                    Label::new(text.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_TITLE)
                        .draw(p, Rect::new(rect.x, rect.y - 49.0, rect.w, 44.0));
                    let visual = rect;
                    p.rrect(visual, 6.0, 6.0, theme::JELLYFIN_SEARCH_FIELD);
                    if on || input.is_some() {
                        let ink = if input.is_some_and(|input| input.invalid) {
                            theme::DANGER
                        } else {
                            theme::JELLYFIN_HEADER_ACTIVE
                        };
                        p.rring(visual, 5.0, 3.0, ink);
                    }
                    let text = f
                        .measure
                        .fit_line(value, rect.w - 110.0, size::HEADLINE, false);
                    Label::new(text.as_ptr(), size::HEADLINE, theme::JELLYFIN_CARD_TITLE).draw(
                        p,
                        Rect::new(visual.x + 16.0, rect.y, visual.w - 110.0, rect.h),
                    );
                    if let Some(input) = input {
                        let prefix = &input.text.text()[..input.text.caret()];
                        let x =
                            visual.x + 16.0 + f.measure.width_str(prefix, size::HEADLINE, false);
                        p.rrect(
                            Rect::new(x, visual.y + 13.0, 2.0, visual.h - 26.0),
                            0.0,
                            0.0,
                            theme::JELLYFIN_CARD_TITLE,
                        );
                    }
                    let suffix = if field == 5 {
                        msg::jellyfin_livetv_minutes_before()
                    } else {
                        msg::jellyfin_livetv_minutes_after()
                    };
                    let text = f.measure.fit_line(suffix, 270.0, size::CAPTION, false);
                    Label::new(text.as_ptr(), size::CAPTION, theme::JELLYFIN_CARD_CAPTION)
                        .h(HAlign::Left)
                        .draw(p, Rect::new(rect.x + rect.w + 16.0, rect.y, 185.0, rect.h));
                }
            }
            if !editor.confirm {
                self.stop(f, p, entry, elem, rect);
            }
        }
        if editor.failed {
            let message = f.measure.fit_line(
                msg::jellyfin_livetv_recording_failed(),
                1200.0,
                size::LABEL,
                false,
            );
            Label::new(message.as_ptr(), size::LABEL, theme::DANGER)
                .h(HAlign::Center)
                .draw(p, Rect::new(360.0, 1008.0, 1200.0, 50.0));
        }
        drop(_scope);
        if editor.confirm {
            let p = f.painter.alpha(f.page_alpha);
            p.rrect(Rect::FULL, 0.0, 0.0, theme::scrim_black(0.6));
            p.rrect(
                Rect::new(590.0, 355.0, 740.0, 350.0),
                10.0,
                10.0,
                theme::JELLYFIN_HEADER,
            );
            let label = f.measure.fit_line(
                msg::jellyfin_livetv_confirm_recording(),
                650.0,
                size::HEADLINE,
                true,
            );
            Label::new(label.as_ptr(), size::HEADLINE, theme::JELLYFIN_CARD_TITLE)
                .bold()
                .draw(p, Rect::new(630.0, 390.0, 650.0, 90.0));
            for (elem, label) in [
                (KEEP, msg::jellyfin_livetv_keep_recording()),
                (CONFIRM, msg::jellyfin_livetv_cancel_recording()),
            ] {
                if let Some(rect) = self.rect(elem, true) {
                    widgets::draw_tv_view_option(
                        p,
                        f.measure,
                        rect,
                        label,
                        focused == Some(elem),
                        false,
                    );
                    self.stop(f, p, entry, elem, rect);
                }
            }
        }
    }

    pub(super) fn draw<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, entry: EntryId) {
        let p = f.painter.alpha(f.page_alpha);
        let focus = f
            .focus
            .current
            .filter(|key| key.entry == entry)
            .map(|key| key.elem);
        if let Some(editor) = &self.editor {
            self.draw_editor(f, entry, editor, focus);
            return;
        }
        let Some(page) = self.pages.last() else {
            return;
        };
        if self.failed || self.receipt.is_some() && page.groups.is_empty() {
            let text = if self.failed {
                msg::settings_retry()
            } else {
                msg::jellyfin_livetv_loading()
            };
            let text = f.measure.fit_line(text, 1200.0, size::LABEL, false);
            let rect = Rect::new(740.0, 208.0, 440.0, 75.0);
            Label::new(text.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_TITLE)
                .h(HAlign::Center)
                .draw(p, rect);
            if self.failed {
                self.stop(f, p, entry, RETRY, rect);
            }
        }
        for elem in page.actions() {
            if elem == MORE {
                continue;
            }
            if let Some(rect) = self.rect(elem, true) {
                icons::draw(
                    p,
                    if elem == PREV {
                        Icon::ChevronLeft
                    } else {
                        Icon::Chevron
                    },
                    Rect::new(rect.cx() - 19.0, rect.cy() - 19.0, 38.0, 38.0),
                    if focus == Some(elem) {
                        theme::JELLYFIN_HEADER_ACTIVE
                    } else {
                        theme::JELLYFIN_CARD_TITLE
                    },
                );
                self.stop(f, p, entry, elem, rect);
            }
        }
        if !matches!(page.listing, Listing::Tab(_)) && page.total > 0 {
            let count = msg::music_artist_range(
                &(page.start + 1).to_string(),
                &(page.start + page.received).to_string(),
                &page.total.to_string(),
            );
            let text = f.measure.fit_line(&count, 270.0, size::LABEL, false);
            Label::new(text.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_TITLE)
                .h(HAlign::Center)
                .draw(p, Rect::new(825.0, 157.0, 270.0, 75.0));
        }
        let _scope = f.clip(p, CLIP);
        let p = p.clipped(CLIP);
        for (index, group) in page.groups.iter().enumerate() {
            let y = page.y(index, page.top);
            if y + Page::group_height(group) < 117.0 || y > 1080.0 {
                continue;
            }
            if let Some(title) = &group.title {
                let more = page.listing == Listing::Tab(Tab::Recordings)
                    && title == msg::jellyfin_livetv_latest_recordings();
                let text = f.measure.fit_line(title, 1700.0, size::DISPLAY, false);
                let ink = if more && focus == Some(MORE) {
                    theme::JELLYFIN_HEADER_ACTIVE
                } else {
                    theme::JELLYFIN_CARD_TITLE
                };
                Label::new(text.as_ptr(), size::DISPLAY, ink).draw(
                    p,
                    Rect::new(
                        63.0,
                        if group.horizontal { y - 18.0 } else { y },
                        1700.0,
                        74.0,
                    ),
                );
                if more {
                    let width = f.measure.width(&text, size::DISPLAY, false);
                    icons::draw(
                        p,
                        Icon::Chevron,
                        Rect::new(63.0 + width + 9.0, y + 7.0, 26.0, 26.0),
                        ink,
                    );
                    self.stop(
                        f,
                        p,
                        entry,
                        MORE,
                        Rect::new(63.0, y - 18.0, width + 55.0, 90.0),
                    );
                }
            }
            for (column, card) in group
                .cards
                .iter()
                .enumerate()
                .skip(group.left)
                .take(group.columns + 1)
            {
                let elem = page.elem(index, column);
                let rect = page.art_rect(index, column, true);
                self.draw_card(
                    f,
                    p,
                    entry,
                    card,
                    rect,
                    elem,
                    focus == Some(elem),
                    group.scheduled,
                    group.horizontal && !group.scheduled,
                );
            }
        }
    }
    pub(super) fn write(&self, c: &mut Canon) {
        c.bool(self.receipt.is_some())
            .u32(self.requested as u32)
            .bool(self.failed)
            .option(self.pending, |c, elem| {
                c.u32(elem);
            });
        c.u32(self.pages.len() as u32);
        for page in &self.pages {
            match &page.listing {
                Listing::Tab(tab) => {
                    c.u32(0).u32(*tab as u32);
                }
                Listing::Latest => {
                    c.u32(1);
                }
                Listing::Folder(key) => {
                    c.u32(2).str(key);
                }
            }
            c.option(page.title.as_deref(), |c, title| {
                c.str(title);
            })
            .u32(page.top as u32)
            .u64(page.total as u64)
            .u64(page.start as u64)
            .u64(page.received as u64)
            .bool(page.managed)
            .option(page.origin, |c, elem| {
                c.u32(elem);
            });
            c.u32(page.groups.len() as u32);
            for group in &page.groups {
                c.option(group.title.as_deref(), |c, title| {
                    c.str(title);
                })
                .bool(group.horizontal)
                .bool(group.scheduled)
                .bool(group.centered)
                .u32(group.columns as u32)
                .u32(group.left as u32)
                .u32(group.cards.len() as u32);
                for card in &group.cards {
                    c.u32(card.kind as u32)
                        .str(&card.id)
                        .str(&card.name)
                        .str(&card.secondary)
                        .str(&card.artwork)
                        .str(&card.channel)
                        .str(&card.channel_art)
                        .bool(card.any_time)
                        .bool(card.any_channel)
                        .option(card.start, |c, time| {
                            c.u64(time as u64);
                        })
                        .option(card.end, |c, time| {
                            c.u64(time as u64);
                        });
                }
            }
        }
        c.option(self.editor.as_ref(), |c, editor| {
            c.u32(editor.kind as u32)
                .str(&editor.id)
                .bool(editor.closing)
                .bool(editor.allow_cancel)
                .bool(editor.receipt.is_some())
                .bool(editor.failed)
                .bool(editor.confirm)
                .u32(editor.first as u32)
                .u32(editor.origin);
            c.option(editor.choice.as_ref(), |c, choice| {
                c.u32(choice.field.row()).u32(choice.top as u32);
            });
            c.option(editor.padding_input.as_ref(), |c, input| {
                c.u32(input.row)
                    .str(input.text.text())
                    .u32(input.text.caret() as u32)
                    .bool(input.invalid);
            });
            c.option(editor.settings.as_ref(), |c, settings| {
                c.str(&settings.id)
                    .str(&settings.name)
                    .str(&settings.channel)
                    .option(settings.start, |c, time| {
                        c.u64(time as u64);
                    })
                    .u64(settings.pre_seconds as u64)
                    .u64(settings.post_seconds as u64)
                    .bool(settings.new_only)
                    .bool(settings.skip_existing)
                    .bool(settings.any_channel)
                    .bool(settings.any_time)
                    .u64(settings.keep_up_to as u64);
            });
            c.option(editor.draft.as_ref(), |c, settings| {
                c.str(&settings.id)
                    .str(&settings.name)
                    .str(&settings.channel)
                    .option(settings.start, |c, time| {
                        c.u64(time as u64);
                    })
                    .u64(settings.pre_seconds as u64)
                    .u64(settings.post_seconds as u64)
                    .bool(settings.new_only)
                    .bool(settings.skip_existing)
                    .bool(settings.any_channel)
                    .bool(settings.any_time)
                    .u64(settings.keep_up_to as u64);
            });
        });
    }
}
