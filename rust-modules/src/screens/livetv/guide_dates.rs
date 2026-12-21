//! Stock Guide calendar strip and a bounded signed day selection. The underlying channel lineup
//! retains the on-now catalogue; this state supplies only the selected date's schedule.
use crate::catalog::ServerId;
use crate::jf::{
    ids,
    livetv::{
        guide_dates::{Day, Range},
        Error,
    },
};
use crate::screens::registry::{AppFx, AppLike};
use crate::ui::{
    fmt,
    label::{HAlign, Label},
    screen::{Activate, DrawFrame, Hover, Stop},
    theme::{self, size},
    Rect,
};
use nj_machine::machine::{Canon, Effects, EntryId, FocusKey, Fx};
use nj_machine::present::Provenance;
use std::sync::mpsc::{self, Receiver, TryRecvError};

const FIRST: u32 = crate::ui::dispatch::STRIP_BASE - 32768;
pub(super) const FRAME: Rect = Rect::new(0.0, 148.0, 1920.0, 98.0);
const TAB_WIDTH: f32 = 87.0;
const VISIBLE: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bounds {
    start: i64,
    end: i64,
}

pub(super) struct Dates {
    days: Vec<Bounds>,
    today: i64,
    selected: usize,
    requested: Option<Bounds>,
    receipt: Option<Receiver<Result<Day, Error>>>,
    data: Option<Day>,
    failed: bool,
    left: usize,
}

impl Dates {
    pub(super) fn new() -> Self {
        Self {
            days: Vec::new(),
            today: 0,
            selected: 0,
            requested: None,
            receipt: None,
            data: None,
            failed: false,
            left: 0,
        }
    }
    pub(super) fn replace(&mut self, range: Option<Range>, read: i64) {
        let Some(today) = fmt::local_day_start(read, 0) else {
            return;
        };
        let previous = self.days.get(self.selected).copied();
        let start = range
            .and_then(|range| fmt::local_day_start(range.start, 0))
            .map_or(today, |start| start.max(today));
        let end = range
            .and_then(|range| fmt::local_day_start(range.end, 0))
            .map_or(start, |end| end.max(start));
        self.today = today;
        self.days.clear();
        let mut day = start;
        while day <= end && self.days.len() < 1024 {
            let Some(next) = fmt::local_day_start(day, 1).filter(|next| *next > day) else {
                break;
            };
            self.days.push(Bounds {
                start: day,
                end: next,
            });
            day = next;
        }
        self.selected = previous
            .and_then(|previous| self.days.iter().position(|day| *day == previous))
            .unwrap_or(0);
        if self.days.get(self.selected).copied() != previous {
            self.data = None;
            self.failed = false;
        }
        self.focus(FIRST + self.selected as u32);
    }
    pub(super) fn len(&self) -> usize {
        self.days.len()
    }
    pub(super) fn selected(&self) -> Option<u32> {
        self.days
            .get(self.selected)
            .map(|_| FIRST + self.selected as u32)
    }
    pub(super) fn index(&self, elem: u32) -> Option<usize> {
        let index = elem.checked_sub(FIRST)? as usize;
        (index < self.days.len()).then_some(index)
    }
    pub(super) fn selected_start(&self) -> Option<i64> {
        self.days.get(self.selected).map(|day| day.start)
    }
    pub(super) fn is_future(&self) -> bool {
        self.selected_start()
            .is_some_and(|start| start > self.today)
    }
    pub(super) fn busy(&self) -> bool {
        self.receipt.is_some()
    }
    pub(super) fn failed(&self) -> bool {
        self.failed
    }
    pub(super) fn focus(&mut self, elem: u32) {
        if let Some(index) = self.index(elem) {
            self.left = self.left.min(index).max(index.saturating_sub(VISIBLE - 1));
        }
    }
    pub(super) fn select<H: AppLike>(
        &mut self,
        elem: u32,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        fx: &mut Effects<'_, H>,
    ) {
        let Some(index) = self.index(elem) else {
            return;
        };
        if index != self.selected {
            self.selected = index;
            self.data = None;
            self.failed = false;
        }
        self.focus(elem);
        self.request(sid, binding, fx);
    }
    pub(super) fn request<H: AppLike>(
        &mut self,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        fx: &mut Effects<'_, H>,
    ) {
        if self.receipt.is_some() {
            return;
        }
        let Some(day) = self.days.get(self.selected).copied() else {
            return;
        };
        let Some(binding) = binding else {
            self.failed = true;
            return;
        };
        self.failed = false;
        self.requested = Some(day);
        let (reply, receipt) = mpsc::channel();
        self.receipt = Some(receipt);
        fx.push(Fx::App(AppFx::LiveGuideDay {
            sid,
            binding,
            start: day.start,
            end: day.end,
            reply,
        }));
        fx.invalidate(Provenance::Input);
    }
    pub(super) fn poll<H: AppLike>(
        &mut self,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        fx: &mut Effects<'_, H>,
    ) -> bool {
        let Some(receipt) = &self.receipt else {
            return false;
        };
        let result = match receipt.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(Error::Failed),
            Err(TryRecvError::Empty) => return false,
        };
        self.receipt = None;
        let requested = self.requested.take();
        if requested != self.days.get(self.selected).copied() {
            self.request(sid, binding, fx);
            return false;
        }
        match result {
            Ok(data) => {
                self.data = Some(data);
                self.failed = false;
            }
            Err(_) => self.failed = true,
        }
        fx.invalidate(Provenance::Input);
        true
    }
    /// Project the selected day's actual programmes into current-guide-relative milliseconds.
    pub(super) fn apply(&self, rows: &mut [super::Row], base: i64) {
        if let Some(data) = &self.data {
            let delta = (data.read_unix_s - base) * 1000;
            for row in rows {
                let id = ids::normalize(&row.channel.item.id);
                row.channel.programmes = data.programmes.get(&id).cloned().unwrap_or_default();
                for programme in &mut row.channel.programmes {
                    programme.start_ms += delta;
                    programme.end_ms += delta;
                }
            }
        } else if self.is_future() {
            for row in rows {
                row.channel.programmes.clear();
            }
        }
    }
    pub(super) fn rect(&self, elem: u32, drawn: bool) -> Option<Rect> {
        let index = self.index(elem)?;
        let count = self.days.len().min(VISIBLE);
        let left = if drawn {
            self.left
        } else {
            self.left.min(index).max(index.saturating_sub(VISIBLE - 1))
        };
        let origin = (1920.0 - count as f32 * TAB_WIDTH) * 0.5;
        Some(Rect::new(
            origin + (index as f32 - left as f32) * TAB_WIDTH,
            163.0,
            TAB_WIDTH,
            72.0,
        ))
    }
    pub(super) fn draw<H: AppLike>(&self, entry: EntryId, f: &mut DrawFrame<'_, '_, H>) {
        let p = f.painter.alpha(f.page_alpha);
        let focus = f
            .focus
            .current
            .filter(|focus| focus.entry == entry)
            .map(|focus| focus.elem);
        let _scope = f.clip(p, FRAME);
        let p = p.clipped(FRAME);
        for (index, day) in self.days.iter().enumerate().skip(self.left).take(VISIBLE) {
            let elem = FIRST + index as u32;
            let Some(rect) = self.rect(elem, true) else {
                continue;
            };
            let Some((weekday, number)) = fmt::guide_day_labels(day.start) else {
                continue;
            };
            let selected = index == self.selected;
            let focused = focus == Some(elem);
            let ink = if focused || selected {
                theme::JELLYFIN_HEADER_ACTIVE
            } else {
                theme::with_a(theme::JELLYFIN_CARD_CAPTION, 0.6)
            };
            let font = if focused { size::LABEL } else { size::CAPTION };
            let label = f.measure.fit_line(&weekday, rect.w, font, false);
            Label::new(label.as_ptr(), font, ink)
                .h(HAlign::Center)
                .draw(p, Rect::new(rect.x, rect.y + 4.0, rect.w, 36.0));
            let number = f.measure.fit_line(&number, rect.w, font, false);
            Label::new(number.as_ptr(), font, ink)
                .h(HAlign::Center)
                .draw(p, Rect::new(rect.x, rect.y + 33.0, rect.w, 36.0));
            if f.records_stops() {
                f.stop(
                    p,
                    Stop {
                        key: FocusKey { entry, elem },
                        rect,
                        rest_rect: rect,
                        clip: FRAME,
                        hover: Hover::Focus,
                        activate: Activate::Direct,
                    },
                );
            }
        }
    }
    pub(super) fn write(&self, c: &mut Canon) {
        c.u64(self.today as u64)
            .u32(self.selected as u32)
            .u32(self.left as u32)
            .bool(self.failed)
            .bool(self.receipt.is_some())
            .option(self.requested, |c, bounds| {
                c.u64(bounds.start as u64).u64(bounds.end as u64);
            });
        c.u32(self.days.len() as u32);
        for day in &self.days {
            c.u64(day.start as u64).u64(day.end as u64);
        }
        c.option(self.data.as_ref(), |c, data| {
            c.u64(data.start as u64)
                .u64(data.end as u64)
                .u64(data.read_unix_s as u64)
                .u32(data.programmes.len() as u32);
            for (id, programmes) in &data.programmes {
                c.str(id).u32(programmes.len() as u32);
                for programme in programmes {
                    c.str(&programme.id)
                        .str(&programme.name)
                        .str(&programme.episode_caption)
                        .str(&programme.overview)
                        .str(&programme.thumb)
                        .u64(programme.start_ms as u64)
                        .u64(programme.end_ms as u64)
                        .u32(programme.genres.len() as u32);
                    for genre in &programme.genres {
                        c.str(genre);
                    }
                    super::guide_settings::write_flags(c, programme.flags);
                }
            }
        });
    }
}
