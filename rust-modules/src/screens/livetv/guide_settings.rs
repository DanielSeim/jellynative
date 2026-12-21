//! Native fullscreen stock Guide settings, with staged Back and signed channel order receipts.
use crate::catalog::ServerId;
use crate::jf::{
    ids,
    livetv::{
        guide_options::{self, Categories, Flags, Settings},
        Error,
    },
};
use crate::screens::registry::{AppFx, AppLike};
use crate::ui::{
    icons::{self, Icon},
    label::Label,
    screen::{Activate, At, DrawFrame, Hover, Stop},
    theme::{self, size},
    widgets, Rect,
};
use nj_machine::machine::{Canon, Effects, EntryId, FocusKey, Fx};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) const MORE: u32 = 31;
pub(super) const FIRST: u32 = crate::ui::dispatch::STRIP_BASE - 65536;
pub(super) const COUNT: usize = 13;
pub(super) const CLIP: Rect = Rect::new(0.0, 129.0, 1920.0, 951.0);
pub(super) const TOOL: Rect = Rect::new(86.0, 245.0, 86.0, 76.0);
const Y: [f32; COUNT] = [
    258.0, 302.0, 390.0, 558.0, 635.0, 712.0, 789.0, 866.0, 980.0, 1128.0, 1205.0, 1282.0, 1359.0,
];

#[derive(Clone, Copy)]
struct Draft {
    settings: Settings,
    categories: Categories,
}

pub(super) struct State {
    current: Draft,
    editor: Option<Draft>,
    saving: Option<Receiver<bool>>,
    receipt: Option<Receiver<Result<Vec<String>, Error>>>,
    requested: Option<(Settings, Categories)>,
    order: Option<Vec<String>>,
    failed: bool,
    focus: usize,
    scroll: f32,
}

impl State {
    pub(super) fn new(sid: ServerId, binding: Option<(u32, u32)>) -> Self {
        Self {
            current: Draft {
                settings: guide_options::current(sid, binding),
                categories: Categories::default(),
            },
            editor: None,
            saving: None,
            receipt: None,
            requested: None,
            order: None,
            failed: false,
            focus: 0,
            scroll: 0.0,
        }
    }
    pub(super) fn open(&mut self) {
        self.editor = Some(self.current);
        self.focus = 0;
        self.scroll = 0.0;
    }
    pub(super) fn editing(&self) -> bool {
        self.editor.is_some()
    }
    pub(super) fn busy(&self) -> bool {
        self.receipt.is_some() || self.saving.is_some()
    }
    pub(super) fn failed(&self) -> bool {
        self.failed
    }
    pub(super) fn contains(&self, elem: u32) -> bool {
        self.editing() && index(elem).is_some()
    }
    pub(super) fn focus(&mut self, elem: u32) {
        if let Some(i) = index(elem) {
            self.focus = i;
            self.scroll = (Y[i] - 760.0).max(0.0);
        }
    }
    pub(super) fn selected(&self) -> u32 {
        FIRST + self.focus as u32
    }
    pub(super) fn rect(&self, elem: u32, at: At) -> Option<Rect> {
        let i = index(elem)?;
        let scroll = if at == At::Drawn {
            self.scroll
        } else {
            (Y[i] - 760.0).max(0.0)
        };
        Some(Rect::new(245.0, Y[i] - scroll, 1400.0, 54.0))
    }
    pub(super) fn activate(&mut self, elem: u32) {
        if self.saving.is_some() {
            return;
        }
        let Some(i) = index(elem) else { return };
        let Some(draft) = self.editor.as_mut() else {
            return;
        };
        match i {
            0 => draft.settings.recent = false,
            1 => draft.settings.recent = true,
            2 => draft.settings.favourite_first = !draft.settings.favourite_first,
            3 => draft.settings.hd = !draft.settings.hd,
            4 => draft.settings.live = !draft.settings.live,
            5 => draft.settings.new = !draft.settings.new,
            6 => draft.settings.premiere = !draft.settings.premiere,
            7 => draft.settings.repeat = !draft.settings.repeat,
            8 => draft.settings.colors = !draft.settings.colors,
            9 => draft.categories.movies = !draft.categories.movies,
            10 => draft.categories.sports = !draft.categories.sports,
            11 => draft.categories.kids = !draft.categories.kids,
            12 => draft.categories.news = !draft.categories.news,
            _ => {}
        }
        self.failed = false;
    }
    pub(super) fn close<H: AppLike>(
        &mut self,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        fx: &mut Effects<'_, H>,
    ) {
        let Some(draft) = self.editor else { return };
        if self.saving.is_some() {
            return;
        }
        if draft.settings == self.current.settings {
            self.accept(sid, binding, fx);
            return;
        }
        let Some(binding) = binding else {
            self.failed = true;
            fx.invalidate(Provenance::Input);
            return;
        };
        let (reply, receipt) = mpsc::channel();
        self.saving = Some(receipt);
        self.failed = false;
        fx.push(Fx::App(AppFx::LiveGuideSettings {
            sid,
            binding,
            settings: draft.settings,
            reply,
        }));
        fx.invalidate(Provenance::Input);
    }
    fn accept<H: AppLike>(
        &mut self,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        fx: &mut Effects<'_, H>,
    ) {
        if let Some(draft) = self.editor.take() {
            let changed = draft.settings != self.current.settings
                || draft.categories != self.current.categories;
            self.current = draft;
            if changed || self.failed {
                self.order = Some(Vec::new());
                self.request(sid, binding, fx);
            }
        }
        self.failed = false;
        fx.invalidate(Provenance::Input);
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
        let Some(binding) = binding else { return };
        let (reply, receipt) = mpsc::channel();
        self.receipt = Some(receipt);
        self.failed = false;
        self.requested = Some((self.current.settings, self.current.categories));
        fx.push(Fx::App(AppFx::LiveGuideChannels {
            sid,
            binding,
            settings: self.current.settings,
            categories: self.current.categories,
            reply,
        }));
        fx.invalidate(Provenance::Input);
    }
    /// A signed response applies only to the settings that caused it, retaining the actual empty result.
    pub(super) fn poll<H: AppLike>(
        &mut self,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        fx: &mut Effects<'_, H>,
    ) -> bool {
        let mut changed = false;
        if let Some(receipt) = &self.saving {
            match receipt.try_recv() {
                Ok(true) => {
                    self.saving = None;
                    self.accept(sid, binding, fx);
                    changed = true;
                }
                Ok(false) | Err(TryRecvError::Disconnected) => {
                    self.saving = None;
                    self.failed = true;
                    fx.invalidate(Provenance::Input);
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receipt) = &self.receipt {
            let result = match receipt.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Disconnected) => Err(Error::Failed),
                Err(TryRecvError::Empty) => return changed,
            };
            self.receipt = None;
            let requested = self.requested.take();
            if requested != Some((self.current.settings, self.current.categories)) {
                self.request(sid, binding, fx);
                return changed;
            }
            match result {
                Ok(order) => {
                    self.order = Some(order);
                    self.failed = false;
                    changed = true;
                }
                Err(_) => self.failed = true,
            }
            fx.invalidate(Provenance::Input);
        }
        changed
    }
    pub(super) fn apply(&self, rows: &mut Vec<super::Row>) {
        if let Some(order) = &self.order {
            let mut original = std::mem::take(rows);
            let by_id: std::collections::BTreeMap<_, _> = original
                .drain(..)
                .map(|row| (ids::normalize(&row.channel.item.id), row))
                .collect();
            let mut by_id = by_id;
            rows.extend(order.iter().filter_map(|id| by_id.remove(id)));
        }
    }
    pub(super) fn show_programme(&self, flags: Flags) -> bool {
        self.current.categories.contains(flags.category)
    }
    pub(super) fn settings(&self) -> Settings {
        self.current.settings
    }
    pub(super) fn draw_tool(p: crate::ui::Painter, focused: bool) {
        if focused {
            p.rrect(TOOL, 38.0, 38.0, theme::JELLYFIN_DIALOG_FOCUS);
        }
        icons::draw(
            p,
            Icon::MoreVertical,
            Rect::new(TOOL.cx() - 17.0, TOOL.cy() - 17.0, 34.0, 34.0),
            if focused {
                theme::JELLYFIN_HEADER_ACTIVE
            } else {
                theme::JELLYFIN_CARD_TITLE
            },
        );
    }
    pub(super) fn draw<H: AppLike>(&self, entry: EntryId, f: &mut DrawFrame<'_, '_, H>) {
        let Some(draft) = self.editor else { return };
        let p = f.painter.alpha(f.page_alpha);
        let focused = f
            .focus
            .current
            .filter(|key| key.entry == entry)
            .map(|key| key.elem);
        let _scope = f.clip(p, CLIP);
        let p = p.clipped(CLIP);
        for (y, heading) in [
            (210.0, msg::jellyfin_livetv_sort_channels()),
            (502.0, msg::jellyfin_livetv_show_indicators()),
            (1074.0, msg::jellyfin_livetv_categories()),
        ] {
            let text = f.measure.fit_line(heading, 1100.0, size::HEADLINE, false);
            Label::new(text.as_ptr(), size::HEADLINE, theme::JELLYFIN_CARD_CAPTION)
                .draw(p, Rect::new(245.0, y - self.scroll, 1100.0, 50.0));
        }
        let labels = [
            msg::jellyfin_livetv_channel_number(),
            msg::jellyfin_livetv_recently_watched(),
            msg::jellyfin_livetv_favorite_first(),
            msg::jellyfin_livetv_hd_programs(),
            msg::jellyfin_livetv_live_broadcasts(),
            msg::jellyfin_livetv_new_episodes(),
            msg::jellyfin_livetv_premieres(),
            msg::jellyfin_livetv_repeat_episodes(),
            msg::jellyfin_livetv_color_backgrounds(),
            msg::jellyfin_livetv_movies(),
            msg::jellyfin_livetv_sports(),
            msg::jellyfin_livetv_kids(),
            msg::jellyfin_livetv_news(),
        ];
        let checked = [
            !draft.settings.recent,
            draft.settings.recent,
            draft.settings.favourite_first,
            draft.settings.hd,
            draft.settings.live,
            draft.settings.new,
            draft.settings.premiere,
            draft.settings.repeat,
            draft.settings.colors,
            draft.categories.movies,
            draft.categories.sports,
            draft.categories.kids,
            draft.categories.news,
        ];
        for i in 0..COUNT {
            let elem = FIRST + i as u32;
            let Some(rect) = self.rect(elem, At::Drawn) else {
                continue;
            };
            if i < 2 {
                widgets::draw_tv_sort_radio(
                    p,
                    f.measure,
                    Rect::new(rect.x - 10.0, rect.y, rect.w, rect.h),
                    labels[i],
                    focused == Some(elem),
                    checked[i],
                );
            } else {
                widgets::draw_tv_form_checkbox(
                    p,
                    f.measure,
                    rect,
                    labels[i],
                    focused == Some(elem),
                    checked[i],
                );
            }
            if f.records_stops() {
                f.stop(
                    p,
                    Stop {
                        key: FocusKey { entry, elem },
                        rect,
                        rest_rect: rect,
                        clip: CLIP,
                        hover: Hover::Focus,
                        activate: Activate::Press,
                    },
                );
            }
        }
        if self.failed || self.saving.is_some() {
            let text = f.measure.fit_line(
                if self.failed {
                    msg::jellyfin_livetv_failed()
                } else {
                    msg::jellyfin_livetv_loading()
                },
                700.0,
                size::LABEL,
                false,
            );
            Label::new(text.as_ptr(), size::LABEL, theme::JELLYFIN_CARD_CAPTION)
                .draw(p, Rect::new(1000.0, 150.0, 700.0, 50.0));
        }
    }
    pub(super) fn probe(&self, elem: u32) -> String {
        let d = self.editor.unwrap_or(self.current);
        format!(" guide_editor={} guide_field={} guide_colors={} guide_movies={} guide_news={} guide_busy={} guide_failed={} guide_order={}",
            u8::from(self.editing()),index(elem).map_or(-1,|i|i as i32),u8::from(d.settings.colors),u8::from(d.categories.movies),u8::from(d.categories.news),u8::from(self.busy()),u8::from(self.failed),self.order.as_ref().map_or(-1,|ids|ids.len() as i32))
    }

    pub(super) fn write(&self, c: &mut Canon) {
        fn draft(c: &mut Canon, d: Draft) {
            let s = d.settings;
            let x = d.categories;
            c.bool(s.recent)
                .bool(s.favourite_first)
                .bool(s.hd)
                .bool(s.live)
                .bool(s.new)
                .bool(s.premiere)
                .bool(s.repeat)
                .bool(s.colors)
                .bool(x.movies)
                .bool(x.sports)
                .bool(x.kids)
                .bool(x.news);
        }
        draft(c, self.current);
        c.option(self.requested, |c, (settings, categories)| {
            draft(
                c,
                Draft {
                    settings,
                    categories,
                },
            )
        });
        c.option(self.editor, draft)
            .bool(self.failed)
            .bool(self.busy())
            .u32(self.focus as u32)
            .f32(self.scroll);
        c.option(self.order.as_ref(), |c, ids| {
            c.u32(ids.len() as u32);
            for id in ids {
                c.str(id);
            }
        });
    }
}
fn index(elem: u32) -> Option<usize> {
    let i = elem.checked_sub(FIRST)? as usize;
    (i < COUNT).then_some(i)
}

pub(super) fn write_flags(c: &mut Canon, flags: Flags) {
    c.u32(flags.category as u32)
        .bool(flags.hd)
        .bool(flags.live)
        .bool(flags.premiere)
        .bool(flags.repeat)
        .bool(flags.series);
}
