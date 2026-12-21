//! Fullscreen stock category sort, view and filter dialogs. A selector edits the local draft;
//! Back persists the signed preference and then allows the actual list to reload.
use crate::catalog::ServerId;
use crate::jf::livetv::{
    program_preferences::{Image, Options, SortBy},
    ProgramSection,
};
use crate::screens::registry::{AppFx, AppLike};
use crate::ui::{
    icons::{self, Icon},
    label::{HAlign, Label},
    screen::{Activate, Dir, DrawFrame, Hover, Stop},
    theme::{self, size},
    widgets, Rect,
};
use nj_machine::machine::{Canon, Effects, EntryId, FocusKey, Fx};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;
use std::sync::mpsc::{self, Receiver, TryRecvError};

const BASE: u32 = crate::ui::dispatch::STRIP_BASE - 196608;
const BY: u32 = BASE;
const ORDER: u32 = BASE + 1;
const IMAGE: u32 = BASE + 2;
const TITLE: u32 = BASE + 3;
const OPTION: u32 = BASE + 16;
const FRAME: Rect = Rect::new(0.0, 129.0, 1920.0, 951.0);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Sort,
    View,
    Filters,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Sort,
    Order,
    Image,
}

pub(super) fn sort_label(by: SortBy) -> &'static str {
    match by {
        SortBy::AirDate => msg::jellyfin_livetv_category_air_date(),
        SortBy::Name => msg::jellyfin_livetv_category_name(),
        SortBy::CommunityRating => msg::jellyfin_livetv_category_community_rating(),
        SortBy::ParentalRating => msg::jellyfin_livetv_category_parental_rating(),
        SortBy::ReleaseDate => msg::jellyfin_livetv_category_release_date(),
        SortBy::Runtime => msg::jellyfin_livetv_category_runtime(),
    }
}
fn image_label(image: Image) -> &'static str {
    match image {
        Image::Primary => msg::jellyfin_livetv_category_primary(),
        Image::Banner => msg::jellyfin_livetv_category_banner(),
        Image::Disc => msg::jellyfin_livetv_category_disc(),
        Image::Logo => msg::jellyfin_livetv_category_logo(),
        Image::Thumb => msg::jellyfin_livetv_category_thumb(),
        Image::List => msg::jellyfin_livetv_category_list(),
    }
}
fn order_label(descending: bool) -> &'static str {
    if descending {
        msg::jellyfin_livetv_category_descending()
    } else {
        msg::jellyfin_livetv_category_ascending()
    }
}
fn title_visible(image: Image) -> bool {
    !matches!(image, Image::Banner | Image::List)
}

pub(super) enum Closed {
    Stay(Option<u32>),
    Done(Options),
}
pub(super) struct Editor {
    mode: Mode,
    initial: Options,
    draft: Options,
    picker: Option<Field>,
    saving: Option<Receiver<bool>>,
    failed: bool,
}
impl Editor {
    pub(super) fn new(mode: Mode, options: Options) -> Self {
        Self {
            mode,
            initial: options,
            draft: options,
            picker: None,
            saving: None,
            failed: false,
        }
    }
    pub(super) fn title(&self) -> &'static str {
        if let Some(field) = self.picker {
            match field {
                Field::Sort => msg::jellyfin_livetv_category_sort_by(),
                Field::Order => msg::jellyfin_livetv_category_sort_order(),
                Field::Image => msg::jellyfin_livetv_category_image_type(),
            }
        } else {
            match self.mode {
                Mode::Sort => msg::jellyfin_livetv_category_sort(),
                Mode::View => msg::jellyfin_livetv_guide_settings(),
                Mode::Filters => msg::jellyfin_livetv_category_filters(),
            }
        }
    }
    fn fields(&self) -> &'static [u32] {
        match self.mode {
            Mode::Sort => &[BY, ORDER],
            Mode::View if title_visible(self.draft.view.image) => &[IMAGE, TITLE],
            Mode::View => &[IMAGE],
            Mode::Filters => &[],
        }
    }
    fn options(&self) -> usize {
        match self.picker {
            Some(Field::Sort) => SortBy::ALL.len(),
            Some(Field::Order) => 2,
            Some(Field::Image) => Image::ALL.len(),
            None => 0,
        }
    }
    fn picked(&self) -> usize {
        match self.picker {
            Some(Field::Sort) => SortBy::ALL
                .iter()
                .position(|by| *by == self.draft.sort.by)
                .unwrap_or(0),
            Some(Field::Order) => usize::from(self.draft.sort.descending),
            Some(Field::Image) => Image::ALL
                .iter()
                .position(|image| *image == self.draft.view.image)
                .unwrap_or(0),
            None => 0,
        }
    }
    pub(super) fn first(&self) -> Option<u32> {
        if self.picker.is_some() {
            Some(OPTION + self.picked() as u32)
        } else {
            self.fields().first().copied()
        }
    }
    pub(super) fn contains(&self, elem: u32) -> bool {
        if self.picker.is_some() {
            elem.checked_sub(OPTION)
                .is_some_and(|index| (index as usize) < self.options())
        } else {
            self.fields().contains(&elem)
        }
    }
    pub(super) fn count(&self) -> usize {
        if self.picker.is_some() {
            self.options()
        } else {
            self.fields().len()
        }
    }
    pub(super) fn neighbour(&self, elem: u32, dir: Dir) -> Option<u32> {
        if self.picker.is_some() {
            let index = elem.checked_sub(OPTION)? as usize;
            return match dir {
                Dir::Up => index.checked_sub(1),
                Dir::Down => (index + 1 < self.options()).then_some(index + 1),
                _ => None,
            }
            .map(|i| OPTION + i as u32);
        }
        let fields = self.fields();
        let index = fields.iter().position(|key| *key == elem)?;
        match dir {
            Dir::Up => index.checked_sub(1),
            Dir::Down => (index + 1 < fields.len()).then_some(index + 1),
            _ => None,
        }
        .map(|index| fields[index])
    }
    pub(super) fn rect(&self, elem: u32) -> Option<Rect> {
        if !self.contains(elem) {
            return None;
        }
        if self.picker.is_some() {
            let index = elem - OPTION;
            let start = (1080.0 - self.options() as f32 * 76.0) * 0.5;
            return Some(Rect::new(610.0, start + index as f32 * 76.0, 700.0, 76.0));
        }
        Some(match elem {
            BY | IMAGE => Rect::new(245.0, 239.0, 1431.0, 68.0),
            ORDER => Rect::new(245.0, 398.0, 1431.0, 68.0),
            TITLE => Rect::new(245.0, 355.0, 1431.0, 54.0),
            _ => return None,
        })
    }
    pub(super) fn activate(&mut self, elem: u32) -> Option<u32> {
        if self.saving.is_some() {
            return None;
        }
        self.failed = false;
        if let Some(field) = self.picker.take() {
            let index = elem.checked_sub(OPTION)? as usize;
            return match field {
                Field::Sort => {
                    self.draft.sort.by = *SortBy::ALL.get(index)?;
                    Some(BY)
                }
                Field::Order => {
                    self.draft.sort.descending = index != 0;
                    Some(ORDER)
                }
                Field::Image => {
                    self.draft.view.image = *Image::ALL.get(index)?;
                    Some(IMAGE)
                }
            };
        }
        if elem == TITLE {
            self.draft.view.show_title = !self.draft.view.show_title;
            return Some(TITLE);
        }
        self.picker = match elem {
            BY => Some(Field::Sort),
            ORDER => Some(Field::Order),
            IMAGE => Some(Field::Image),
            _ => None,
        };
        self.first()
    }
    pub(super) fn back<H: AppLike>(
        &mut self,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        section: ProgramSection,
        fx: &mut Effects<'_, H>,
    ) -> Closed {
        if let Some(field) = self.picker.take() {
            return Closed::Stay(Some(match field {
                Field::Sort => BY,
                Field::Order => ORDER,
                Field::Image => IMAGE,
            }));
        }
        if self.saving.is_some() {
            return Closed::Stay(None);
        }
        if self.draft == self.initial {
            return Closed::Done(self.draft);
        }
        let Some(binding) = binding else {
            self.failed = true;
            fx.invalidate(Provenance::Input);
            return Closed::Stay(None);
        };
        let (reply, receipt) = mpsc::channel();
        self.saving = Some(receipt);
        self.failed = false;
        fx.push(Fx::App(AppFx::LiveProgramOptions {
            sid,
            binding,
            section,
            options: self.draft,
            reply,
        }));
        fx.invalidate(Provenance::Input);
        Closed::Stay(None)
    }
    pub(super) fn poll<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) -> Option<Options> {
        let result = match self.saving.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => false,
            Err(TryRecvError::Empty) => return None,
        };
        self.saving = None;
        self.failed = !result;
        fx.invalidate(Provenance::Input);
        result.then_some(self.draft)
    }
    pub(super) fn draw<H: AppLike>(&self, entry: EntryId, f: &mut DrawFrame<'_, '_, H>) {
        let p = f.painter.alpha(f.page_alpha);
        let focused = f
            .focus
            .current
            .filter(|key| key.entry == entry)
            .map(|key| key.elem);
        if let Some(field) = self.picker {
            for i in 0..self.options() {
                let elem = OPTION + i as u32;
                let Some(rect) = self.rect(elem) else {
                    continue;
                };
                let label = match field {
                    Field::Sort => sort_label(SortBy::ALL[i]),
                    Field::Order => order_label(i != 0),
                    Field::Image => image_label(Image::ALL[i]),
                };
                widgets::draw_tv_view_option(
                    p,
                    f.measure,
                    rect,
                    label,
                    focused == Some(elem),
                    i == self.picked(),
                );
                if f.records_stops() {
                    f.stop(
                        p,
                        Stop {
                            key: FocusKey { entry, elem },
                            rect,
                            rest_rect: rect,
                            clip: FRAME,
                            hover: Hover::Focus,
                            activate: Activate::Press,
                        },
                    );
                }
            }
            return;
        }
        for &elem in self.fields() {
            let Some(rect) = self.rect(elem) else {
                continue;
            };
            let on = focused == Some(elem);
            if elem == TITLE {
                widgets::draw_tv_form_checkbox(
                    p,
                    f.measure,
                    rect,
                    msg::jellyfin_livetv_category_show_title(),
                    on,
                    self.draft.view.show_title,
                );
            } else {
                let (label, value) = match elem {
                    BY => (
                        msg::jellyfin_livetv_category_sort_by(),
                        sort_label(self.draft.sort.by),
                    ),
                    ORDER => (
                        msg::jellyfin_livetv_category_sort_order(),
                        order_label(self.draft.sort.descending),
                    ),
                    _ => (
                        msg::jellyfin_livetv_category_image_type(),
                        image_label(self.draft.view.image),
                    ),
                };
                widgets::draw_tv_form_select(p, f.measure, rect, label, value, on);
            }
            if f.records_stops() {
                f.stop(
                    p,
                    Stop {
                        key: FocusKey { entry, elem },
                        rect,
                        rest_rect: rect,
                        clip: FRAME,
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
                .h(HAlign::Right)
                .draw(p, Rect::new(960.0, 150.0, 700.0, 50.0));
        }
    }
    pub(super) fn probe(&self, elem: u32) -> String {
        format!(" category_editor={:?} category_picker={:?} field={} sort={:?} descending={} image={:?} show_title={} options_busy={} options_failed={}",self.mode,self.picker,elem,self.draft.sort.by,u8::from(self.draft.sort.descending),self.draft.view.image,u8::from(self.draft.view.show_title),u8::from(self.saving.is_some()),u8::from(self.failed))
    }

    pub(super) fn write(&self, c: &mut Canon) {
        c.u32(self.mode as u32);
        write_options(c, self.initial);
        write_options(c, self.draft);
        c.option(self.picker, |c, field| {
            c.u32(field as u32);
        })
        .bool(self.saving.is_some())
        .bool(self.failed);
    }
}
pub(super) fn write_options(c: &mut Canon, options: Options) {
    c.u32(options.sort.by as u32)
        .bool(options.sort.descending)
        .u32(options.view.image as u32)
        .bool(options.view.show_title);
}
