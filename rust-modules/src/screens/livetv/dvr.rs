//! The native programme recording controls. An action uses the programme and sign-in captured when
//! its detail was opened; the worker reads the authoritative timer state after each mutation.
use crate::catalog::ServerId;
use crate::jf::livetv::{
    dvr::{Change, ProgrammeTimers},
    Error,
};
use crate::screens::registry::{AppFx, AppLike};
use crate::ui::{
    label::{HAlign, Label},
    screen::{Activate, DrawFrame, Hover, Stop},
    theme::{self, size},
    Rect,
};
use nj_machine::machine::{Canon, Effects, EntryId, FocusKey, Fx};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) const RECORD: u32 = 22;
pub(super) const SERIES: u32 = 23;
pub(super) const KEEP: u32 = 24;
pub(super) const CANCEL: u32 = 25;
pub(super) const SINGLE_SETTINGS: u32 = 28;
pub(super) const SERIES_SETTINGS: u32 = 29;
pub(super) const ACTION_FRAME: Rect = Rect::new(623.0, 287.0, 560.0, 445.0);
pub(super) const CONFIRM_FRAME: Rect = Rect::new(590.0, 355.0, 740.0, 350.0);

struct Context {
    sid: ServerId,
    binding: (u32, u32),
    programme: String,
}
#[derive(Clone, Copy)]
enum Notice {
    Record,
    Series,
    Cancel,
    CancelSeries,
    Failed,
}

pub(super) struct Dvr {
    context: Option<Context>,
    status: Option<ProgrammeTimers>,
    receipt: Option<Receiver<Result<ProgrammeTimers, Error>>>,
    operation: Option<Change>,
    confirmation: Option<Change>,
    notice: Option<(Notice, u32)>,
}

impl Dvr {
    pub(super) fn new() -> Self {
        Self {
            context: None,
            status: None,
            receipt: None,
            operation: None,
            confirmation: None,
            notice: None,
        }
    }

    pub(super) fn open<H: AppLike>(
        &mut self,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        programme: &str,
        fx: &mut Effects<'_, H>,
    ) {
        *self = Self::new();
        if programme.is_empty() {
            return;
        }
        let Some(binding) = binding else {
            return;
        };
        self.context = Some(Context {
            sid,
            binding,
            programme: programme.to_owned(),
        });
        let (reply, receipt) = mpsc::channel();
        self.receipt = Some(receipt);
        fx.push(Fx::App(AppFx::LiveProgrammeTimers {
            sid,
            binding,
            programme: programme.to_owned(),
            reply,
        }));
        fx.invalidate(Provenance::Input);
    }

    pub(super) fn close(&mut self) {
        *self = Self::new();
    }

    pub(super) fn poll<H: AppLike>(&mut self, now: u32, fx: &mut Effects<'_, H>) {
        if self
            .notice
            .is_some_and(|(_, at)| now.wrapping_sub(at) > 3000)
        {
            self.notice = None;
            fx.invalidate(Provenance::Input);
        }
        let Some(receipt) = &self.receipt else { return };
        let result = match receipt.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(Error::Failed),
        };
        self.receipt = None;
        let operation = self.operation.take();
        match result {
            Ok(status) => {
                self.status = Some(status);
                if let Some(operation) = operation {
                    self.notice = Some((
                        match operation {
                            Change::Record => Notice::Record,
                            Change::RecordSeries => Notice::Series,
                            Change::Cancel(_) => Notice::Cancel,
                            Change::CancelSeries(_) => Notice::CancelSeries,
                        },
                        now,
                    ));
                }
            }
            Err(_) => {
                if operation.is_some() {
                    self.notice = Some((Notice::Failed, now));
                }
            }
        }
        fx.invalidate(Provenance::Input);
    }

    pub(super) fn is_series(&self) -> bool {
        self.status.as_ref().is_some_and(|status| status.is_series)
    }

    pub(super) fn episode_line(&self) -> Option<String> {
        let status = self.status.as_ref()?;
        if !status.is_series {
            return None;
        }
        let title = status.episode_title.as_deref().unwrap_or("");
        let prefix = match (status.season, status.episode) {
            (Some(season), Some(episode)) => format!("S{season} - {episode}."),
            (None, Some(episode)) => format!("{episode}."),
            _ => String::new(),
        };
        let line = [prefix.as_str(), title]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        (!line.is_empty()).then_some(line)
    }

    pub(super) fn actions(&self) -> &[u32] {
        let Some(status) = &self.status else {
            return &[];
        };
        if !status.can_manage {
            return &[];
        }
        match (
            status.is_series,
            status.series.is_some(),
            status.single.is_some(),
        ) {
            (true, true, true) => &[SERIES, SERIES_SETTINGS, RECORD, SINGLE_SETTINGS],
            (true, true, false) => &[SERIES, SERIES_SETTINGS, RECORD],
            (true, false, true) => &[SERIES, RECORD, SINGLE_SETTINGS],
            (true, false, false) => &[SERIES, RECORD],
            (false, _, true) => &[RECORD, SINGLE_SETTINGS],
            _ => &[RECORD],
        }
    }

    pub(super) fn settings_target(
        &self,
        elem: u32,
    ) -> Option<(crate::jf::livetv::dvr::browse::Kind, String)> {
        use crate::jf::livetv::dvr::browse::Kind;
        let status = self.status.as_ref()?;
        if !status.can_manage || self.receipt.is_some() {
            return None;
        }
        match elem {
            SINGLE_SETTINGS => status.single.clone().map(|id| (Kind::Timer, id)),
            SERIES_SETTINGS => status.series.clone().map(|id| (Kind::SeriesTimer, id)),
            _ => None,
        }
    }

    pub(super) fn confirming(&self) -> bool {
        self.confirmation.is_some()
    }
    pub(super) fn confirm_origin(&self) -> Option<u32> {
        self.confirmation.as_ref().map(|change| {
            if matches!(change, Change::CancelSeries(_)) {
                SERIES
            } else {
                RECORD
            }
        })
    }

    pub(super) fn probe(&self) -> String {
        let managed = self.status.as_ref().is_some_and(|status| status.can_manage);
        let single = self
            .status
            .as_ref()
            .is_some_and(|status| status.single.is_some());
        let series = self
            .status
            .as_ref()
            .is_some_and(|status| status.series.is_some());
        format!(
            " dvr_manage={} dvr_single={} dvr_series={} dvr_pending={} dvr_confirm={}",
            u8::from(managed),
            u8::from(single),
            u8::from(series),
            u8::from(self.receipt.is_some()),
            u8::from(self.confirming())
        )
    }

    pub(super) fn back<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) -> bool {
        if self.confirmation.take().is_none() {
            return false;
        }
        fx.invalidate(Provenance::Input);
        true
    }

    fn send<H: AppLike>(&mut self, change: Change, fx: &mut Effects<'_, H>) {
        let Some(context) = &self.context else { return };
        if self.receipt.is_some() {
            return;
        }
        let (reply, receipt) = mpsc::channel();
        self.receipt = Some(receipt);
        self.operation = Some(change.clone());
        self.notice = None;
        fx.push(Fx::App(AppFx::LiveTimerChange {
            sid: context.sid,
            binding: context.binding,
            programme: context.programme.clone(),
            change,
            reply,
        }));
        fx.invalidate(Provenance::Input);
    }

    pub(super) fn activate<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) -> bool {
        if self.confirming() {
            if elem == CANCEL {
                if let Some(change) = self.confirmation.take() {
                    self.send(change, fx);
                }
            } else if elem == KEEP {
                self.back(fx);
            }
            return true;
        }
        if self.settings_target(elem).is_some() || !self.actions().contains(&elem) {
            return false;
        }
        if self.receipt.is_some() {
            return true;
        }
        let status = self.status.as_ref().expect("available recording action");
        let change = if elem == SERIES {
            status
                .series
                .clone()
                .map(Change::CancelSeries)
                .unwrap_or(Change::RecordSeries)
        } else {
            status
                .single
                .clone()
                .map(Change::Cancel)
                .unwrap_or(Change::Record)
        };
        if matches!(change, Change::Cancel(_) | Change::CancelSeries(_)) {
            self.confirmation = Some(change);
            fx.invalidate(Provenance::Input);
        } else {
            self.send(change, fx);
        }
        true
    }

    pub(super) fn rect(&self, elem: u32, playing: bool) -> Option<Rect> {
        if self.confirming() {
            return match elem {
                KEEP => Some(Rect::new(630.0, 578.0, 340.0, 87.0)),
                CANCEL => Some(Rect::new(980.0, 578.0, 310.0, 87.0)),
                _ => None,
            };
        }
        self.action_rect(elem, playing)
    }

    fn action_rect(&self, elem: u32, playing: bool) -> Option<Rect> {
        if !self.actions().contains(&elem) {
            return None;
        }
        let offset = if playing { 112.0 } else { 0.0 };
        let y = if self.is_series() {
            if matches!(elem, SERIES | SERIES_SETTINGS) {
                341.0
            } else {
                464.0
            }
        } else {
            287.0
        };
        Some(Rect::new(
            if matches!(elem, SINGLE_SETTINGS | SERIES_SETTINGS) {
                907.0
            } else {
                623.0
            },
            y + offset,
            270.0,
            85.0,
        ))
    }

    pub(super) fn overview_y(&self, playing: bool) -> f32 {
        self.actions()
            .last()
            .and_then(|elem| self.action_rect(*elem, playing))
            .map_or(453.0, |rect| (rect.y + rect.h + 80.0).max(453.0))
    }

    fn label(&self, elem: u32) -> &'static str {
        let status = self.status.as_ref().expect("available recording action");
        if elem == SERIES {
            if status.series.is_some() {
                msg::jellyfin_livetv_cancel_series()
            } else {
                msg::jellyfin_livetv_record_series()
            }
        } else if status.in_progress {
            msg::jellyfin_livetv_stop_recording()
        } else if status.single.is_some() {
            msg::jellyfin_livetv_do_not_record()
        } else {
            msg::jellyfin_livetv_record()
        }
    }

    pub(super) fn draw<H: AppLike>(
        &self,
        entry: EntryId,
        playing: bool,
        f: &mut DrawFrame<'_, '_, H>,
    ) {
        let p = f.painter.alpha(f.page_alpha);
        let focused = f
            .focus
            .current
            .filter(|key| key.entry == entry)
            .map(|key| key.elem);
        {
            for &elem in self.actions() {
                let Some(rect) = self.action_rect(elem, playing) else {
                    continue;
                };
                let s = if focused == Some(elem) { 1.2 } else { 1.0 };
                let drawn = rect.scaled(s);
                if matches!(elem, SINGLE_SETTINGS | SERIES_SETTINGS) {
                    let label = if elem == SERIES_SETTINGS {
                        msg::jellyfin_livetv_series_settings()
                    } else {
                        msg::jellyfin_livetv_timer_settings()
                    };
                    let ink = if focused == Some(elem) {
                        theme::JELLYFIN_HEADER_ACTIVE
                    } else {
                        theme::JELLYFIN_CARD_TITLE
                    };
                    let text = f.measure.fit_line(label, drawn.w - 24.0, size::LABEL, true);
                    Label::new(text.as_ptr(), size::LABEL, ink)
                        .bold()
                        .draw(p, drawn);
                    if !self.confirming() && f.records_stops() {
                        f.stop(
                            p,
                            Stop {
                                key: FocusKey { entry, elem },
                                rect: drawn,
                                rest_rect: rect,
                                clip: Rect::FULL,
                                hover: Hover::Focus,
                                activate: Activate::Direct,
                            },
                        );
                    }
                    continue;
                }
                p.rrect(
                    drawn,
                    5.0,
                    5.0,
                    if focused == Some(elem) {
                        theme::JELLYFIN_DIALOG_FOCUS
                    } else {
                        theme::JELLYFIN_RECORDING_BUTTON
                    },
                );
                let status = self.status.as_ref().expect("available recording action");
                let recorded = if elem == SERIES {
                    status.series.is_some()
                } else {
                    status.single.is_some()
                };
                let ink = if recorded {
                    theme::DANGER
                } else {
                    theme::JELLYFIN_CARD_TITLE
                };
                let side = 24.0 * s;
                let icon_left = if elem == SERIES { 28.0 } else { 33.0 };
                let dot = Rect::new(drawn.x + icon_left * s, drawn.cy() - side / 2.0, side, side);
                if elem == SERIES {
                    let rim = Rect::new(dot.x + 10.0 * s, dot.y, side, side);
                    p.rrect(rim, side / 2.0, side / 2.0, ink);
                    let background = if focused == Some(elem) {
                        theme::JELLYFIN_DIALOG_FOCUS
                    } else {
                        theme::JELLYFIN_RECORDING_BUTTON
                    };
                    p.rrect(rim.inset(3.0 * s), side / 2.0, side / 2.0, background);
                }
                p.rrect(dot, side / 2.0, side / 2.0, ink);
                let font = (size::LABEL as f32 * s) as i32;
                let text = f
                    .measure
                    .fit_line(self.label(elem), drawn.w - 79.0 * s, font, true);
                Label::new(
                    text.as_ptr(),
                    font,
                    if self.receipt.is_some() {
                        theme::JELLYFIN_CARD_CAPTION
                    } else {
                        theme::JELLYFIN_CARD_TITLE
                    },
                )
                .bold()
                .h(HAlign::Left)
                .draw(
                    p,
                    Rect::new(drawn.x + 64.0 * s, drawn.y, drawn.w - 79.0 * s, drawn.h),
                );
                if !self.confirming() && f.records_stops() {
                    f.stop(
                        p,
                        Stop {
                            key: FocusKey { entry, elem },
                            rect: drawn,
                            rest_rect: rect,
                            clip: Rect::FULL,
                            hover: Hover::Focus,
                            activate: Activate::Direct,
                        },
                    );
                }
            }
        }
        if let Some((notice, _)) = self.notice {
            let text = match notice {
                Notice::Record => msg::jellyfin_livetv_recorded(),
                Notice::Series => msg::jellyfin_livetv_series_recorded(),
                Notice::Cancel => msg::jellyfin_livetv_recording_cancelled(),
                Notice::CancelSeries => msg::jellyfin_livetv_series_cancelled(),
                Notice::Failed => msg::jellyfin_livetv_recording_failed(),
            };
            let frame = Rect::new(610.0, 963.0, 700.0, 78.0);
            p.rrect(frame, 9.0, 9.0, theme::JELLYFIN_HEADER);
            let text = f.measure.fit_line(text, frame.w - 40.0, size::LABEL, false);
            Label::new(text.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_TITLE)
                .h(HAlign::Center)
                .draw(p, frame);
        }
    }

    pub(super) fn draw_confirmation<H: AppLike>(
        &self,
        entry: EntryId,
        f: &mut DrawFrame<'_, '_, H>,
    ) {
        if !self.confirming() {
            return;
        }
        let p = f.painter.alpha(f.page_alpha);
        p.rrect(Rect::FULL, 0.0, 0.0, theme::scrim_black(0.6));
        p.rrect(CONFIRM_FRAME, 10.0, 10.0, theme::JELLYFIN_HEADER);
        let title = f.measure.fit_line(
            msg::jellyfin_livetv_confirm_recording(),
            650.0,
            size::HEADLINE,
            true,
        );
        Label::new(title.as_ptr(), size::HEADLINE, theme::JELLYFIN_CARD_TITLE)
            .bold()
            .h(HAlign::Left)
            .draw(p, Rect::new(630.0, 390.0, 650.0, 90.0));
        let active = f
            .focus
            .current
            .filter(|key| key.entry == entry)
            .map(|key| key.elem);
        for (elem, label) in [
            (KEEP, msg::jellyfin_livetv_keep_recording()),
            (CANCEL, msg::jellyfin_livetv_cancel_recording()),
        ] {
            let Some(rect) = self.rect(elem, false) else {
                continue;
            };
            let focused = active == Some(elem);
            p.rrect(
                rect,
                6.0,
                6.0,
                if focused {
                    theme::JELLYFIN_HEADER_ACTIVE
                } else {
                    theme::JELLYFIN_RECORDING_BUTTON
                },
            );
            let text = f.measure.fit_line(label, rect.w - 20.0, size::LABEL, true);
            Label::new(text.as_ptr(), size::LABEL, theme::TINT_WHITE)
                .bold()
                .h(HAlign::Center)
                .draw(p, rect);
            if f.records_stops() {
                f.stop(
                    p,
                    Stop {
                        key: FocusKey { entry, elem },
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

    pub(super) fn write(&self, c: &mut Canon) {
        c.option(self.context.as_ref(), |c, context| {
            c.u32(u32::from(context.sid.raw()))
                .u32(context.binding.0)
                .u32(context.binding.1)
                .str(&context.programme);
        });
        c.option(self.status.as_ref(), |c, status| {
            c.bool(status.can_manage)
                .bool(status.is_series)
                .option(status.episode_title.as_deref(), |c, title| {
                    c.str(title);
                })
                .option(status.season, |c, number| {
                    c.u64(number as u64);
                })
                .option(status.episode, |c, number| {
                    c.u64(number as u64);
                })
                .option(status.single.as_deref(), |c, id| {
                    c.str(id);
                })
                .option(status.series.as_deref(), |c, id| {
                    c.str(id);
                })
                .bool(status.in_progress);
        })
        .bool(self.receipt.is_some());
        for change in [&self.operation, &self.confirmation] {
            c.option(change.as_ref(), |c, change| match change {
                Change::Record => {
                    c.u32(0);
                }
                Change::RecordSeries => {
                    c.u32(1);
                }
                Change::Cancel(id) => {
                    c.u32(2).str(id);
                }
                Change::CancelSeries(id) => {
                    c.u32(3).str(id);
                }
            });
        }
        c.option(self.notice, |c, (notice, at)| {
            c.u32(notice as u32).u32(at);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct TestHost;
    impl nj_machine::machine::Host for TestHost {
        type Arg = crate::ui::fixture::FixtureArg;
        type Fx = AppFx;
        type Msg = crate::screens::registry::AppMsg;
        type Elem = u32;
        type Views<'a> = ();
        type Init = crate::ui::fixture::FixtureArg;
        type Memory = ();
    }

    #[test]
    fn cancel_requires_explicit_confirmation_and_preserves_timer_identity() {
        let mut dvr = Dvr::new();
        dvr.context = Some(Context {
            sid: ServerId::UNSET,
            binding: (7, 9),
            programme: "program".into(),
        });
        dvr.status = Some(ProgrammeTimers {
            can_manage: true,
            single: Some("timer".into()),
            ..Default::default()
        });
        let mut output = Vec::new();
        let mut present = nj_machine::present::Present::new();
        {
            let mut effects = Effects::<TestHost>::new(
                &mut output,
                nj_machine::machine::MachineId::Session,
                &mut present,
            );
            assert!(dvr.activate(RECORD, &mut effects));
            assert!(dvr.confirming());
            assert!(dvr.activate(KEEP, &mut effects));
            assert!(!dvr.confirming());
        }
        assert!(output
            .iter()
            .all(|effect| !matches!(&effect.fx, Fx::App(AppFx::LiveTimerChange { .. }))));
        {
            let mut effects = Effects::<TestHost>::new(
                &mut output,
                nj_machine::machine::MachineId::Session,
                &mut present,
            );
            dvr.activate(RECORD, &mut effects);
            dvr.activate(CANCEL, &mut effects);
        }
        assert!(output.iter().any(|effect|matches!(&effect.fx,Fx::App(AppFx::LiveTimerChange{binding:(7,9),programme,change:Change::Cancel(id),..}) if programme=="program"&&id=="timer")));
    }
}
