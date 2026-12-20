//! Category order and focus geometry for the native Jellyfin music library.

use super::{category_title, AppLike, Category};
use crate::ui::screen::{Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable,
    GroupKind, GroupSpec, Hover, Placed, Seat, Step, Stop};
use crate::ui::{icons::{self, Icon}, theme, widgets::{TvLibraryChrome, TvLibraryTabs}, Painter, Rect};
use nj_machine::machine::{Cx, EntryId, FocusKey, GroupId};

pub(super) const GROUP: GroupId = GroupId(1);
pub(super) const NAV: GroupId = GroupId(2);
pub(super) const PROFILE: GroupId = GroupId(6);
const BASE: u32 = super::BAND - 32;
pub(super) const BACK: u32 = BASE - 2;
pub(super) const HOME: u32 = BASE - 1;
pub(super) const ACCOUNT: u32 = BASE - 3;
pub(super) const SEARCH: u32 = BASE - 4;
pub(super) const SYNCPLAY: u32 = BASE - 5;
const GROUP_FRAME: Rect = Rect::new(1492.0,22.0,75.0,75.0);
const NAV_BUTTONS: [(u32, Icon, Rect); 2] = [
    (BACK, Icon::ChevronLeft, Rect::new(31.0, 21.0, 72.0, 76.0)),
    (HOME, Icon::Home, Rect::new(122.0, 21.0, 72.0, 76.0)),
];
const FRAME: Rect = Rect::new(0.0, 0.0, Rect::FULL.w, 117.0);
const ORDER: [Category; 7] = [Category::Albums, Category::Suggestions, Category::AlbumArtists, Category::Artists,
    Category::Playlists, Category::Tracks, Category::Genres];

pub(super) struct MusicTabs {
    pub entry: EntryId,
    pub active: Category,
    pub group_access: bool,
    pub group_member: bool,
}

impl MusicTabs {
    fn index(elem: u32) -> Option<usize> {
        let index = elem.checked_sub(BASE)? as usize;
        (index < ORDER.len()).then_some(index)
    }

    pub(super) fn category(elem: u32) -> Option<Category> {
        Self::index(elem).map(|index| ORDER[index])
    }

    pub(super) fn contains(elem: u32) -> bool {
        matches!(elem, BACK | HOME | SEARCH | ACCOUNT | SYNCPLAY) || Self::index(elem).is_some()
    }

    fn nav_rect(elem: u32) -> Option<Rect> {
        NAV_BUTTONS.iter().find(|&&(key, _, _)| key == elem).map(|&(_, _, rect)| rect)
    }

    pub(super) fn active_key(&self) -> FocusKey<u32> {
        self.key(ORDER.iter().position(|&category| self.active == category).expect("music category tab"))
    }

    fn key(&self, index: usize) -> FocusKey<u32> {
        FocusKey { entry: self.entry, elem: BASE + index as u32 }
    }

    pub(super) fn draw<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, painter: Painter, title: &str, chrome: Option<TvLibraryChrome<'_>>) {
        let focus = f.focus.current.filter(|focus| focus.entry == self.entry).map(|focus| focus.elem);
        let labels = ORDER.map(category_title);
        let selected = (self.active_key().elem - BASE) as usize;
        let frames = TvLibraryTabs::tab_frames(labels, selected, focus.and_then(Self::index), f.measure);
        let tabs = std::array::from_fn::<_, { ORDER.len() }, _>(|index| (labels[index], frames[index]));
        TvLibraryTabs { frame: FRAME, title, tabs: &tabs, selected,
            focused: focus.and_then(Self::index) }.draw(painter, f.measure);
        LIBRARY_HEADER.draw(f, painter, self.entry, focus, chrome);
        if self.group_access {
            let ink = if self.group_member || focus == Some(SYNCPLAY) { theme::JELLYFIN_HEADER_ACTIVE } else { theme::JELLYFIN_CARD_TITLE };
            icons::draw(painter, Icon::SyncPlayGroup, Rect::new(GROUP_FRAME.cx()-23.0,GROUP_FRAME.cy()-23.0,46.0,46.0),ink);
            f.stop(painter,Stop { key: FocusKey{entry:self.entry,elem:SYNCPLAY}, rect:GROUP_FRAME,rest_rect:GROUP_FRAME,clip:FRAME,hover:Hover::Focus,activate:Activate::Direct });
        }
        for (index, rect) in frames.into_iter().enumerate() {
            f.stop(painter, Stop { key: self.key(index), rect, rest_rect: rect, clip: TvLibraryTabs::VIEWPORT,
                hover: Hover::Focus, activate: Activate::Direct });
        }
    }
}

pub(super) struct MusicHeader {
    pub frame: Rect,
    pub controls: [Rect; 4],
    pub clock: Rect,
    pub icon_size: f32,
    pub clock_size: i32,
}

const LIBRARY_HEADER: MusicHeader = MusicHeader {
    frame: FRAME,
    controls: [NAV_BUTTONS[0].2, NAV_BUTTONS[1].2, TvLibraryChrome::SEARCH_FRAME, TvLibraryChrome::ACCOUNT_FRAME],
    clock: TvLibraryChrome::CLOCK_FRAME,
    icon_size: 38.0,
    clock_size: theme::size::LABEL,
};

pub(super) const HEADER_KEYS: [u32; 4] = [BACK, HOME, SEARCH, ACCOUNT];

impl MusicHeader {
    pub fn draw<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, painter: Painter,
        entry: EntryId, focus: Option<u32>, chrome: Option<TvLibraryChrome<'_>>) {
        let size = self.icon_size;
        for (index, icon) in [Icon::BackArrow, Icon::Home].into_iter().enumerate() {
            let rect = self.controls[index];
            let ink = if focus == Some(HEADER_KEYS[index]) { theme::JELLYFIN_HEADER_ACTIVE }
                else { theme::JELLYFIN_CARD_TITLE };
            icons::draw(painter, icon, Rect::new(rect.cx() - size / 2.0, rect.cy() - size / 2.0, size, size), ink);
        }
        TvLibraryChrome::draw(chrome, painter, [self.controls[2], self.controls[3], self.clock],
            [focus == Some(SEARCH), focus == Some(ACCOUNT)], size, self.clock_size);
        for (elem, rect) in HEADER_KEYS.into_iter().zip(self.controls) {
            f.stop(painter, Stop { key: FocusKey { entry, elem }, rect, rest_rect: rect,
                clip: self.frame, hover: Hover::Focus, activate: Activate::Direct });
        }
    }
}

impl<H: AppLike> Focusable<H> for MusicTabs {
    fn groups(&self, _: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        out.push(GroupSpec { id: GROUP, kind: GroupKind::Row { wrap: false }, seat: Seat::Remembered,
            reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4], extent: FRAME,
            len: ORDER.len(), elem: ElemKind::Bare });
        out.push(GroupSpec { id: NAV, kind: GroupKind::Row { wrap: false }, seat: Seat::Remembered,
            reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4],
            extent: NAV_BUTTONS[0].2.union(NAV_BUTTONS[1].2), len: NAV_BUTTONS.len(), elem: ElemKind::Bare });
        out.push(GroupSpec { id: PROFILE, kind: GroupKind::Row { wrap: false }, seat: Seat::First,
            reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4],
            extent: if self.group_access { GROUP_FRAME.union(TvLibraryChrome::ACCOUNT_FRAME) } else { TvLibraryChrome::SEARCH_FRAME.union(TvLibraryChrome::ACCOUNT_FRAME) },
            len: if self.group_access {3} else {2}, elem: ElemKind::Bare });
    }

    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        if matches!(*elem, SEARCH | ACCOUNT) || *elem==SYNCPLAY && self.group_access { Some(PROFILE) }
        else if Self::nav_rect(*elem).is_some() { Some(NAV) }
        else { Self::index(*elem).map(|_| GROUP) }
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        match (key.elem, dir) {
            (BACK, Dir::Right) => return Step::Move(FocusKey { entry: self.entry, elem: HOME }),
            (HOME, Dir::Left) => return Step::Move(FocusKey { entry: self.entry, elem: BACK }),
            (SYNCPLAY, Dir::Right) if self.group_access => return Step::Move(FocusKey{entry:self.entry,elem:SEARCH}),
            (SEARCH, Dir::Left) if self.group_access => return Step::Move(FocusKey{entry:self.entry,elem:SYNCPLAY}),
            (SEARCH, Dir::Right) => return Step::Move(FocusKey { entry: self.entry, elem: ACCOUNT }),
            (ACCOUNT, Dir::Left) => return Step::Move(FocusKey { entry: self.entry, elem: SEARCH }),
            _ => {}
        }
        let Some(index) = Self::index(key.elem) else { return Step::Edge; };
        match dir {
            Dir::Left if index > 0 => Step::Move(self.key(index - 1)),
            Dir::Right if index + 1 < ORDER.len() => Step::Move(self.key(index + 1)),
            _ => Step::Edge,
        }
    }

    fn place(&self, elem: &u32, cx: &Cx<'_, H>, _: At) -> Option<Placed> {
        let index = Self::index(*elem);
        let rect = match index {
            Some(index) => {
                let selected = (self.active_key().elem - BASE) as usize;
                let focused = cx.focus.current.filter(|focus| focus.entry == self.entry).and_then(|focus| Self::index(focus.elem));
                TvLibraryTabs::tab_frames(ORDER.map(category_title), selected, focused, cx.measure)[index]
            },
            None if *elem == SYNCPLAY && self.group_access => GROUP_FRAME,
            None if *elem == SEARCH => TvLibraryChrome::SEARCH_FRAME,
            None if *elem == ACCOUNT => TvLibraryChrome::ACCOUNT_FRAME,
            None => Self::nav_rect(*elem)?,
        };
        Some(Placed { rect, rest_rect: rect, clip: if index.is_some() { TvLibraryTabs::VIEWPORT } else { FRAME }, index: index.map(|index| index as u32) })
    }

    fn reconcile(&self, want: FocusKey<u32>, _: &Cx<'_, H>) -> FocusKey<u32> {
        if Self::contains(want.elem) && (want.elem!=SYNCPLAY || self.group_access) { want } else { self.active_key() }
    }

    fn seat(&self, group: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        match group {
            NAV => FocusKey { entry: self.entry, elem: HOME },
            PROFILE => FocusKey { entry: self.entry, elem: if self.group_access {SYNCPLAY} else {SEARCH} },
            _ => self.active_key(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nj_platform::i18n::{language_on_this_thread_for_test, SHIPPED};

    #[test]
    fn labels_fit_every_shipped_language_and_each_key_maps_to_its_category() {
        use nj_machine::machine::Measure;
        for language in SHIPPED {
            let _guard = language_on_this_thread_for_test(language);
            let measure = nj_base::fontcov::advances::ShippedMeasure;
            let labels = ORDER.map(category_title);
            for selected in 0..ORDER.len() {
                for focused in 0..ORDER.len() {
                    let frames = TvLibraryTabs::tab_frames(labels, selected, Some(focused), &measure);
                    let frame = frames[focused];
                    assert!(frame.x >= TvLibraryTabs::VIEWPORT.x - 0.01 && frame.x + frame.w <= TvLibraryTabs::VIEWPORT.x + TvLibraryTabs::VIEWPORT.w + 0.01,
                        "{}: focused tab {} is clipped", language.tag(), labels[focused]);
                    for (index, category) in ORDER.into_iter().enumerate() {
                        let size = if index == selected { theme::size::HEADLINE } else { theme::size::LABEL };
                        assert!(measure.width_str(labels[index], size, true) < frames[index].w);
                        assert_eq!(MusicTabs::category(BASE + index as u32), Some(category));
                    }
                }
            }
        }
        assert_eq!(MusicTabs::category(BASE - 1), None);
        assert_eq!(MusicTabs::category(BASE + ORDER.len() as u32), None);
    }
}
