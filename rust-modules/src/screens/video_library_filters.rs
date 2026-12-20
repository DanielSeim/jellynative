//! Stock television video filter choices, using the shared Jellyfin checkbox renderer.
use crate::jf::video_library::{Facet, Facets, Filter, Filters, Library, Tab};
use crate::screens::registry::AppLike;
use crate::ui::screen::{Activate, Dir, DrawFrame, Hover, Placed, Step, Stop};
use crate::ui::{Painter, Rect, icons::Icon, label::Label, theme, widgets};
use nj_machine::machine::{Canon, EntryId, FocusKey};
use nj_platform::i18n::msg;
use std::sync::mpsc::{Receiver, TryRecvError};

const BASE: u32 = 0x1000_0000;
const STRIDE: u32 = 1 << 20;
const RETRY: u32 = BASE + 8 * STRIDE;
pub(super) const PANEL: Rect = Rect::new(688.0, 117.0, 544.0, 693.0);
const VIEWPORT: Rect = Rect::new(688.0, 154.0, 544.0, 620.0);
const HEADING: f32 = 106.7;
const BEFORE: f32 = 34.0;
const CHOICE: f32 = 76.9;
const AFTER: f32 = 47.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Movies,
    Series,
    Episodes,
    Collections,
}

impl Mode {
    fn current(library: &Library, tab: Tab) -> Self {
        match tab {
            Tab::Episodes | Tab::Upcoming => Self::Episodes,
            Tab::Collections => Self::Collections,
            _ if library.series => Self::Series,
            _ => Self::Movies,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Group {
    General,
    Status,
    Features,
    Genres,
    Ratings,
    Tags,
    VideoTypes,
    Years,
}

impl Group {
    const ALL: [Self; 8] = [
        Self::General,
        Self::Status,
        Self::Features,
        Self::Genres,
        Self::Ratings,
        Self::Tags,
        Self::VideoTypes,
        Self::Years,
    ];

    fn bit(self) -> u8 {
        1 << self as u8
    }

    fn label(self) -> &'static str {
        match self {
            Self::General => msg::music_album_filters(),
            Self::Status => msg::jellyfin_library_filter_status(),
            Self::Features => msg::jellyfin_library_filter_features(),
            Self::Genres => msg::music_genres(),
            Self::Ratings => msg::music_album_filter_ratings(),
            Self::Tags => msg::music_album_filter_tags(),
            Self::VideoTypes => msg::jellyfin_library_filter_video_types(),
            Self::Years => msg::music_album_filter_years(),
        }
    }

    fn facet(self) -> Option<Facet> {
        match self {
            Self::Genres => Some(Facet::Genre),
            Self::Ratings => Some(Facet::Rating),
            Self::Tags => Some(Facet::Tag),
            Self::Years => Some(Facet::Year),
            _ => None,
        }
    }

    fn static_choices(self, mode: Mode) -> &'static [Filter] {
        match self {
            Self::General if mode == Mode::Episodes => &Filter::EPISODES,
            Self::General => &Filter::GENERAL,
            Self::Status if mode == Mode::Series => &Filter::STATUS,
            Self::Features if mode != Mode::Collections => &Filter::FEATURES,
            Self::VideoTypes if matches!(mode, Mode::Movies | Mode::Episodes) => &Filter::VIDEO,
            _ => &[],
        }
    }
}

#[derive(Default)]
pub(super) struct Panel {
    available: Option<(Facets, u64)>,
    receipt: Option<Receiver<Option<Facets>>>,
    failed: bool,
    expanded: u8,
}

impl Panel {
    pub fn needs_request(&self, library: &Library, tab: Tab) -> bool {
        Mode::current(library, tab) != Mode::Collections
            && self.available.is_none()
            && self.receipt.is_none()
    }

    pub fn requesting(&mut self, receipt: Receiver<Option<Facets>>) {
        self.failed = false;
        self.receipt = Some(receipt);
    }

    pub fn poll(&mut self, selected: &Facets) -> bool {
        let Some(receipt) = &self.receipt else {
            return false;
        };
        let result = match receipt.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => return false,
        };
        self.receipt = None;
        self.failed = result.is_none();
        self.available = result.map(|mut facets| {
            facets.include_selected(selected);
            let mut canon = Canon::new();
            facets.write(&mut canon);
            (facets, canon.finish())
        });
        true
    }

    pub fn toggle(&mut self, group: Group) {
        self.expanded ^= group.bit();
    }

    fn values<'a>(&'a self, selected: &'a Facets, facet: Facet) -> &'a [String] {
        self.available.as_ref().map_or_else(
            || selected.values(facet),
            |(facets, _)| facets.values(facet),
        )
    }

    pub fn write(&self, canon: &mut Canon) {
        canon.bool(self.available.is_some());
        if let Some((_, digest)) = self.available.as_ref() {
            canon.u64(*digest);
        }
        canon
            .bool(self.receipt.is_some())
            .bool(self.failed)
            .u8(self.expanded);
    }
}

pub(super) enum Action {
    Expand(Group),
    Flag(Filter),
    Facet(Facet, String),
    Retry,
}

#[derive(Clone, Copy)]
struct Section {
    group: Group,
    start: usize,
    top: f32,
    choices: usize,
}

impl Section {
    fn key(self, row: usize) -> u32 {
        BASE + self.group as u32 * STRIDE + row as u32
    }

    fn extent(self) -> f32 {
        HEADING
            + if self.choices > 0 {
                BEFORE + self.choices as f32 * CHOICE + AFTER
            } else {
                0.0
            }
    }

    fn rect(self, row: usize, scroll: f32) -> Rect {
        if row == 0 {
            Rect::new(742.0, VIEWPORT.y + self.top - scroll, 436.0, HEADING)
        } else {
            Rect::new(
                761.6,
                VIEWPORT.y + self.top + HEADING + BEFORE + (row - 1) as f32 * CHOICE - scroll,
                396.8,
                CHOICE,
            )
        }
    }
}

pub(super) struct View<'a> {
    entry: EntryId,
    panel: &'a Panel,
    selected: &'a Filters,
    mode: Mode,
}

impl<'a> View<'a> {
    pub fn new(
        entry: EntryId,
        panel: &'a Panel,
        selected: &'a Filters,
        library: &Library,
        tab: Tab,
    ) -> Self {
        Self {
            entry,
            panel,
            selected,
            mode: Mode::current(library, tab),
        }
    }

    fn key(&self, elem: u32) -> FocusKey<u32> {
        FocusKey {
            entry: self.entry,
            elem,
        }
    }

    pub fn first(&self) -> u32 {
        BASE
    }

    fn count(&self, group: Group) -> usize {
        if let Some(facet) = group.facet() {
            self.panel.values(&self.selected.facets, facet).len()
        } else {
            group.static_choices(self.mode).len()
        }
    }

    #[inline(never)]
    fn section_array(&self) -> [Option<Section>; 8] {
        let mut sections = [None; 8];
        let mut start = 0;
        let mut top = 0.0;
        for group in Group::ALL {
            let count = self.count(group);
            if count == 0 {
                continue;
            }
            let choices = if self.panel.expanded & group.bit() != 0 {
                count.min(STRIDE as usize - 1)
            } else {
                0
            };
            let section = Section {
                group,
                start,
                top,
                choices,
            };
            start += 1 + choices;
            top += section.extent();
            sections[group as usize] = Some(section);
        }
        sections
    }

    fn sections(&self) -> impl Iterator<Item = Section> {
        self.section_array().into_iter().flatten()
    }

    fn end(&self) -> (usize, f32) {
        let last = self.sections().last().expect("general filter section");
        (last.start + last.choices + 1, last.top + last.extent())
    }

    pub fn len(&self) -> usize {
        self.end().0 + usize::from(self.panel.failed)
    }

    fn locate(&self, elem: u32) -> Option<(Section, usize)> {
        let offset = elem.checked_sub(BASE)?;
        let (group, row) = (offset / STRIDE, (offset % STRIDE) as usize);
        let section = self
            .sections()
            .find(|section| section.group as u32 == group && row <= section.choices)?;
        Some((section, row))
    }

    fn retry_rect(&self, scroll: f32) -> Rect {
        Rect::new(742.0, VIEWPORT.y + self.end().1 - scroll, 436.0, CHOICE)
    }

    fn coordinates(&self, elem: u32, scroll: f32) -> Option<(usize, Rect)> {
        if elem == RETRY && self.panel.failed {
            return Some((self.end().0, self.retry_rect(scroll)));
        }
        let (section, row) = self.locate(elem)?;
        Some((section.start + row, section.rect(row, scroll)))
    }

    fn scroll(&self, elem: u32) -> f32 {
        self.coordinates(elem, 0.0).map_or(0.0, |(_, rect)| {
            (rect.y + rect.h - VIEWPORT.y - VIEWPORT.h).max(0.0)
        })
    }

    pub fn place(&self, elem: u32) -> Option<Placed> {
        let (index, rect) = self.coordinates(elem, self.scroll(elem))?;
        Some(Placed {
            rect,
            rest_rect: rect,
            clip: VIEWPORT,
            index: Some(index as u32),
        })
    }

    pub fn neighbour(&self, key: FocusKey<u32>, dir: Dir) -> Step<u32> {
        let Some((index, _)) = self.coordinates(key.elem, 0.0) else {
            return Step::Edge;
        };
        let next = match dir {
            Dir::Up if index > 0 => index - 1,
            Dir::Down if index + 1 < self.len() => index + 1,
            _ => return Step::Edge,
        };
        for section in self.sections() {
            if (section.start..=section.start + section.choices).contains(&next) {
                return Step::Move(self.key(section.key(next - section.start)));
            }
        }
        Step::Move(self.key(RETRY))
    }

    pub fn action(&self, elem: u32) -> Option<Action> {
        if elem == RETRY && self.panel.failed {
            return Some(Action::Retry);
        }
        let (section, row) = self.locate(elem)?;
        if row == 0 {
            return Some(Action::Expand(section.group));
        }
        if let Some(facet) = section.group.facet() {
            return self
                .panel
                .values(&self.selected.facets, facet)
                .get(row - 1)
                .cloned()
                .map(|value| Action::Facet(facet, value));
        }
        section
            .group
            .static_choices(self.mode)
            .get(row - 1)
            .copied()
            .map(Action::Flag)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row<H: AppLike>(
        &self,
        f: &mut DrawFrame<'_, '_, H>,
        painter: Painter,
        elem: u32,
        rect: Rect,
        label: &str,
        icon: Option<Icon>,
        checked: Option<bool>,
    ) {
        let key = self.key(elem);
        if let Some(checked) = checked {
            widgets::draw_tv_filter_checkbox(
                painter,
                f.measure,
                rect,
                label,
                f.focus.current == Some(key),
                checked,
            );
        } else {
            widgets::draw_tv_filter_row(
                painter,
                f.measure,
                rect,
                label,
                f.focus.current == Some(key),
                icon,
                None,
            );
        }
        f.stop(
            painter,
            Stop {
                key,
                rect,
                rest_rect: rect,
                clip: VIEWPORT,
                hover: Hover::Focus,
                activate: Activate::Direct,
            },
        );
    }

    pub fn draw<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, painter: Painter) {
        painter.rrect(PANEL, 4.0, 4.0, theme::JELLYFIN_ACTION_BACKGROUND);
        let _scope = f.clip(painter, PANEL);
        let p = painter.clipped(PANEL);
        let scroll = f
            .focus
            .current
            .filter(|key| key.entry == self.entry)
            .map_or(0.0, |key| self.scroll(key.elem));
        for section in self.sections() {
            let rect = section.rect(0, scroll);
            let ground = Rect::new(rect.x, rect.y + 8.0, rect.w, section.extent() - 13.0);
            if ground.intersect(VIEWPORT).h > 0.0 {
                p.rrect(ground, 4.0, 4.0, theme::JELLYFIN_HEADER);
            }
            if rect.intersect(VIEWPORT).h > 0.0 {
                let key = self.key(section.key(0));
                widgets::draw_tv_filter_heading(
                    p,
                    f.measure,
                    rect,
                    section.group.label(),
                    f.focus.current == Some(key),
                    self.panel.expanded & section.group.bit() != 0,
                );
                f.stop(
                    p,
                    Stop {
                        key,
                        rect,
                        rest_rect: rect,
                        clip: VIEWPORT,
                        hover: Hover::Focus,
                        activate: Activate::Direct,
                    },
                );
            }
            let choice_top = section.top + HEADING + BEFORE;
            let first = ((scroll - choice_top) / CHOICE).floor().max(0.0) as usize;
            let last = (((scroll + VIEWPORT.h - choice_top) / CHOICE)
                .ceil()
                .max(0.0) as usize)
                .min(section.choices);
            for index in first..last {
                let (label, checked) = if let Some(facet) = section.group.facet() {
                    let label = &self.panel.values(&self.selected.facets, facet)[index];
                    (label.as_str(), self.selected.facets.contains(facet, label))
                } else {
                    let flag = section.group.static_choices(self.mode)[index];
                    (flag.label(), self.selected.contains(flag))
                };
                self.draw_row(
                    f,
                    p,
                    section.key(index + 1),
                    section.rect(index + 1, scroll),
                    label,
                    None,
                    Some(checked),
                );
            }
        }
        if self.panel.failed {
            let rect = self.retry_rect(scroll);
            self.draw_row(f, p, RETRY, rect, msg::music_retry(), None, None);
        } else if self.panel.receipt.is_some() {
            let rect = self.retry_rect(scroll);
            let text = f.measure.fit_line(
                msg::music_loading(),
                rect.w - 24.0,
                theme::size::LABEL,
                false,
            );
            Label::new(
                text.as_ptr(),
                theme::size::LABEL,
                theme::JELLYFIN_CARD_TITLE,
            )
            .draw(p, rect.inset(12.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanding_native_filter_groups_preserves_stable_focus_and_scrolls_choices() {
        let library = Library {
            sid: crate::catalog::ServerId::from_raw(0),
            section: 1,
            binding: (1, 1),
            name: "Fixture".into(),
            series: false,
        };
        let selected = Filters::default();
        let mut panel = Panel::default();
        let (sender, receiver) = std::sync::mpsc::channel();
        panel.requesting(receiver);
        let mut available = Facets::default();
        for index in 0..20 {
            available.toggle(Facet::Genre, &format!("Genre {index:02}"));
        }
        sender.send(Some(available)).unwrap();
        assert!(panel.poll(&selected.facets));
        panel.toggle(Group::General);
        panel.toggle(Group::Genres);
        let view = View::new(EntryId(1), &panel, &selected, &library, Tab::Items);
        assert!(matches!(
            view.action(BASE + 1),
            Some(Action::Flag(Filter::Played))
        ));
        let genre = BASE + Group::Genres as u32 * STRIDE;
        assert!(
            matches!(view.action(genre + 20), Some(Action::Facet(Facet::Genre, ref value)) if value == "Genre 19")
        );
        let last = view.place(genre + 20).unwrap();
        assert!((last.rect.y + last.rect.h - VIEWPORT.y - VIEWPORT.h).abs() < 0.1);
    }
}
