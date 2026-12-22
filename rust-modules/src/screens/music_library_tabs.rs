//! Category order and focus geometry for the native Jellyfin music library.

use super::{category_title, AppLike, Category};
use crate::ui::screen::{Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable,
    GroupKind, GroupSpec, Hover, Placed, Seat, Step, Stop};
use crate::ui::{icons::{self, Icon}, theme, widgets::{self, TvLibraryChrome, TvTabLayout, TV_LIBRARY_TAB_VIEWPORT}, Painter, Rect};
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
pub(super) const PLAYER: u32 = BASE - 6;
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
    pub player_available: bool,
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
        matches!(elem, BACK | HOME | SEARCH | ACCOUNT | SYNCPLAY | PLAYER) || Self::index(elem).is_some()
    }

    fn actions(&self) -> HeaderActions {
        HeaderActions { group_access: self.group_access, group_member: self.group_member, player_available: self.player_available }
    }

    fn viewport(&self) -> Rect {
        let base = TV_LIBRARY_TAB_VIEWPORT;
        let slots = u32::from(self.group_access) + u32::from(self.player_available);
        let end = TvLibraryChrome::auxiliary_frame(TvLibraryChrome::SEARCH_FRAME, slots).x - theme::space::XS;
        Rect::new(base.x, base.y, end - base.x, base.h)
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
        let viewport = self.viewport();
        let layout = TvTabLayout::new(&labels, selected, focus.and_then(Self::index), f.measure, viewport);
        widgets::draw_tv_page_header(painter, f.measure, FRAME, title,
            Rect::new(219.0, FRAME.y, viewport.x - 219.0, FRAME.h), theme::size::HEADLINE);
        layout.draw(painter, f.measure, &labels, selected, focus.and_then(Self::index));
        LIBRARY_HEADER.draw(f, painter, self.entry, focus, chrome);
        self.actions().draw(f, painter, self.entry, focus, FRAME, TvLibraryChrome::SEARCH_FRAME);
        for index in 0..ORDER.len() {
            if let Some((rect, hover)) = layout.hit(index) {
                f.stop(painter, Stop { key: self.key(index), rect, rest_rect: rect, clip: viewport,
                    hover, activate: Activate::Direct });
            }
        }
    }
}

/// Stock right-hand header actions. The Player icon occupies the slot immediately before
/// Search; SyncPlay shifts left by one 90.7px pitch while the original music queue is active.
#[derive(Clone, Copy)]
pub(super) struct HeaderActions {
    pub group_access: bool,
    pub group_member: bool,
    pub player_available: bool,
}

impl HeaderActions {
    pub fn keys(self) -> impl Iterator<Item = u32> {
        [self.group_access.then_some(SYNCPLAY), self.player_available.then_some(PLAYER),
            Some(SEARCH), Some(ACCOUNT)].into_iter().flatten()
    }

    pub fn rect(self, elem: u32, search: Rect, account: Rect) -> Option<Rect> {
        let slots = match elem {
            SYNCPLAY if self.group_access => if self.player_available { 2 } else { 1 },
            PLAYER if self.player_available => 1,
            SEARCH => return Some(search),
            ACCOUNT => return Some(account),
            _ => return None,
        };
        Some(TvLibraryChrome::auxiliary_frame(search, slots))
    }

    pub fn draw<H: AppLike>(self, f: &mut DrawFrame<'_, '_, H>, painter: Painter, entry: EntryId,
        focus: Option<u32>, frame: Rect, search: Rect) {
        for elem in [SYNCPLAY, PLAYER] {
            let Some(rect) = self.rect(elem, search, search) else { continue; };
            let focused = focus == Some(elem);
            if elem == PLAYER {
                TvLibraryChrome::draw_audio_player(painter, rect, focused);
            } else {
                let size = 46.0;
                let ink = if focused || self.group_member { theme::stock_accent() }
                    else { theme::stock_header_ink() };
                icons::draw(painter, Icon::SyncPlayGroup, Rect::new(rect.cx()-size*0.5, rect.cy()-size*0.5, size, size), ink);
            }
            f.stop(painter, Stop { key: FocusKey{entry,elem}, rect, rest_rect:rect, clip:frame,
                hover:Hover::Focus, activate:Activate::Direct });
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
            let ink = if focus == Some(HEADER_KEYS[index]) { theme::stock_accent() }
                else { theme::stock_header_ink() };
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
        let actions = self.actions();
        let first = actions.keys().next().unwrap_or(SEARCH);
        let extent = actions.rect(first, TvLibraryChrome::SEARCH_FRAME, TvLibraryChrome::ACCOUNT_FRAME).unwrap_or(TvLibraryChrome::SEARCH_FRAME);
        out.push(GroupSpec { id: PROFILE, kind: GroupKind::Row { wrap: false }, seat: Seat::First,
            reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4], extent: extent.union(TvLibraryChrome::ACCOUNT_FRAME),
            len: actions.keys().count(), elem: ElemKind::Bare });
    }

    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        if self.actions().keys().any(|key| key == *elem) { Some(PROFILE) }
        else if Self::nav_rect(*elem).is_some() { Some(NAV) }
        else { Self::index(*elem).map(|_| GROUP) }
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        match (key.elem, dir) {
            (BACK, Dir::Right) => return Step::Move(FocusKey { entry: self.entry, elem: HOME }),
            (HOME, Dir::Left) => return Step::Move(FocusKey { entry: self.entry, elem: BACK }),

            _ => {}
        }
        let actions = self.actions();
        if let Some(index) = actions.keys().position(|elem| elem == key.elem) {
            let next = match dir {
                Dir::Left => index.checked_sub(1).and_then(|i| actions.keys().nth(i)),
                Dir::Right => actions.keys().nth(index + 1),
                _ => None,
            };
            return next.map_or(Step::Edge, |elem| Step::Move(FocusKey { entry: self.entry, elem }));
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
                TvTabLayout::new(&ORDER.map(category_title), selected, focused, cx.measure, self.viewport()).frame(index)?
            },
            None => self.actions().rect(*elem, TvLibraryChrome::SEARCH_FRAME, TvLibraryChrome::ACCOUNT_FRAME).or_else(|| Self::nav_rect(*elem))?,
        };
        Some(Placed { rect, rest_rect: rect, clip: if index.is_some() { self.viewport() } else { FRAME }, index: index.map(|index| index as u32) })
    }

    fn reconcile(&self, want: FocusKey<u32>, _: &Cx<'_, H>) -> FocusKey<u32> {
        if Self::index(want.elem).is_some() || Self::nav_rect(want.elem).is_some() || self.actions().keys().any(|key| key == want.elem) { want } else { self.active_key() }
    }

    fn seat(&self, group: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        match group {
            NAV => FocusKey { entry: self.entry, elem: HOME },
            PROFILE => FocusKey { entry: self.entry, elem: self.actions().keys().next().unwrap_or(SEARCH) },
            _ => self.active_key(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nj_platform::i18n::{language_on_this_thread_for_test, SHIPPED};

    #[test]
    fn active_player_header_reserves_the_stock_slot_before_search() {
        let actions = HeaderActions { group_access: true, group_member: false, player_available: true };
        assert_eq!(actions.keys().collect::<Vec<_>>(), vec![SYNCPLAY, PLAYER, SEARCH, ACCOUNT]);
        let search = TvLibraryChrome::SEARCH_FRAME;
        let account = TvLibraryChrome::ACCOUNT_FRAME;
        let player = actions.rect(PLAYER, search, account).unwrap();
        let group = actions.rect(SYNCPLAY, search, account).unwrap();
        assert!((search.x - player.x - 90.7).abs() < 0.01);
        assert!((player.x - group.x - 90.7).abs() < 0.01);
        let tabs = MusicTabs { entry: EntryId(1), active: Category::Albums, group_access: true,
            group_member: false, player_available: true };
        assert!(tabs.viewport().x + tabs.viewport().w < group.x);
        let idle = HeaderActions { player_available: false, ..actions };
        assert_eq!(idle.keys().collect::<Vec<_>>(), vec![SYNCPLAY, SEARCH, ACCOUNT]);
        assert!(idle.rect(PLAYER, search, account).is_none());
    }

    #[test]
    fn labels_fit_every_shipped_language_and_each_key_maps_to_its_category() {
        use nj_machine::machine::Measure;
        for language in SHIPPED {
            let _guard = language_on_this_thread_for_test(language);
            let measure = nj_base::fontcov::advances::ShippedMeasure;
            let labels = ORDER.map(category_title);
            for selected in 0..ORDER.len() {
                for focused in 0..ORDER.len() {
                    for (group_access, player_available) in [(false, false), (true, false), (false, true), (true, true)] {
                        let tabs = MusicTabs { entry: EntryId(1), active: ORDER[selected], group_access,
                            group_member: false, player_available };
                        let viewport = tabs.viewport();
                        let layout = TvTabLayout::new(&labels, selected, Some(focused), &measure, viewport);
                        let (frame, hover) = layout.hit(focused).expect("focused category is reachable");
                        assert_eq!(hover, Hover::Focus);
                        assert!(frame.x >= viewport.x - 0.01 && frame.x + frame.w <= viewport.x + viewport.w + 0.01,
                            "{}: focused tab {} is clipped", language.tag(), labels[focused]);
                        assert!(measure.width_str(labels[focused], theme::size::HEADLINE, true) < frame.w);
                        for (index, category) in ORDER.into_iter().enumerate() {
                            if let Some((frame, Hover::Focus)) = layout.hit(index) {
                                assert!(frame.x >= viewport.x - 0.01 && frame.x + frame.w <= viewport.x + viewport.w + 0.01);
                                assert!(measure.width_str(labels[index], theme::size::LABEL, true) < frame.w);
                            }
                            assert_eq!(MusicTabs::category(BASE + index as u32), Some(category));
                        }
                    }
                }
            }
        }
        assert_eq!(MusicTabs::category(BASE - 1), None);
        assert_eq!(MusicTabs::category(BASE + ORDER.len() as u32), None);
    }
}
