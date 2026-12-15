//! Shared navigation destinations in a modal sidebar.

use std::borrow::Cow;
use std::convert::Infallible;

use crate::screens::registry::{AppArg, AppFx, AppLike, HomeTab, LoopReq};
use crate::ui::form::{Form, FormId, FormSection, FormTable, RowKey, RowKind};
use crate::ui::frame::Budget;
use crate::ui::screen::{
    Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable, GroupKind, GroupSpec,
    Hover, Placed, RenderStrategy, Screen, ScreenEvent, Scrim, Seat, Step, Stop,
};
use crate::ui::table::{Row, Section};
use crate::ui::{theme, Rect};
use nj_machine::machine::{
    Canon, Cx, Edge, Effects, EntryId, FocusKey, Fx, GroupId, Handled, InputKind, Key,
    LogicalState, Machine, Measure, NavOp,
};

pub(crate) const SHAPE: &str = "NavigationSidebar{selected:u32,table:TableViewMotion}";

impl FormId for HomeTab {
    fn key(&self) -> RowKey {
        RowKey(self.ordinal() + 1)
    }
}

pub(crate) struct NavigationSidebar {
    entry: EntryId,
    form: FormTable<HomeTab, HomeTab, Infallible>,
}

impl NavigationSidebar {
    pub(crate) fn new(entry: EntryId, tabs: &[HomeTab], selected: HomeTab) -> Self {
        let section = tabs.iter().fold(
            FormSection::from_head(Section::new(HomeTab::Sidebar.label())),
            |section, &tab| section.item(tab, RowKind::Button, tab, Row::new(tab.label())),
        );
        let mut form = FormTable::new(crate::screens::registry::BAND);
        form.table.compact = true;
        form.set_or_open(Form::new().section(section), Some(&selected));
        Self { entry, form }
    }

    fn frame(&self, measure: &dyn Measure) -> Rect {
        Rect::new(
            crate::ui::consts::MARGIN_X,
            crate::ui::widgets::TOP_BAR_BOTTOM + theme::space::MD,
            self.form.table.menu_panel_width(measure),
            self.form.table.measured_height(),
        )
    }

    fn key(&self, elem: u32) -> FocusKey<u32> {
        FocusKey {
            entry: self.entry,
            elem,
        }
    }

    fn activate<H: AppLike<Arg = AppArg>>(&self, elem: u32, fx: &mut Effects<'_, H>) {
        let Some(tab) = self
            .form
            .index_of_key(RowKey(elem))
            .and_then(|i| self.form.id_at(i))
        else {
            return;
        };
        fx.push(Fx::Nav(NavOp::Dismiss(self.entry)));
        fx.push(Fx::App(AppFx::Loop(LoopReq::SidebarTab(*tab))));
    }
}

impl<H: AppLike<Arg = AppArg>> Machine<H> for NavigationSidebar {
    type Ev = ScreenEvent<H>;

    fn step(&mut self, ev: &Self::Ev, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) -> Handled {
        match ev {
            ScreenEvent::FocusMoved { to, .. } => {
                if let Some(row) = self.form.index_of_key(RowKey(to.elem)) {
                    self.form.table.sel = row as i32;
                }
            }
            ScreenEvent::Tick(tick) => self.form.table.update(tick.dt(), self.frame(cx.measure).h),
            ScreenEvent::Activate(elem) => self.activate(*elem, fx),
            ScreenEvent::PressCommit(_) => {
                if let Some(key) = cx.focus.current.filter(|key| key.entry == self.entry) {
                    self.activate(key.elem, fx);
                }
            }
            ScreenEvent::Input(input)
                if matches!(
                    input.kind,
                    InputKind::Key {
                        key: Key::Back,
                        edge: Edge::Down,
                        ..
                    }
                ) =>
            {
                fx.push(Fx::Nav(NavOp::Dismiss(self.entry)));
                return Handled::Yes;
            }
            _ => {}
        }
        Handled::No
    }
}

impl<H: AppLike<Arg = AppArg>> Focusable<H> for NavigationSidebar {
    fn groups(&self, cx: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        out.push(GroupSpec {
            id: GroupId(0),
            kind: GroupKind::Column,
            seat: Seat::Remembered,
            reachable: AxisMask::BOTH,
            edge: [EdgeRule::Stop; 4],
            extent: self.frame(cx.measure),
            len: self.form.focusable_len(),
            elem: ElemKind::Bare,
        });
    }

    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        self.form.index_of_key(RowKey(*elem)).map(|_| GroupId(0))
    }

    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        let delta = match dir {
            Dir::Up => -1,
            Dir::Down => 1,
            _ => return Step::Edge,
        };
        self.form
            .step_key(RowKey(key.elem), delta)
            .map_or(Step::Edge, |next| Step::Move(self.key(next.0)))
    }

    fn place(&self, elem: &u32, cx: &Cx<'_, H>, _: At) -> Option<Placed> {
        let row = self.form.index_of_key(RowKey(*elem))?;
        let frame = self.frame(cx.measure);
        let rect = self.form.table.row_frame(frame, row as i32)?;
        Some(Placed {
            rect,
            rest_rect: rect,
            clip: frame,
            index: Some(row as u32),
        })
    }

    fn reconcile(&self, want: FocusKey<u32>, _: &Cx<'_, H>) -> FocusKey<u32> {
        if self.form.index_of_key(RowKey(want.elem)).is_some() {
            want
        } else {
            self.key(HomeTab::Home.key().0)
        }
    }

    fn seat(&self, _: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(
            self.form
                .selected_key()
                .map_or(HomeTab::Home.key().0, |key| key.0),
        )
    }
}

impl<H: AppLike<Arg = AppArg>> Screen<H> for NavigationSidebar {
    fn name(&self) -> &'static str {
        "sidebar"
    }
    fn state(&self) -> &dyn LogicalState {
        self
    }
    fn crumb(&self, _: &Cx<'_, H>) -> Option<Cow<'_, str>> {
        None
    }
    fn scrim(&self) -> Scrim {
        Scrim::dim(theme::underlay::DIM_SHEET)
    }
    fn prepare(&mut self, _: &mut Budget, _: &Cx<'_, H>) {}
    fn render(&self) -> RenderStrategy {
        RenderStrategy::Page
    }

    fn draw(&mut self, frame: &mut DrawFrame<'_, '_, H>) {
        let painter = frame.painter.alpha(frame.page_alpha);
        let rect = self.frame(frame.measure);
        crate::ui::widgets::panel_ground(painter, rect, theme::ALERT_PANEL_RAD, frame.underlay);
        self.form
            .table
            .draw_with_focus(painter, rect, frame.measure, theme::TAB_TRACK_FOCUS);
        for row in 0..self.form.table.n_rows() as usize {
            let Some(RowKey(elem)) = self.form.key_at(row) else {
                continue;
            };
            let Some(placed) = self.place(&elem, frame.cx, At::Drawn) else {
                continue;
            };
            frame.stop(
                painter,
                Stop {
                    key: self.key(elem),
                    rect: placed.rect,
                    rest_rect: placed.rest_rect,
                    clip: placed.clip,
                    hover: Hover::Focus,
                    activate: Activate::Immediate,
                },
            );
        }
    }
}

impl LogicalState for NavigationSidebar {
    fn write(&self, canon: &mut Canon) {
        canon.u32(self.form.selected_key().map_or(0, |key| key.0));
        self.form.table.write_motion(canon);
    }

    fn probe(&self, output: &mut String) {
        output.push_str("sidebar");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_opens_on_the_current_destination_or_home() {
        let tabs = [HomeTab::Home, HomeTab::Shows, HomeTab::Search];
        let current = NavigationSidebar::new(EntryId(1), &tabs, HomeTab::Shows);
        assert_eq!(current.form.selected_id(), Some(&HomeTab::Shows));
        let unavailable = NavigationSidebar::new(EntryId(1), &tabs, HomeTab::LiveTv);
        assert_eq!(unavailable.form.selected_id(), Some(&HomeTab::Home));
    }

    #[test]
    fn all_sidebar_destinations_fit_in_every_shipped_language() {
        use nj_platform::i18n::{language_on_this_thread_for_test, SHIPPED};
        let tabs = [
            HomeTab::Home,
            HomeTab::Movies,
            HomeTab::Shows,
            HomeTab::Others,
            HomeTab::LiveTv,
            HomeTab::Playlists,
            HomeTab::Music,
            HomeTab::Search,
        ];
        for language in SHIPPED {
            let _guard = language_on_this_thread_for_test(language);
            let sidebar = NavigationSidebar::new(EntryId(1), &tabs, HomeTab::Home);
            let table = &sidebar.form.table;
            assert!(
                table.app_fit_failures_hugged(language.tag()).is_empty(),
                "{}",
                language.tag()
            );
            let frame = sidebar.frame(&nj_base::fontcov::advances::ShippedMeasure);
            assert!(frame.y + frame.h <= crate::ui::consts::SCR_H - crate::ui::consts::MARGIN_Y);
        }
    }
}
