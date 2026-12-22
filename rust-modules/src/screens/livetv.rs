//! Live TV for the signed-in Jellyfin server, with native Programs, Guide and Channels tabs.
//!
//! Programs displays the six stock recommendation and category shelves. Channels displays
//! station cards with their logos and current programmes. The Guide displays a time axis
//! with programme cells and a readout of the selected programme.
//!
//! Selecting a programme or channel opens its detail. Playback requires an explicit Play
//! action. Programme details expose recording and cancellation according to the signed
//! account's Live TV management permission and the server's timer state.
//!
//! In the guide, Left and Right walk a channel's programmes, and the window follows in half-hour steps once the
//! selection starts more than an hour past its left edge. Up and Down change channel and land on
//! the programme airing at the selection's time, as a printed guide is read down a column.
//!
//! The guide is read on mount and again once it is [`REFRESH_MS`] old (programmes change on the
//! half hour). Programme times arrive relative to the moment the guide was read
//! ([`crate::jf::livetv::Programme`]); the screen keeps the tick it landed on to age them, and the
//! wall-clock moment of the read only to label the axis on the TV's own clock.
//!
//! A cell is keyed by its channel and the MINUTE its programme starts, not by its position in the
//! list, so a refresh that drops the programmes that have ended keeps the selection where it was.
use std::borrow::Cow;
use std::collections::BTreeMap;
mod programs;
mod dvr;
mod channel_filter;
mod dvr_browser;
mod guide_dates;
mod program_options;
mod channel_schedule;
mod guide_settings;

use std::sync::mpsc::{self, Receiver, TryRecvError};

use crate::catalog::ServerId;
use crate::catalog_fetch::PmsMovie;
use crate::jf::livetv::{Channel, Error, Guide, Programme};
use crate::appkit::channel_entry::{self, NumberEntry};
use crate::screens::registry::{AppFx, AppLike, ContentReq, HomeTab, MetadataLike, PlayIntent, SyncPlayLike};
use crate::ui::consts::{MARGIN_X, SCR_H, SCR_W};
use crate::ui::frame::Budget;
use crate::ui::label::{HAlign, Label};
use crate::ui::poster_grid::STYLE;
use crate::ui::route_screen::RouteGround;
use crate::ui::screen::{Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Focusable, GroupKind,
    GroupSpec, Hover, Link, Placed, RenderStrategy, Screen, ScreenEvent, Seat, Step, Stop};
use crate::ui::text_view::TextView;
use crate::ui::theme::{self, size, space};
use crate::ui::icons::{self, Icon};
use crate::ui::widgets::{self, Art, Button};
use crate::ui::{Env, Painter, Rect, View};
use nj_machine::machine::{Canon, Cx, Edge, Effects, EntryId, FocusKey, FocusRead, Fx, GroupId, Handled,
    InputKind, InstanceId, Key, LogicalState, Machine, Measure};
use nj_machine::present::{PresentEvent, Provenance};
use nj_platform::i18n::msg;

pub(crate) const NAME: &str = "livetv";
pub(crate) const SHAPE: &str = "LiveTv{sid:u32,binding:Option<[u32;2]>,busy:bool,failed:bool,age:?u32,view:u32,read:i64,offset:i64,channels:[{id:str,name:str,number:str,favourite:bool,thumb:str,programmes:[{id:str,name:str,start:i64,end:i64,genres:[str],thumb:str,episode_caption:str,flags:{category:u32,hd:bool,live:bool,premiere:bool,repeat:bool,series:bool}}]}],favourites:bool,channel_page_start:u64,channel_page_size:u64,channel_filter:Option<bool>,pending_marks:[{id:str,on:bool}],scroll:f32,velocity:f32,pan:f32,pan_velocity:f32,list_scroll:f32,list_velocity:f32,typed:str,jump:Option<u32>,detail:Option<{channel:str,programme:Option<{id:str,name:str,overview:str,genres:[str],thumb:str,episode_caption:str,start:i64,end:i64,read:i64}>,return_channel:bool,return_time:Option<i64>,programme_index:u32,return_program:Option<u32>}>,restore:Option<u32>,detail_top:u32,programs:{top:u32,left:[u32;6],shelves:[{read:i64,failed:bool,cards:[{channel:str,id:str,name:str,overview:str,episode_caption:str,thumb:str,genres:[str],artwork:str,start:i64,end:i64}]}],listing:Option<{section:u32,requested:u32,busy:bool,failed:bool,top:u32,previous:[u32],options:{sort:u32,descending:bool,image:u32,show_title:bool},editor:?{mode:u32,initial:options,draft:options,picker:?u32,busy:bool,failed:bool},return_toolbar:?u32,page:Option<{start:u32,received:u32,total:u64,read:i64,cards:[{channel:str,id:str,name:str,overview:str,episode_caption:str,thumb:str,genres:[str],artwork:str,start:i64,end:i64}]}>}>,pending:Option<u32>},dvr:{context:Option<{sid:u32,binding:[u32;2],programme:str}>,status:Option<{managed:bool,series:bool,episode_title:Option<str>,season:Option<i64>,episode:Option<i64>,single:Option<str>,series_id:Option<str>,in_progress:bool}>,busy:bool,operation:Option<change>,confirmation:Option<change>,notice:Option<{kind:u32,at:u32}>},dvr_browser:{busy:bool,requested:u32,failed:bool,pending:?u32,pages:[{listing:enum,title:?str,top:u32,total:u64,start:u64,received:u64,managed:bool,origin:?u32,groups:[{title:?str,horizontal:bool,scheduled:bool,centered:bool,columns:u32,left:u32,cards:[{kind:u32,id:str,name:str,secondary:str,artwork:str,channel:str,channel_art:str,any_time:bool,any_channel:bool,start:?i64,end:?i64}]}]}],editor:?{kind:u32,id:str,closing:bool,allow_cancel:bool,busy:bool,failed:bool,confirm:bool,first:u32,origin:u32,choice:?{field:u32,top:u32},padding_input:?{row:u32,text:str,caret:u32,invalid:bool},settings:?{id:str,name:str,channel:str,start:?i64,pre:i64,post:i64,new_only:bool,skip_existing:bool,any_channel:bool,any_time:bool,keep:i64},draft:?{id:str,name:str,channel:str,start:?i64,pre:i64,post:i64,new_only:bool,skip_existing:bool,any_channel:bool,any_time:bool,keep:i64}}},guide_dates:{today:i64,selected:u32,left:u32,failed:bool,busy:bool,requested:?{start:i64,end:i64},days:[{start:i64,end:i64}],data:?{start:i64,end:i64,read:i64,channels:[{id:str,programmes:[{id:str,name:str,episode:str,overview:str,thumb:str,start:i64,end:i64,genres:[str],flags:{category:u32,hd:bool,live:bool,premiere:bool,repeat:bool,series:bool}}]}]}},guide_settings:{current:{recent:bool,favourite_first:bool,hd:bool,live:bool,new:bool,premiere:bool,repeat:bool,colors:bool,movies:bool,sports:bool,kids:bool,news:bool},requested:?options,editor:?options,failed:bool,busy:bool,focus:u32,scroll:f32,order:?[str]},channel_schedule:{wanted:?str,requested:?str,busy:bool,failed:bool,data:?{channel:str,clock:i64,programmes:[programme]}},linked_details:[{channel:str,return_channel:bool,return_time:?i64,programme_index:u32,return_program:?u32,top:u32,programme:?programme_detail}]}";

/// How old the guide may grow before it is read again.
pub(crate) const REFRESH_MS: u32 = 5 * 60 * 1000;

const TOOLS: GroupId = GroupId(1);
const GUIDE: GroupId = GroupId(2);
const LIST: GroupId = GroupId(3);
const CHROME: GroupId = GroupId(4);
const PROGRAMS: GroupId = GroupId(7);
const DETAIL_ACTIONS: GroupId = GroupId(5);
const DETAIL_PROGRAMS: GroupId = GroupId(6);
const DVR_ACTIONS:GroupId=GroupId(8);
const DVR_CONFIRM:GroupId=GroupId(9);
const FILTER_GROUP: GroupId = GroupId(10);
const DVR_BROWSER:GroupId=GroupId(11);
const GUIDE_DATES:GroupId=GroupId(12);
const GUIDE_SETTINGS:GroupId=GroupId(13);
const DETAIL_CHANNEL_GROUP:GroupId=GroupId(14);
const CHANNEL_PAGER: GroupId = GroupId(15);
const DETAIL_CHANNEL_LINK:u32=30;
const DETAIL_MORE:u32=31;
const DETAIL_PLAY: u32 = 20;
const DETAIL_FAVORITE: u32 = 21;
const DETAIL_PROGRAM_FIRST: u32 = crate::ui::dispatch::STRIP_BASE - 131072;
const DETAIL_PROGRAM_TOP: f32 = 546.0;
const DETAIL_PROGRAM_PITCH: f32 = 105.0;
const DETAIL_PROGRAM_ROWS: usize = 5;
const DETAIL_PROGRAM_CLIP: Rect = Rect::new(623.0, 546.0, 1297.0, SCR_H-546.0);
const BACK: u32 = 1;
const HOME: u32 = 2;
const GROUP: u32 = 3;
const PLAYER: u32 = 4;
const SEARCH: u32 = 5;
const ACCOUNT: u32 = 6;
const CHANNEL_PREVIOUS: u32 = 7;
const CHANNEL_NEXT: u32 = 8;
const CHANNEL_PREVIOUS_BOTTOM: u32 = 9;
const CHANNEL_NEXT_BOTTOM: u32 = 10;
const HEADER_FRAME: Rect = Rect::new(0.0, 0.0, SCR_W, 117.0);
const RETRY: u32 = 12;
/// The toolbar's two view switches.
const SHOW_CHANNELS: u32 = 13;
const SHOW_GUIDE: u32 = 14;
/// The toolbar's filter to the favourite channels, offered once there is one.
const SHOW_FAVOURITES: u32 = 15;
const SHOW_PROGRAMS: u32 = 16;
const SHOW_RECORDINGS:u32=17;
const SHOW_SCHEDULE:u32=18;
const SHOW_SERIES:u32=19;
const TAB_KEYS:[u32;6]=[SHOW_PROGRAMS,SHOW_GUIDE,SHOW_CHANNELS,SHOW_RECORDINGS,SHOW_SCHEDULE,SHOW_SERIES];
/// A guide cell's element is `FIRST + (channel << SLOT_BITS | slot)`: the slot is the minute its
/// programme starts (Unix minutes, wrapped to [`SLOT_SPAN`] — unique across a guide far shorter
/// than the two years that takes to wrap), or [`WHOLE`] for a channel with no programmes. A channel
/// list row is `FIRST + (channel << SLOT_BITS | ROW)`; no minute wraps onto either.
const FIRST: u32 = 32;
const SLOT_BITS: u32 = 20;
const SLOT_MASK: u32 = (1 << SLOT_BITS) - 1;
const WHOLE: u32 = SLOT_MASK;
const ROW: u32 = SLOT_MASK - 1;
const SLOT_SPAN: i64 = ROW as i64;
/// Channels past this many have no element to key them by (the strip's namespace starts above).
const MAX_CHANNELS: usize = ((crate::ui::dispatch::STRIP_BASE - FIRST) >> SLOT_BITS) as usize;

const HEADER: f32 = widgets::TOP_BAR_BOTTOM + space::LG;
const TOOLS_H: f32 = 64.0;
const TITLE: f32 = HEADER + 62.0;

/// Stock Guide date strip, half-hour timeline and channel rows at 1920x1080.
const GUIDE_LEFT:f32=78.0;
const AXIS_TOP:f32=260.0;
const AXIS_H:f32=67.0;
const ROWS_TOP:f32=336.0;
const ROW_H:f32=80.0;
const ROW_PITCH:f32=80.0;
const ROWS:usize=((SCR_H-ROWS_TOP)/ROW_PITCH) as usize;
const ROWS_CLIP:Rect=Rect::new(0.0,ROWS_TOP,SCR_W,SCR_H-ROWS_TOP);
const TIMELINE_X:f32=307.0;
const TIMELINE_W:f32=1549.0;
const SEAM:f32=1.0;
const CELL_PAD:f32=20.0;
const MARK_W:f32=160.0;

/// A favourite channel's star, in the list and the guide's channel column.
const MINUTE_MS: i64 = 60_000;
const HALF_HOUR_MS: i64 = 30 * MINUTE_MS;
/// How much time the timeline spans across the screen.
const WINDOW_MS: i64 = 144 * MINUTE_MS;
/// The window holds still while the selection starts within this long of its left edge.
const LEAD_MS: i64 = 2 * HALF_HOUR_MS;
const PX_PER_MS: f32 = 324.0 / HALF_HOUR_MS as f32;

/// Stock television channel grid: six square-art cards per row, with the current programme
/// and its time beneath the station name. An artwork slot contains the whole channel logo.
const LIST_TOP: f32 = 321.0;
const LIST_X: f32 = 63.0;
const LIST_W: f32 = 266.0;
const LIST_ROW_H: f32 = 387.0;
const LIST_PITCH: f32 = 419.0;
const LIST_X_PITCH: f32 = 299.0;
const LIST_COLUMNS: usize = 6;
const LIST_ROWS: usize = 1;
const LIST_CLIP: Rect = Rect::new(0.0, LIST_TOP - 16.0, SCR_W, SCR_H - LIST_TOP + 16.0);
const LIST_RADIUS: f32 = 19.0;

/// Which of its two views the tab shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Show {
    Programs,
    Channels,
    Guide,
    Recordings,
    Schedule,
    Series,
}

impl Show {
    fn dvr(self)->Option<crate::jf::livetv::dvr::browse::Tab>{
        use crate::jf::livetv::dvr::browse::Tab;
        match self {Self::Recordings=>Some(Tab::Recordings),Self::Schedule=>Some(Tab::Schedule),Self::Series=>Some(Tab::Series),_=>None}
    }
    fn name(self)->&'static str{match self{Self::Programs=>"programs",Self::Guide=>"guide",Self::Channels=>"channels",Self::Recordings=>"recordings",Self::Schedule=>"schedule",Self::Series=>"series"}}
}

/// One channel as the tab holds it: the catalog row its logo draws and its play starts from, the
/// guide's programmes, and where it stands in the whole lineup.
#[derive(Clone)]
struct Row {
    movie: PmsMovie,
    channel: Channel,
    at: usize,
}

/// A cell of the guide: a channel, and one of its programmes or, with none left, the channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cell {
    channel: usize,
    programme: Option<usize>,
}

/// A programme keeps the guide's clock origin at the moment it was selected, so a refresh cannot
/// move its times while the detail page is open.
#[derive(Clone)]
struct ProgrammeDetail {
    programme: Programme,
    read_unix_s: i64,
}

/// The channel ID remains the selection even when the channel order or favourite filter changes.
struct DetailSelection {
    channel_id: String,
    programme: Option<ProgrammeDetail>,
    returning_to_channel: bool,
    return_time: Option<i64>,
    programme_index: usize,
    return_program: Option<u32>,
}

pub(crate) struct LiveTvScreen {
    entry: EntryId,
    sid: ServerId,
    binding: Option<(u32, u32)>,
    /// Every channel, in the server's order.
    lineup: Vec<Row>,
    /// The channels on show: the lineup, or its favourites while [`Self::favourites_only`]. Each
    /// view keys its elements by a channel's index here.
    rows: Vec<Row>,
    favourites_only: bool,
    channel_page_start: usize,
    channel_page_size: usize,
    channel_filter: Option<bool>,
    pending_marks: BTreeMap<String, bool>,
    /// Favourite marks sent to the server, answered `(channel id, on, taken)`.
    marks: (mpsc::Sender<(String, bool, bool)>, Receiver<(String, bool, bool)>),
    receipt: Option<Receiver<Result<Guide, Error>>>,
    failed: bool,
    /// The tick the guide landed on; `None` before the first answer.
    landed: Option<u32>,
    /// The tick the last read answered on, landed or failed: the next is due [`REFRESH_MS`] after.
    answered: u32,
    /// The wall-clock moment the guide was read (Unix seconds) and the TV's offset from UTC then.
    read_unix_s: i64,
    offset_s: i64,
    /// The latest tick seen, so a draw can age the programmes.
    now: u32,
    ground: RouteGround,
    ground_ready: bool,
    view: Show,
    programs: programs::Programs,
    dvr:dvr::Dvr,
    dvr_browser:dvr_browser::Browser,
    guide_dates:guide_dates::Dates,
    guide_settings:guide_settings::State,
    detail: Option<DetailSelection>,
    linked_details:Vec<(DetailSelection,usize)>,
    channel_schedule:channel_schedule::State,
    restore: Option<u32>,
    detail_top: usize,
    /// The guide rows' vertical scroll (px), and the window's left edge (minutes after the axis
    /// origin).
    scroll: crate::ui::Spring,
    pan: crate::ui::Spring,
    /// The channel list's vertical scroll (px).
    list_scroll: crate::ui::Spring,
    /// A channel number being typed on the remote's number keys.
    typing: NumberEntry,
    /// The channel the number typed reached: [`Focusable::reconcile`] moves the selection to it,
    /// and the first frame that finds it there (or any key) lets go.
    jump: Option<usize>,
}

/// The selected cell's readout, in the words the screen draws.
#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
struct Readout {
    title: String,
    meta: String,
    overview: String,
}

/// What `programme` of `channel` (named `name`) reads `age_ms` after its guide landed: the
/// programme's name, then the channel, its times on `clock`, how long is left in it (or until it
/// starts), and its description. A channel with no programme reads as itself.
#[cfg(test)]
fn readout(channel: &Channel, name: &str, programme: Option<&Programme>, age_ms: i64, clock: impl Fn(i64) -> String)
    -> Readout {
    let mut meta = Vec::new();
    if !channel.number.is_empty() { meta.push(channel.number.clone()); }
    let Some(p) = programme else {
        meta.push(msg::jellyfin_livetv_nothing_on().to_owned());
        return Readout { title: name.to_owned(), meta: meta.join("  ·  "), overview: String::new() };
    };
    meta.push(name.to_owned());
    meta.push(format!("{} – {}", clock(p.start_ms), clock(p.end_ms)));
    if p.start_ms > age_ms {
        meta.push(msg::jellyfin_livetv_starts_in(((p.start_ms - age_ms + MINUTE_MS - 1) / MINUTE_MS).max(1)));
    } else {
        meta.push(crate::ui::fmt::time_left(p.end_ms - age_ms));
    }
    Readout { title: p.name.clone(), meta: meta.join("  ·  "), overview: p.overview.clone() }
}

/// The axis's origin `age_ms` after a guide read at `read_unix_s`: the start of the half hour now
/// is in on the TV's clock (`offset_s` ahead of UTC), in programme time.
fn origin_ms(read_unix_s: i64, offset_s: i64, age_ms: i64) -> i64 {
    let local_ms = (read_unix_s + offset_s) * 1000 + age_ms;
    age_ms - local_ms.rem_euclid(HALF_HOUR_MS)
}

/// How far after the origin the window's left edge stands while the selection's time is `ahead`
/// of the origin: still until the selection runs [`LEAD_MS`] past it, then a half hour at a time.
fn window_left(ahead: i64) -> i64 {
    if ahead <= LEAD_MS { 0 } else { (ahead - LEAD_MS + HALF_HOUR_MS - 1) / HALF_HOUR_MS * HALF_HOUR_MS }
}

/// The index of the programme of `programmes` to land on when the selection moves onto them at
/// `at`: the one airing then, else the first after it, else the last; ones ended by `after` are
/// not on the guide. `None` when none is.
fn programme_at(programmes: &[Programme], at: i64, after: i64) -> Option<usize> {
    let live = |p: &Programme| p.end_ms > after;
    programmes.iter().position(|p| live(p) && p.start_ms <= at && at < p.end_ms)
        .or_else(|| programmes.iter().position(|p| live(p) && p.start_ms > at))
        .or_else(|| programmes.iter().rposition(live))
}

fn press_scale(scale: f32) -> f32 { if scale > 0.0 { scale } else { 1.0 } }

impl LiveTvScreen {
    pub(crate) fn new(entry: EntryId, instance: InstanceId, sid: ServerId) -> Self {
        use crate::jf::home_preferences::{Landing, LandingKind, LandingTarget};
        let binding=crate::jf::favorites::binding(sid);
        let landing=binding.map(|binding|LandingTarget{sid,binding,library:0,kind:LandingKind::LiveTv}.current());
        let view=match landing{
            Some(Landing::LiveGuide)=>Show::Guide,Some(Landing::LiveChannels)=>Show::Channels,
            Some(Landing::LiveRecordings)=>Show::Recordings,Some(Landing::LiveSchedule)=>Show::Schedule,
            Some(Landing::LiveSeries)=>Show::Series,_=>Show::Programs,
        };
        Self { entry, sid, binding, lineup: Vec::new(), rows: Vec::new(), favourites_only: false, channel_page_start: 0,
            channel_page_size: usize::from(crate::jf::store::current_display_preferences().library_page_size), channel_filter: None, pending_marks: BTreeMap::new(), marks: mpsc::channel(),
            receipt: None, failed: false, landed: None, answered: 0, read_unix_s: 0,
            offset_s: 0, now: 0, ground: RouteGround::new(), ground_ready: false,
            view, programs: programs::Programs::new(), dvr:dvr::Dvr::new(), dvr_browser:dvr_browser::Browser::new(instance,sid,binding), guide_dates:guide_dates::Dates::new(), guide_settings:guide_settings::State::new(sid,binding), detail: None, linked_details:Vec::new(), channel_schedule:channel_schedule::State::default(), restore: None, detail_top: 0, scroll: crate::ui::Spring::at(0.0), pan: crate::ui::Spring::at(0.0),
            list_scroll: crate::ui::Spring::at(0.0),
            typing: NumberEntry::default(), jump: None }
    }

    fn tab_index(&self) -> usize { match self.view { Show::Programs => 0, Show::Guide => 1, Show::Channels => 2,Show::Recordings=>3,Show::Schedule=>4,Show::Series=>5 } }

    fn tab_key(&self) -> u32 { TAB_KEYS[self.tab_index()] }

    fn key(&self, elem: u32) -> FocusKey<u32> { FocusKey { entry: self.entry, elem } }

    fn age_ms(&self) -> i64 {
        self.landed.map_or(0, |at| i64::from(self.now.wrapping_sub(at)))
    }

    fn origin(&self) -> i64 {
        if self.guide_dates.is_future() {
            let now = self.read_unix_s + self.age_ms().div_euclid(1000);
            let local = now + crate::ui::fmt::local_offset_s(now);
            let hour = (local.rem_euclid(86400) / 3600) as i32;
            return self.guide_dates.selected_start().map_or(0, |start| {
                (crate::ui::fmt::local_day_hour(start, hour).unwrap_or(start) - self.read_unix_s) * 1000
            });
        }
        if self.guide_dates.len()>0 {
            let age=self.age_ms();let local=(self.read_unix_s+self.offset_s)*1000+age;
            return age-local.rem_euclid(2*HALF_HOUR_MS);
        }
        origin_ms(self.read_unix_s,self.offset_s,self.age_ms())
    }

    /// Programme time `ms` on the TV's clock.
    fn clock(&self, ms: i64) -> String {
        let absolute=self.read_unix_s+ms.div_euclid(1000);
        crate::ui::fmt::time_of_day(absolute,crate::ui::fmt::local_offset_s(absolute))
    }

    fn slot(&self, p: &Programme) -> u32 {
        (self.read_unix_s + p.start_ms.div_euclid(1000)).div_euclid(60).rem_euclid(SLOT_SPAN) as u32
    }

    fn elem(&self, cell: Cell) -> u32 {
        let slot = match cell.programme {
            Some(i) => self.slot(&self.rows[cell.channel].channel.programmes[i]),
            None => WHOLE,
        };
        FIRST + ((cell.channel as u32) << SLOT_BITS | slot)
    }

    /// `channel`'s cells on the guide now: its programmes yet to end, or the channel with none.
    fn cells(&self, channel: usize) -> Vec<Cell> {
        let age = self.age_ms();
        let programmes = &self.rows[channel].channel.programmes;
        let live: Vec<Cell> = (0..programmes.len()).filter(|&i| programmes[i].end_ms > age)
            .map(|i| Cell { channel, programme: Some(i) }).collect();
        if live.is_empty() { vec![Cell { channel, programme: None }] } else { live }
    }

    /// The cell `elem` keys, while it is on the guide: a programme that has ended is not.
    fn cell(&self, elem: u32) -> Option<Cell> {
        if elem >= crate::ui::dispatch::STRIP_BASE { return None; }
        let key = elem.checked_sub(FIRST)?;
        let channel = (key >> SLOT_BITS) as usize;
        if channel >= self.rows.len() { return None; }
        self.cells(channel).into_iter().find(|c| self.elem(*c) == elem)
    }

    fn programme(&self, cell: Cell) -> Option<&Programme> {
        cell.programme.and_then(|i| self.rows.get(cell.channel)?.channel.programmes.get(i))
    }

    /// The cell `channel` lands on at `at`.
    /// The channel the focus is on, in either view.
    fn focused_channel(&self, focus: &FocusRead<u32>) -> Option<usize> {
        if self.detail.is_some() { return None; }
        match self.view {
            Show::Programs => None,
            Show::Channels => self.list_selection(focus),
            Show::Guide => self.selection(focus).map(|cell| cell.channel),
            _=>None,
        }
    }

    /// A key for number entry, while the channels have focus: digits type a channel number, which
    /// selects that channel once taken; OK takes it now and BACK drops it. Any other key lets the
    /// typing go. `true` when the key was number entry's.
    /// Number entry took the lineup's channel `at`: select it.
    fn take(&mut self, step: channel_entry::Step) {
        if let channel_entry::Step::Take(at) = step { self.jump = self.reach(at); }
    }

    fn number_key(&mut self, key: Key, sym: u32, edge: Edge, focus: &FocusRead<u32>) -> bool {
        if !self.typing.open() && self.focused_channel(focus).is_none() { return false; }
        if edge == Edge::Down { self.jump = None; }
        if let Some(d) = channel_entry::digit(sym) {
            if edge == Edge::Down {
                let step = self.typing.press(d, self.now, numbers(&self.lineup));
                self.take(step);
            }
            return true;
        }
        if !self.typing.open() { return false; }
        match key {
            Key::Ok => {
                if edge == Edge::Down {
                    let step = self.typing.ok(numbers(&self.lineup));
                    self.take(step);
                }
                true
            }
            Key::Back => { if edge == Edge::Down { self.typing.cancel(); } true }
            _ => { self.typing.cancel(); false }
        }
    }

    fn landing(&self, channel: usize, at: i64) -> Cell {
        let programmes = &self.rows[channel].channel.programmes;
        let at = if self.guide_dates.is_future() && at == self.age_ms() { self.origin() } else { at };
        Cell { channel, programme: programme_at(programmes, at, self.age_ms()) }
    }

    /// The selection's time: where its programme starts, or now for one already airing.
    fn cursor(&self, cell: Cell) -> i64 {
        self.programme(cell).map_or(self.age_ms(), |p| p.start_ms.max(self.age_ms()))
    }

    /// The focus log's fields for this page (`app::bridge::page_probe`): the view, then the focused
    /// channel and programme — `-` for none, and `row` for a channel list row — or `-1` for both
    /// while focus is off the channels.
    pub(crate) fn focus_word(&self, focus: Option<FocusKey<u32>>) -> String {
        let view = self.view.name();
        if self.guide_settings.editing(){return format!(" view={view}{}",self.guide_settings.probe(focus.filter(|key|key.entry==self.entry).map_or(0,|key|key.elem)));}
        if self.view.dvr().is_some()||self.dvr_browser.editor_open(){return format!(" view={view}{}",self.dvr_browser.probe(focus.filter(|key|key.entry==self.entry).map_or(0,|key|key.elem)));}
        if let Some(expanded) = self.channel_filter {
            return format!(" view={view} channel_filter={} favourite={} count={}", if expanded {"expanded"} else {"collapsed"},u8::from(self.favourites_only),self.rows.len());
        }
        if let Some(detail) = &self.detail {
            return format!(" view={view} detail={} channel={} programme={} schedule_count={} schedule_busy={} schedule_failed={} link_depth={}{}", if detail.programme.is_some() { "programme" } else { "channel" }, detail.channel_id,
                detail.programme.as_ref().map_or("-", |item| item.programme.id.as_str()),self.detail_programmes().len(),u8::from(self.channel_schedule.busy()),u8::from(self.channel_schedule.failed()),self.linked_details.len(),self.dvr.probe());
        }
        if self.view==Show::Programs {
            return self.programs.probe(focus.filter(|key|key.entry==self.entry).map_or(0,|key|key.elem));
        }
        if self.view==Show::Guide && focus.is_some_and(|key|key.entry==self.entry&&key.elem==guide_settings::MORE){return format!(" view={view}{}",self.guide_settings.probe(guide_settings::MORE));}
        if self.view==Show::Guide {if let Some(index)=focus.filter(|key|key.entry==self.entry).and_then(|key|self.guide_dates.index(key.elem)){return format!(" view={view} day_index={index} day_start={} day_busy={} day_failed={}",self.guide_dates.selected_start().unwrap_or(0),u8::from(self.guide_dates.busy()),u8::from(self.guide_dates.failed()));}}
        let row = focus.filter(|k| k.entry == self.entry).and_then(|k| self.row_of(k.elem));
        let mut word = match (row, self.focused(focus)) {
            (Some(channel), _) => format!(" view={view} ch={channel} prog=row"),
            (None, Some(cell)) => format!(" view={view} ch={} prog={}", cell.channel,
                cell.programme.map_or_else(|| "-".to_owned(), |i| i.to_string())),
            (None, None) => format!(" view={view} ch=-1 prog=-1"),
        };
        if self.view == Show::Channels {
            word.push_str(&format!(" channel_page_start={} channel_page_size={} channel_total={} count={}", self.channel_page_start,self.channel_page_size,self.channel_total(),self.rows.len()));
        }
        word
    }

    fn focused(&self, focus: Option<FocusKey<u32>>) -> Option<Cell> {
        focus.filter(|k| k.entry == self.entry).and_then(|k| self.cell(k.elem))
    }

    /// The guide's selection: the focused cell, or while focus is up on the strip, the one the
    /// guide will seat on again — so the readout, the scroll and the window stay with it.
    fn selection(&self, focus: &FocusRead<u32>) -> Option<Cell> {
        self.focused(focus.current).or_else(||focus.current.filter(|key|key.entry==self.entry).and_then(|key|self.row_of(key.elem)).map(|channel|self.landing(channel,self.age_ms()))).or_else(|| {
            let elem = focus.remembered(GUIDE)?;
            self.cell(elem).or_else(|| self.lapsed(elem))
        })
    }

    /// The cell that takes over from `elem` once its programme has ended: what its channel airs
    /// now.
    fn lapsed(&self, elem: u32) -> Option<Cell> {
        if !(FIRST..crate::ui::dispatch::STRIP_BASE).contains(&elem) { return None; }
        let channel = ((elem - FIRST) >> SLOT_BITS) as usize;
        (channel < self.rows.len()).then(|| self.landing(channel, self.age_ms()))
    }

    fn row_elem(channel: usize) -> u32 { FIRST + ((channel as u32) << SLOT_BITS | ROW) }

    /// The channel whose list row `elem` keys.
    fn row_of(&self, elem: u32) -> Option<usize> {
        if !(FIRST..crate::ui::dispatch::STRIP_BASE).contains(&elem) { return None; }
        let key = elem - FIRST;
        let channel = (key >> SLOT_BITS) as usize;
        (key & SLOT_MASK == ROW && channel < self.rows.len()).then_some(channel)
    }

    /// The channel list's selection: the focused row, or while focus is elsewhere, the one the
    /// list will seat on again.
    fn list_selection(&self, focus: &FocusRead<u32>) -> Option<usize> {
        focus.current.filter(|k| k.entry == self.entry).and_then(|k| self.row_of(k.elem))
            .or_else(|| focus.remembered(LIST).and_then(|elem| self.row_of(elem)))
    }

    /// The channel selected in the view on show, if any is.
    fn selected_channel(&self, focus: &FocusRead<u32>) -> Option<usize> {
        match self.view {
            Show::Programs => focus.current.filter(|key|key.entry==self.entry).and_then(|key|self.programs.pick(key.elem)).and_then(|(card,_)| self.rows.iter().position(|row|row.channel.item.id==card.channel_id)),
            Show::Channels => self.list_selection(focus),
            Show::Guide => self.selection(focus).map(|c| c.channel),
            _=>None,
        }
    }

    /// The content controls: Retry while there are no channels, or the favourites filter.
    fn tools(&self) -> &'static [u32] {
        if self.view.dvr().is_some() || self.view==Show::Programs && self.programs.listing_label().is_some() { &[] }
        else if self.view==Show::Guide && self.landed.is_some(){&[guide_settings::MORE]}
        else if self.has_retry() || (self.view==Show::Programs && self.programs.failed()) { &[RETRY] }
        else if self.view == Show::Channels && self.landed.is_some() {
            match (self.previous_channel_page(), self.next_channel_page()) {
                (true, true) => &[CHANNEL_PREVIOUS, CHANNEL_NEXT, SHOW_FAVOURITES],
                (true, false) => &[CHANNEL_PREVIOUS, SHOW_FAVOURITES],
                (false, true) => &[CHANNEL_NEXT, SHOW_FAVOURITES],
                (false, false) => &[SHOW_FAVOURITES],
            }
        }
        else if self.view==Show::Programs { &[] }
        else if self.favourites_only || self.lineup.iter().any(|row| row.channel.favourite) {
            &[SHOW_FAVOURITES]
        } else { &[] }
    }

    fn header_keys<H: SyncPlayLike>(&self, cx: &Cx<'_, H>) -> Vec<u32> {
        if self.dvr_browser.editor_open()||self.guide_settings.editing()||self.programs.editor_title().is_some(){return vec![BACK];}
        let mut keys = vec![BACK, HOME];
        if self.detail.is_none() && self.programs.listing_label().is_none() && self.dvr_browser.title().is_none() { keys.extend(TAB_KEYS); }
        if H::syncplay(cx).access != crate::jf::syncplay::Access::Denied { keys.push(GROUP); }
        if H::music_player_available(cx) { keys.push(PLAYER); }
        keys.extend([SEARCH, ACCOUNT]);
        keys
    }

    fn header_track<H: SyncPlayLike>(cx: &Cx<'_, H>) -> Rect {
        let auxiliary = u32::from(H::music_player_available(cx))
            + u32::from(H::syncplay(cx).access != crate::jf::syncplay::Access::Denied);
        let end = widgets::TvLibraryChrome::auxiliary_frame(widgets::TvLibraryChrome::SEARCH_FRAME, auxiliary).x;
        Rect::new(432.0, 0.0, (end - theme::space::XS - 432.0).max(0.0), HEADER_FRAME.h)
    }

    fn header_labels() -> [&'static str; 6] {
        [msg::jellyfin_livetv_programs(), msg::jellyfin_livetv_guide(), msg::jellyfin_livetv_channels(),
            msg::jellyfin_livetv_recordings(), msg::jellyfin_livetv_schedule(), msg::jellyfin_livetv_series()]
    }

    fn header_tabs<H: SyncPlayLike>(&self, cx: &Cx<'_, H>) -> widgets::TvTabLayout {
        let focused = cx.focus.current.filter(|key| key.entry == self.entry)
            .and_then(|key| TAB_KEYS.iter().position(|elem| *elem == key.elem));
        widgets::TvTabLayout::new(&Self::header_labels(), self.tab_index(), focused, cx.measure, Self::header_track(cx))
    }

    fn header_rect<H: SyncPlayLike>(&self, elem: u32, cx: &Cx<'_, H>) -> Option<Rect> {
        if self.dvr_browser.editor_open()||self.guide_settings.editing()||self.programs.editor_title().is_some(){
            return (elem==BACK).then_some(Rect::new(22.0,28.0,75.0,75.0));
        }
        if let Some(index)=TAB_KEYS.iter().position(|key|*key==elem){
            return (self.detail.is_none()&&self.programs.listing_label().is_none()&&self.dvr_browser.title().is_none()).then(||self.header_tabs(cx).frame(index)).flatten();
        }
        Some(match elem {
            BACK => Rect::new(29.0, 22.0, 75.0, 75.0),
            HOME => Rect::new(120.0, 22.0, 75.0, 75.0),
            GROUP if H::syncplay(cx).access != crate::jf::syncplay::Access::Denied => widgets::TvLibraryChrome::auxiliary_frame(widgets::TvLibraryChrome::SEARCH_FRAME, 1 + u32::from(H::music_player_available(cx))),
            PLAYER if H::music_player_available(cx) => widgets::TvLibraryChrome::auxiliary_frame(widgets::TvLibraryChrome::SEARCH_FRAME, 1),
            SEARCH => widgets::TvLibraryChrome::SEARCH_FRAME,
            ACCOUNT => widgets::TvLibraryChrome::ACCOUNT_FRAME,
            _ => return None,
        })
    }

    fn tool_label(elem: u32) -> &'static std::ffi::CStr {
        match elem {
            SHOW_CHANNELS => msg::jellyfin_livetv_channels_c(),
            SHOW_GUIDE => msg::jellyfin_livetv_guide_c(),
            SHOW_FAVOURITES => msg::jellyfin_livetv_favourites_c(),
            _ => msg::settings_retry_c(),
        }
    }

    /// The switch for the view on show carries a check.
    fn tool_checked(&self, elem: u32) -> bool {
        matches!((elem, self.view), (SHOW_CHANNELS, Show::Channels) | (SHOW_GUIDE, Show::Guide))
            || (elem == SHOW_FAVOURITES && self.favourites_only)
    }

    /// The toolbar's controls stand right-aligned on the heading's line, in order.
    fn tool_rect(&self, elem: u32, measure: &dyn Measure) -> Rect {
        if self.view == Show::Channels {
            match elem {
                CHANNEL_PREVIOUS | CHANNEL_NEXT => return self.channel_pager_rect(elem, 0.0),
                SHOW_FAVOURITES => return if self.channel_paged() { Rect::new(1079.22,207.89,75.06,75.08) } else { channel_filter::TOOL },
                _ => {}
            }
        }
        if elem==guide_settings::MORE{return guide_settings::TOOL;}
        let tools = self.tools();
        let width = |e: u32| Button::pill_w_measured(Self::tool_label(e), size::BODY, self.tool_checked(e), false, measure);
        let mut x = SCR_W - MARGIN_X;
        for &e in tools.iter().rev() {
            x -= width(e);
            if e == elem { return Rect::new(x, HEADER, width(e), TOOLS_H); }
            x -= space::SM;
        }
        Rect::new(SCR_W - MARGIN_X, HEADER, 0.0, TOOLS_H)
    }

    fn tools_extent(&self, measure: &dyn Measure) -> Rect {
        let tools = self.tools();
        let (Some(&first), Some(&last)) = (tools.first(), tools.last()) else { return Rect::new(0.0, HEADER, 0.0, TOOLS_H) };
        let (a, b) = (self.tool_rect(first, measure), self.tool_rect(last, measure));
        Rect::new(a.x, a.y, b.x + b.w - a.x, a.h)
    }

    /// The group showing the channels in the current view.
    fn content(&self) -> Option<GroupId> {
        match self.view {
            Show::Programs => ((!self.rows.is_empty() || self.programs.listing_label().is_some()) && self.programs.count()>0).then_some(PROGRAMS),
            Show::Channels => (!self.rows.is_empty()).then_some(LIST),
            Show::Guide => (!self.rows.is_empty()).then_some(GUIDE),
            _=>(self.dvr_browser.count()>0).then_some(DVR_BROWSER),
        }
    }

    fn channel_total(&self) -> usize {
        self.lineup.iter().filter(|row| !self.favourites_only || row.channel.favourite).count()
    }

    fn channel_paged(&self) -> bool {
        self.view == Show::Channels && self.channel_page_size > 0 && self.channel_total() > self.channel_page_size
    }

    fn previous_channel_page(&self) -> bool {
        self.channel_paged() && self.channel_page_start > 0
    }

    fn next_channel_page(&self) -> bool {
        self.channel_paged() && self.channel_page_start + self.channel_page_size < self.channel_total()
    }

    fn channel_pager_enabled(&self, elem: u32) -> bool {
        match elem {
            CHANNEL_PREVIOUS | CHANNEL_PREVIOUS_BOTTOM => self.previous_channel_page(),
            CHANNEL_NEXT | CHANNEL_NEXT_BOTTOM => self.next_channel_page(),
            _ => false,
        }
    }

    fn bottom_channel_controls(&self) -> &'static [u32] {
        match (self.previous_channel_page(), self.next_channel_page()) {
            (true, true) => &[CHANNEL_PREVIOUS_BOTTOM, CHANNEL_NEXT_BOTTOM],
            (true, false) => &[CHANNEL_PREVIOUS_BOTTOM],
            (false, true) => &[CHANNEL_NEXT_BOTTOM],
            (false, false) => &[],
        }
    }

    fn channel_pager_rect(&self, elem: u32, scroll: f32) -> Rect {
        let bottom = LIST_TOP + self.rows.len().div_ceil(LIST_COLUMNS) as f32 * LIST_PITCH + 5.28 - scroll;
        let (x,y) = match elem {
            CHANNEL_PREVIOUS => (865.11,207.89),
            CHANNEL_NEXT => (955.83,207.89),
            CHANNEL_PREVIOUS_BOTTOM => (922.89,bottom),
            CHANNEL_NEXT_BOTTOM => (1013.61,bottom),
            _ => unreachable!(),
        };
        Rect::new(x,y,75.06,75.08)
    }

    fn turn_channel_page<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if !self.channel_pager_enabled(elem) { return; }
        let previous = matches!(elem, CHANNEL_PREVIOUS | CHANNEL_PREVIOUS_BOTTOM);
        self.channel_page_start = if previous { self.channel_page_start.saturating_sub(self.channel_page_size) }
            else { self.channel_page_start + self.channel_page_size };
        self.show();
        self.list_scroll = crate::ui::Spring::at(0.0);
        fx.remember(LIST, Self::row_elem(0));
        let preferred = if previous { CHANNEL_PREVIOUS } else { CHANNEL_NEXT };
        self.restore = Some(if self.channel_pager_enabled(preferred) { preferred }
            else if previous { CHANNEL_NEXT } else { CHANNEL_PREVIOUS });
        fx.invalidate(Provenance::Input);
    }

    fn select_channel_page(&mut self, at: usize) {
        if self.view == Show::Channels && self.channel_page_size > 0 {
            if let Some(position) = self.lineup.iter().filter(|row| !self.favourites_only || row.channel.favourite).position(|row| row.at == at) {
                self.channel_page_start = position / self.channel_page_size * self.channel_page_size;
            }
        }
    }

    /// Rebuild the visible channels from the signed account lineup. Only Channels has page limits.
    fn show(&mut self) {
        let only = self.favourites_only && self.view != Show::Programs;
        let rows = self.lineup.iter().filter(|row| !only || row.channel.favourite);
        if self.view == Show::Channels && self.channel_page_size > 0 {
            let total = rows.clone().count();
            let last = total.saturating_sub(1) / self.channel_page_size * self.channel_page_size;
            self.channel_page_start = self.channel_page_start.min(last);
            self.rows = rows.skip(self.channel_page_start).take(self.channel_page_size).cloned().collect();
        } else {
            self.rows = rows.cloned().collect();
            if self.view == Show::Channels { self.channel_page_start = 0; }
        }
        if self.view==Show::Guide{self.guide_settings.apply(&mut self.rows);self.guide_dates.apply(&mut self.rows,self.read_unix_s);}
    }

    /// Show only the favourites (`on`) or every channel, each view starting on its first.
    fn filter<H: AppLike>(&mut self, on: bool, fx: &mut Effects<'_, H>) {
        self.favourites_only = on;
        self.channel_page_start = 0;
        self.show();
        self.scroll = crate::ui::Spring::at(0.0);
        self.pan = crate::ui::Spring::at(0.0);
        self.list_scroll = crate::ui::Spring::at(0.0);
        if !self.rows.is_empty() {
            fx.remember(LIST, Self::row_elem(0));
            let cell = self.landing(0, self.age_ms());
            let (scroll, pan) = self.targets(Some(cell));
            self.scroll = crate::ui::Spring::at(scroll);
            self.pan = crate::ui::Spring::at(pan);
            fx.remember(GUIDE, self.elem(cell));
        }
        fx.invalidate(Provenance::Input);
    }

    /// Mark the lineup's channel `at` a favourite (`on`) or not, on show at once; the server is
    /// told by the caller, and a refusal puts the mark back ([`Self::poll_marks`]).
    fn set_mark(&mut self, at: usize, on: bool) {
        let Some(row) = self.lineup.get_mut(at) else { return };
        row.channel.favourite = on;
        self.show();
    }

    /// Holding OK on a channel marks it a favourite, or unmarks one.
    fn toggle_favourite<H: AppLike>(&mut self, channel: usize, fx: &mut Effects<'_, H>) {
        let Some(at) = self.rows.get(channel).map(|row| row.at) else { return };
        self.toggle_lineup_favourite(at, fx);
    }

    fn toggle_lineup_favourite<H: AppLike>(&mut self, at: usize, fx: &mut Effects<'_, H>) {
        let Some(row) = self.lineup.get(at) else { return };
        let Some(binding) = self.binding else { return };
        let (on, id) = (!row.channel.favourite, row.channel.item.id.clone());
        if self.pending_marks.contains_key(&id) { return; }
        self.pending_marks.insert(id.clone(), on);
        self.set_mark(at, on);
        fx.push(Fx::App(AppFx::LiveFavourite { sid: self.sid, binding, channel: id, on, reply: self.marks.0.clone() }));
        fx.invalidate(Provenance::Input);
    }

    /// The server's answers to the marks sent: a refused one is put back.
    fn poll_marks<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        while let Ok((id, on, taken)) = self.marks.1.try_recv() {
            if self.pending_marks.remove(&id) != Some(on) { continue; }
            if let Some(at) = self.lineup.iter().position(|row| row.channel.item.id == id) {
                self.set_mark(at, if taken {on} else {!on});
                fx.invalidate(Provenance::Input);
            }
        }
    }

    /// Where the lineup's channel `at` is on show, showing every channel when the favourites
    /// filter hides it (a number typed reaches any channel).
    fn reach(&mut self, at: usize) -> Option<usize> {
        if self.favourites_only && !self.lineup.iter().any(|row| row.at == at && row.channel.favourite) {
            self.favourites_only = false;
        }
        self.select_channel_page(at);
        self.show();
        self.rows.iter().position(|row| row.at == at)
    }

    /// Show `view`, handing it the channel selected in the one it replaces so it seats there.
    fn switch<H: AppLike>(&mut self, view: Show, focus: &FocusRead<u32>, fx: &mut Effects<'_, H>) {
        if view == self.view { return; }
        let selected = self.selected_channel(focus).and_then(|index| self.rows.get(index)).map(|row| row.at);
        self.view = view;
        if let Some(tab)=view.dvr(){ self.dvr_browser.open(tab,fx); self.typing.cancel(); return; }
        self.dvr_browser.reset(self.sid,self.binding);
        if let Some(at) = selected { self.select_channel_page(at); }
        self.show();
        if view==Show::Guide { self.guide_dates.request(self.sid,self.binding,fx); self.guide_settings.request(self.sid,self.binding,fx); }
        if self.rows.is_empty() { fx.invalidate(Provenance::Input); return; }
        let channel = selected.and_then(|at| self.rows.iter().position(|row| row.at==at)).unwrap_or(0);
        match view {
            Show::Programs => if let Some(elem)=self.programs.first() { fx.remember(PROGRAMS,elem); },
            Show::Guide => {
                let cell = self.landing(channel, self.age_ms());
                let (scroll, pan) = self.targets(Some(cell));
                self.scroll = crate::ui::Spring::at(scroll);
                self.pan = crate::ui::Spring::at(pan);
                fx.remember(GUIDE, self.elem(cell));
            }
            Show::Channels => {
                self.list_scroll = crate::ui::Spring::at(self.list_target(Some(channel)));
                fx.remember(LIST, Self::row_elem(channel));
            }
            _=>{}
        }
        fx.invalidate(Provenance::Input);
    }

    fn request<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.receipt.is_some() { return; }
        let Some(binding) = self.binding else { self.failed = true; fx.invalidate(Provenance::Input); return; };
        let (reply, receipt) = mpsc::channel();
        self.receipt = Some(receipt);
        fx.push(Fx::App(AppFx::LiveGuide { sid: self.sid, binding, reply }));
        fx.invalidate(Provenance::Input);
    }

    fn poll<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        let Some(receipt) = &self.receipt else { return };
        let result = match receipt.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(Error::Failed),
            Err(TryRecvError::Empty) => return,
        };
        self.receipt = None;
        self.answered = self.now;
        match result {
            Ok(mut guide) => {
                for channel in &mut guide.channels {
                    if let Some(&on) = self.pending_marks.get(&channel.item.id) { channel.favourite = on; }
                }
                self.failed = false;
                self.landed = Some(self.now);
                self.read_unix_s = guide.read_unix_s;
                self.guide_dates.replace(guide.range,guide.read_unix_s);
                if self.view==Show::Guide{self.guide_dates.request(self.sid,self.binding,fx);self.guide_settings.request(self.sid,self.binding,fx);}
                self.programs.replace(guide.programs,guide.read_unix_s);
                self.offset_s = crate::ui::fmt::local_offset_s(guide.read_unix_s);
                self.lineup = guide.channels.into_iter().take(MAX_CHANNELS).enumerate().map(|(at, channel)| Row {
                    movie: crate::catalog_fetch::jf_row::row(&channel.item, self.sid, 0),
                    channel,
                    at,
                }).collect();
                self.show();
            }
            // A failed refresh keeps the guide it already had (still aged from its own read), and
            // is tried again a refresh later ([`Self::answered`]).
            Err(_) => {
                self.failed = self.rows.is_empty();
                if self.failed { self.landed = Some(self.now); }
            }
        }
        fx.invalidate(Provenance::Input);
    }

    fn status(&self) -> &'static str {
        if self.receipt.is_some() && self.rows.is_empty() { msg::jellyfin_livetv_loading() }
        else if self.failed { msg::jellyfin_livetv_failed() }
        else if self.lineup.is_empty() && self.landed.is_some() { msg::jellyfin_livetv_none() }
        else { "" }
    }

    /// The Retry control stands in for the guide while there are no channels to show.
    fn has_retry(&self) -> bool { self.lineup.is_empty() && self.landed.is_some() }

    fn group(&self, elem: u32) -> Option<GroupId> {
        if self.guide_settings.editing(){return self.guide_settings.contains(elem).then_some(GUIDE_SETTINGS);}
        if self.dvr_browser.editor_open(){return self.dvr_browser.contains(elem).then_some(DVR_BROWSER);}
        if let Some(expanded) = self.channel_filter { return channel_filter::rect(elem, expanded).map(|_| FILTER_GROUP); }
        if self.dvr.confirming(){return matches!(elem,dvr::KEEP|dvr::CANCEL).then_some(DVR_CONFIRM);}
        if self.detail.is_some() {
            if elem==DETAIL_CHANNEL_LINK&&self.detail_programme().is_some(){return Some(DETAIL_CHANNEL_GROUP);}
            if self.dvr.actions().contains(&elem){return Some(DVR_ACTIONS);}
            if self.detail_actions().contains(&elem) { return Some(DETAIL_ACTIONS); }
            return self.detail_program_index(elem).map(|_| DETAIL_PROGRAMS);
        }
        if self.view==Show::Guide && self.guide_dates.index(elem).is_some(){return Some(GUIDE_DATES);}
        if self.tools().contains(&elem) { return Some(TOOLS); }
        if self.bottom_channel_controls().contains(&elem) { return Some(CHANNEL_PAGER); }
        match self.view {
            Show::Programs => self.programs.contains(elem).then_some(PROGRAMS),
            Show::Channels => self.row_of(elem).map(|_| LIST),
            Show::Guide => (self.cell(elem).is_some()||self.row_of(elem).is_some()).then_some(GUIDE),
            _=>self.dvr_browser.contains(elem).then_some(DVR_BROWSER),
        }
    }

    /// Where focus seats in the view on show: its selection, else its first channel; the toolbar
    /// seats on the switch for that view.
    fn seat_key<H: AppLike>(&self, group: Option<GroupId>, cx: &Cx<'_, H>) -> FocusKey<u32> {
        if self.programs.editor_title().is_some(){return self.key(if group==Some(CHROME){BACK}else{self.programs.first().unwrap_or(BACK)});}
        if self.guide_settings.editing(){return self.key(if group==Some(CHROME){BACK}else{self.guide_settings.selected()});}
        if self.dvr_browser.editor_open(){return self.key(if group==Some(CHROME){BACK}else{self.dvr_browser.first().unwrap_or(BACK)});}
        if group==Some(GUIDE_DATES)&&self.view==Show::Guide{return self.key(self.guide_dates.selected().unwrap_or(SHOW_GUIDE));}
        if self.channel_filter.is_some() { return self.key(channel_filter::HEADING); }
        if self.dvr.confirming(){return self.key(dvr::KEEP);}
        if self.detail.is_some() {
            if group==Some(DETAIL_CHANNEL_GROUP)&&self.detail_programme().is_some(){return self.key(DETAIL_CHANNEL_LINK);}
            if group==Some(DVR_ACTIONS){if let Some(&elem)=self.dvr.actions().first(){return self.key(elem);}}
            if group == Some(DETAIL_PROGRAMS) && !self.detail_programmes().is_empty() {
                return self.key(DETAIL_PROGRAM_FIRST + self.detail_top.min(self.detail_programmes().len()-1) as u32);
            }
            if group != Some(CHROME) {
                if let Some(&elem) = self.detail_actions().first() { return self.key(elem); }
                if let Some(&elem)=self.dvr.actions().first(){return self.key(elem);}
                if self.detail_programme().is_some(){return self.key(DETAIL_CHANNEL_LINK);}
            }
            return self.key(BACK);
        }
        if self.view.dvr().is_some(){return self.key(if group==Some(CHROME){if self.dvr_browser.title().is_some(){BACK}else{self.tab_key()}}else{self.dvr_browser.first().unwrap_or(BACK)});}
        if group == Some(CHROME) || (self.rows.is_empty() && self.tools().is_empty()) {
            return self.key(self.tab_key());
        }
        if group == Some(CHANNEL_PAGER) { return self.key(self.bottom_channel_controls().first().copied().unwrap_or(SHOW_FAVOURITES)); }
        if group == Some(TOOLS) || self.rows.is_empty() { return self.key(self.tools()[0]); }
        match self.view {
            Show::Programs => self.key(cx.focus.remembered(PROGRAMS).filter(|elem|self.programs.contains(*elem)).or_else(||self.programs.first()).unwrap_or(SHOW_PROGRAMS)),
            Show::Channels => self.key(Self::row_elem(self.list_selection(&cx.focus).unwrap_or(0))),
            Show::Guide => {
                let cell = self.selection(&cx.focus).unwrap_or_else(|| self.landing(0, self.age_ms()));
                self.key(self.elem(cell))
            }
            _=>self.key(BACK),
        }
    }

    /// Where the list's scroll comes to rest with `channel` selected: its row second from the top.
    fn list_target(&self, channel: Option<usize>) -> f32 {
        let Some(channel) = channel else { return 0.0 };
        let row = channel / LIST_COLUMNS;
        let rows = self.rows.len().div_ceil(LIST_COLUMNS);
        row.min(rows.saturating_sub(LIST_ROWS)) as f32 * LIST_PITCH
    }

    fn list_rect(&self, channel: usize, scroll: f32) -> Rect {
        let x = LIST_X + (channel % LIST_COLUMNS) as f32 * LIST_X_PITCH;
        let y = LIST_TOP + (channel / LIST_COLUMNS) as f32 * LIST_PITCH - scroll;
        Rect::new(x, y, LIST_W, LIST_ROW_H)
    }

    /// Where the rows' scroll (px) and the window's pan (minutes) come to rest with `cell`
    /// selected: its row second from the top, and its programme's start in the window.
    fn targets(&self, cell: Option<Cell>) -> (f32, f32) {
        let Some(cell) = cell else { return (0.0, 0.0) };
        let top = cell.channel.saturating_sub(1).min(self.rows.len().saturating_sub(ROWS));
        let ahead = self.cursor(cell) - self.origin();
        let left = if self.guide_dates.is_future() && ahead < 0 { ahead.div_euclid(HALF_HOUR_MS) * HALF_HOUR_MS } else { window_left(ahead) };
        (top as f32 * ROW_PITCH, (left / MINUTE_MS) as f32)
    }

    fn row_y(&self, channel: usize, scroll: f32) -> f32 { ROWS_TOP + channel as f32 * ROW_PITCH - scroll }

    /// Programme time `ms` as an x on the timeline, its left edge `pan` minutes after the origin.
    fn x_of(&self, ms: i64, pan: f32) -> f32 {
        let left = self.origin() as f32 + pan * MINUTE_MS as f32;
        TIMELINE_X + (ms as f32 - left) * PX_PER_MS
    }

    /// `cell`'s rect at `scroll` and `pan`, cut to the timeline; `None` when it is off it.
    fn cell_rect(&self, cell: Cell, scroll: f32, pan: f32) -> Option<Rect> {
        let (x0, x1) = match self.programme(cell) {
            Some(p) => (self.x_of(p.start_ms, pan).max(TIMELINE_X),
                self.x_of(p.end_ms, pan).min(TIMELINE_X + TIMELINE_W + SEAM)),
            None => (TIMELINE_X, TIMELINE_X + TIMELINE_W + SEAM),
        };
        let w = x1 - x0 - SEAM;
        (w > 0.0).then(|| Rect::new(x0, self.row_y(cell.channel, scroll), w, ROW_H))
    }

    fn detail_row(&self) -> Option<&Row> {
        let detail = self.detail.as_ref()?;
        self.lineup.iter().find(|row| row.channel.item.id == detail.channel_id)
    }

    fn detail_programme(&self) -> Option<&ProgrammeDetail> {
        self.detail.as_ref()?.programme.as_ref()
    }

    fn detail_playable(&self) -> bool {
        if self.detail_row().is_none_or(|row| row.movie.part.is_empty()) { return false; }
        let Some(programme) = self.detail_programme() else { return true };
        let now = self.read_unix_s * 1000 + self.age_ms();
        let start = programme.read_unix_s * 1000 + programme.programme.start_ms;
        let end = programme.read_unix_s * 1000 + programme.programme.end_ms;
        start <= now && now < end
    }

    fn detail_actions(&self) -> &[u32] {
        if self.detail_row().is_none() { &[] }
        else if self.detail_programme().is_some() {
            if self.detail_playable() { &[DETAIL_PLAY] } else { &[] }
        } else if self.binding.is_some() {
            if self.detail_playable() { &[DETAIL_PLAY, DETAIL_FAVORITE, DETAIL_MORE] } else { &[DETAIL_FAVORITE, DETAIL_MORE] }
        } else if self.detail_playable() { &[DETAIL_PLAY, DETAIL_FAVORITE] }
        else { &[DETAIL_FAVORITE] }
    }

    fn detail_programmes(&self) -> &[Programme] {
        if self.detail_programme().is_some() { return &[]; }
        self.detail_row().map_or(&[], |row|self.channel_schedule.programmes(&row.channel.item.id).unwrap_or(row.channel.programmes.as_slice()))
    }

    fn detail_clock(&self) -> i64 {
        self.detail_row().and_then(|row|self.channel_schedule.clock(&row.channel.item.id)).unwrap_or(self.read_unix_s)
    }

    fn programme_meta(&self)->Option<(String,String)> {
        let detail=self.detail_programme()?;let row=self.detail_row()?;
        let start=detail.read_unix_s+detail.programme.start_ms.div_euclid(1000);
        let end=detail.read_unix_s+detail.programme.end_ms.div_euclid(1000);
        let date=format!("{} {} - {}",crate::ui::fmt::date_of_day(start,false),crate::ui::fmt::time_of_day(start,crate::ui::fmt::local_offset_s(start)),crate::ui::fmt::time_of_day(end,crate::ui::fmt::local_offset_s(end)));
        let text=if row.channel.number.is_empty(){date}else{format!("{date}    CH {}",row.channel.number)};
        Some((text,row.movie.title.clone()))
    }

    fn detail_channel_rect(&self,measure:&dyn Measure)->Option<Rect>{
        let (meta,name)=self.programme_meta()?;
        let x=(623.0+measure.width_str(&meta,size::LABEL,false)+8.0).min(1620.0);
        let w=(measure.width_str(&name,size::HEADLINE,false)+10.0).min(1853.0-x);
        let y=175.0+if self.dvr.episode_line().is_some(){54.0}else{0.0};
        Some(Rect::new(x,y,w.max(40.0),44.0))
    }

    fn detail_program_index(&self, elem: u32) -> Option<usize> {
        let index = elem.checked_sub(DETAIL_PROGRAM_FIRST)? as usize;
        (index < self.detail_programmes().len()).then_some(index)
    }

    fn detail_program_rect(&self, index: usize, top: usize) -> Rect {
        Rect::new(663.0, DETAIL_PROGRAM_TOP+(index as f32-top as f32)*DETAIL_PROGRAM_PITCH, 1190.0, 100.0)
    }

    fn detail_action_rect(&self, elem: u32) -> Option<Rect> {
        if !self.detail_actions().contains(&elem) { return None; }
        let y=if self.detail_programme().is_some() { 236.0+if self.dvr.episode_line().is_some(){54.0}else{0.0} } else { 199.0 };
        Some(match elem {
            DETAIL_PLAY=>Rect::new(614.0,y,114.0,105.0),
            DETAIL_FAVORITE=>Rect::new(730.0,y,75.0,105.0),
            _=>Rect::new(826.0,y,75.0,105.0),
        })
    }

    fn refresh_recording<H:AppLike>(&mut self,fx:&mut Effects<'_,H>){
        if let Some(id)=self.detail_programme().map(|detail|detail.programme.id.clone()) { self.dvr.open(self.sid,self.binding,&id,fx); }
        else {self.dvr.close();}
    }

    fn open_detail<H: AppLike>(&mut self, channel: usize, programme: Option<usize>, fx: &mut Effects<'_, H>) {
        let Some(row) = self.rows.get(channel) else { return };
        let programme = programme.and_then(|index| row.channel.programmes.get(index)).map(|programme| ProgrammeDetail {
            programme: programme.clone(), read_unix_s: self.read_unix_s,
        });
        self.linked_details.clear();self.channel_schedule.close();
        let return_time = programme.as_ref().map(|detail| detail.read_unix_s * 1000 + detail.programme.start_ms);
        self.detail = Some(DetailSelection { channel_id: row.channel.item.id.clone(), programme,
            returning_to_channel: false, return_time, programme_index: 0,return_program:None });
        self.detail_top = 0;
        self.restore = None;
        self.jump = None;
        if let Some(detail)=self.detail.as_ref().filter(|detail|detail.programme.is_none()){self.channel_schedule.open(self.sid,self.binding,&detail.channel_id,fx);}
        self.refresh_recording(fx);
        fx.invalidate(Provenance::Input);
    }

    fn open_recommended<H: AppLike>(&mut self, elem:u32, fx:&mut Effects<'_,H>) {
        let Some((card,read_unix_s))=self.programs.pick(elem) else {return};
        if !self.lineup.iter().any(|row|row.channel.item.id==card.channel_id) { return; }
        self.linked_details.clear();self.channel_schedule.close();
        self.detail=Some(DetailSelection { channel_id:card.channel_id.clone(),programme:Some(ProgrammeDetail{programme:card.programme.clone(),read_unix_s}),
            returning_to_channel:false,return_time:None,programme_index:0,return_program:Some(elem) });
        self.detail_top=0;
        self.restore=None;
        self.jump=None;
        self.refresh_recording(fx);
        fx.invalidate(Provenance::Input);
    }

    fn open_detail_programme<H: AppLike>(&mut self, index: usize, fx: &mut Effects<'_, H>) {
        let Some(programme) = self.detail_programmes().get(index).cloned() else { return };
        let read_unix_s=self.detail_clock();
        let Some(detail) = self.detail.as_mut() else { return };
        detail.programme = Some(ProgrammeDetail { programme, read_unix_s });
        detail.returning_to_channel = true;
        detail.programme_index = index;
        self.restore = None;
        self.refresh_recording(fx);
        fx.invalidate(Provenance::Input);
    }

    fn open_channel_link<H:AppLike>(&mut self,fx:&mut Effects<'_,H>){
        if self.detail_programme().is_none()||self.detail_row().is_none(){return;}
        let Some(previous)=self.detail.take()else{return};
        let channel=previous.channel_id.clone();
        self.linked_details.push((previous,self.detail_top));
        self.detail=Some(DetailSelection{channel_id:channel.clone(),programme:None,returning_to_channel:false,return_time:None,programme_index:0,return_program:None});
        self.detail_top=0;self.restore=Some(if self.detail_playable(){DETAIL_PLAY}else{DETAIL_FAVORITE});
        self.channel_schedule.open(self.sid,self.binding,&channel,fx);
        self.refresh_recording(fx);fx.invalidate(Provenance::Input);
    }

    fn restore_recording_editor<H:AppLike>(&mut self,fx:&mut Effects<'_,H>){
        if let Some(origin)=self.dvr_browser.pending(){self.restore=Some(origin);self.dvr_browser.clear_pending(origin);}
        self.refresh_recording(fx);
    }

    fn back<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.programs.back_editor(self.sid,self.binding,fx){return;}
        if self.guide_settings.editing(){self.guide_settings.close(self.sid,self.binding,fx);if !self.guide_settings.editing(){self.restore=Some(guide_settings::MORE);self.show();}return;}
        let editing=self.dvr_browser.editor_open();
        if (self.view.dvr().is_some()||editing)&&self.dvr_browser.back(fx){
            if editing&&!self.dvr_browser.editor_open()&&self.detail.is_some(){self.restore_recording_editor(fx);}
            return;
        }
        if self.channel_filter.take().is_some() {
            self.restore = Some(SHOW_FAVOURITES);
            fx.invalidate(Provenance::Input);
            return;
        }
        if let Some(origin)=self.dvr.confirm_origin(){self.dvr.back(fx);self.restore=Some(origin);return;}
        let Some(detail) = self.detail.as_mut() else {
            if self.view==Show::Programs {
                if let Some(origin)=self.programs.close(){self.restore=Some(origin);fx.invalidate(Provenance::Input);return;}
            }
            fx.push(Fx::App(AppFx::Content(ContentReq::Back)));
            return;
        };
        self.dvr.close();
        if detail.returning_to_channel {
            let previous = detail.programme.take().map(|detail| detail.programme.id);
            let index = detail.programme_index;
            detail.returning_to_channel = false;
            let programmes = self.detail_programmes();
            let actual = previous.as_deref().filter(|id| !id.is_empty()).and_then(|id| programmes.iter().position(|programme| programme.id == id));
            self.restore = (!programmes.is_empty()).then(|| DETAIL_PROGRAM_FIRST + actual.unwrap_or(index.min(programmes.len()-1)) as u32);
        } else if let Some((previous,top))=self.linked_details.pop(){
            self.detail=Some(previous);self.detail_top=top;self.restore=Some(DETAIL_CHANNEL_LINK);
            self.refresh_recording(fx);
        } else {
            let detail = self.detail.take().expect("detail is open");
            self.channel_schedule.close();
            if let Some(origin)=detail.return_program {
                self.restore=detail.programme.as_ref().and_then(|programme|self.programs.find(origin,&programme.programme.id));
                fx.invalidate(Provenance::Input);
                return;
            }
            if let Some(channel) = self.rows.iter().position(|row| row.channel.item.id == detail.channel_id) {
                self.restore = Some(match self.view {
                    Show::Programs => self.programs.first().unwrap_or(SHOW_PROGRAMS),
                    Show::Channels => Self::row_elem(channel),
                    Show::Guide => if detail.return_time.is_none(){Self::row_elem(channel)}else{self.elem(self.landing(channel, detail.return_time.map_or(self.age_ms(), |at| at-self.read_unix_s*1000)))},
                    _=>self.tab_key(),
                });
            }
        }
        fx.invalidate(Provenance::Input);
    }

    fn activate_detail<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        match elem {
            DETAIL_CHANNEL_LINK=>self.open_channel_link(fx),
            DETAIL_PLAY if self.detail_playable() => {
                if let Some(row) = self.detail_row() {
                    fx.push(Fx::App(AppFx::Content(ContentReq::Play { play: PlayIntent::Movie(row.movie.clone()), resume_ns: 0, tracks: None })));
                }
            }
            DETAIL_FAVORITE if self.detail_programme().is_none() => {
                if let Some(at) = self.detail_row().map(|row| row.at) { self.toggle_lineup_favourite(at, fx); }
            }
            DETAIL_MORE if self.detail_programme().is_none() => {
                if let (Some(row), Some(binding)) = (self.detail_row(), self.binding) {
                    fx.push(Fx::App(AppFx::Content(ContentReq::LiveChannelMenu { key: row.movie.rk.clone(), binding })));
                }
            }
            _ => if let Some(index) = self.detail_program_index(elem) { self.open_detail_programme(index, fx); },
        }
    }

    fn activate<H: AppLike>(&mut self, elem: u32, focus: &FocusRead<u32>, fx: &mut Effects<'_, H>) {
        if self.programs.editor_title().is_some(){if elem==BACK{self.back(fx);}else{self.programs.activate(elem,self.sid,self.binding,fx);}return;}
        if self.guide_settings.editing(){if elem==BACK{self.back(fx);}else{self.guide_settings.activate(elem);fx.invalidate(Provenance::Input);}return;}
        if self.dvr_browser.editor_open(){if elem==BACK{self.back(fx);}else{self.dvr_browser.activate(elem,fx);}return;}
        if let Some(expanded) = self.channel_filter {
            match elem {
                channel_filter::HEADING => { self.channel_filter=Some(!expanded); self.restore=Some(channel_filter::HEADING); }
                channel_filter::FAVOURITE if expanded => self.filter(!self.favourites_only,fx),
                _ => {}
            }
            fx.invalidate(Provenance::Input);
            return;
        }
        if let Some(origin)=self.dvr.confirm_origin(){self.dvr.activate(elem,fx);if !self.dvr.confirming(){self.restore=Some(origin);}return;}
        if elem == BACK { self.back(fx); return; }
        let request = match elem {
            HOME => Some(ContentReq::MainTab(HomeTab::Home)),
            SEARCH => Some(ContentReq::MainTab(HomeTab::Search)),
            ACCOUNT => Some(ContentReq::Account),
            GROUP => Some(ContentReq::SyncPlayOpen),
            PLAYER => Some(ContentReq::MusicShow),
            _ => None,
        };
        if let Some(request) = request {
            fx.push(Fx::App(AppFx::Content(request)));
            return;
        }
        if self.detail.is_some() {
            if let Some((kind,id))=self.dvr.settings_target(elem){self.dvr_browser.open_editor(kind,id,elem,false,fx);return;}
            if !self.dvr.activate(elem,fx){self.activate_detail(elem,fx);}
            return;
        }
        match elem {
            CHANNEL_PREVIOUS | CHANNEL_NEXT | CHANNEL_PREVIOUS_BOTTOM | CHANNEL_NEXT_BOTTOM => return self.turn_channel_page(elem, fx),
            RETRY => return self.request(fx),
            SHOW_PROGRAMS => return self.switch(Show::Programs, focus, fx),
            guide_settings::MORE if self.view==Show::Guide=>{self.guide_settings.open();self.restore=Some(self.guide_settings.selected());fx.invalidate(Provenance::Input);return;}
            SHOW_CHANNELS => return self.switch(Show::Channels, focus, fx),
            SHOW_GUIDE => return self.switch(Show::Guide, focus, fx),
            SHOW_RECORDINGS=>return self.switch(Show::Recordings,focus,fx),
            SHOW_SCHEDULE=>return self.switch(Show::Schedule,focus,fx),
            SHOW_SERIES=>return self.switch(Show::Series,focus,fx),
            SHOW_FAVOURITES if self.view == Show::Channels => { self.channel_filter=Some(false); self.restore=Some(channel_filter::HEADING); fx.invalidate(Provenance::Input); return; }
            SHOW_FAVOURITES => return self.filter(!self.favourites_only, fx),
            _ => {}
        }
        if self.view==Show::Guide&&self.guide_dates.index(elem).is_some(){
            self.guide_dates.select(elem,self.sid,self.binding,fx);
            self.show();
            self.scroll=crate::ui::Spring::at(0.0);
            self.pan=crate::ui::Spring::at(0.0);
            if !self.rows.is_empty(){fx.remember(GUIDE,self.elem(self.landing(0,self.age_ms())));}
            return;
        }
        match self.view {
            Show::Programs => if !self.programs.activate(elem,self.sid,self.binding,fx) { self.open_recommended(elem,fx); },
            Show::Channels => if let Some(channel) = self.row_of(elem) { self.open_detail(channel, None, fx); },
            Show::Guide => if let Some(channel)=self.row_of(elem){self.open_detail(channel,None,fx);}else if let Some(cell) = self.cell(elem) { self.open_detail(cell.channel, cell.programme, fx); },
            _=>self.dvr_browser.activate(elem,fx),
        }
    }

    /// Stock guide channel row: number and contained station artwork. A channel header is
    /// itself a remote-focusable link to that exact channel.
    fn draw_channel(&self,p:Painter,channel:usize,focused:bool,measure:&dyn Measure)->Rect{
        let row=&self.rows[channel];
        let rect=Rect::new(GUIDE_LEFT,self.row_y(channel,self.scroll.pos),TIMELINE_X-GUIDE_LEFT,ROW_H);
        let ground=if focused{theme::stock_accent()}else{theme::stock_page()};
        p.rrect(rect,0.0,0.0,ground);
        let ink=if focused{theme::TINT_WHITE}else{theme::stock_text()};
        let number=measure.fit_line(&row.channel.number,120.0,size::HEADLINE,false);
        Label::new(number.as_ptr(),size::HEADLINE,ink).draw(p,Rect::new(rect.x+30.0,rect.y,120.0,rect.h));
        let art=Rect::new(TIMELINE_X-56.0,rect.y+12.0,37.0,55.0);
        if !row.movie.thumb.is_empty(){
            widgets::card(p,art,Art::Jellyfin{sid:self.sid.raw(),key:&row.movie.thumb,res:(37,55),title:&row.movie.title,
                fallback:widgets::JellyfinCard::Media{icon:Some(Icon::LibraryLiveTv),watched:false}},0.0,false,1.0,0.0);
        }else{
            let label=measure.fit_line(&row.movie.title,127.0,size::CAPTION,false);
            Label::new(label.as_ptr(),size::CAPTION,ink).draw(p,Rect::new(rect.x+82.0,rect.y,130.0,rect.h));
        }
        p.rrect(Rect::new(rect.x,rect.y+rect.h-1.0,rect.w,1.0),0.0,0.0,theme::stock_panel());
        rect
    }

    fn draw_channel_card(&self, p: Painter, channel: usize, focused: bool, measure: &dyn Measure) -> Rect {
        let row = &self.rows[channel];
        let rect = self.list_rect(channel, self.list_scroll.pos);
        if focused {
            p.rrect(rect.inset(-7.0), LIST_RADIUS + 7.0, LIST_RADIUS + 7.0, theme::stock_accent());
        }
        p.rrect(rect, LIST_RADIUS, LIST_RADIUS, theme::stock_panel());
        let art = Rect::new(rect.x + 13.0, rect.y + 13.0, 240.0, 240.0);
        if !widgets::draw_contained_art(p, art, row.movie.sid.raw(), &row.movie.thumb, 0.0) {
            crate::ui::icons::draw(p, Icon::LibraryLiveTv, Rect::new(art.cx()-50.0,art.cy()-50.0,100.0,100.0), theme::JELLYFIN_CARD_ICON);
        }
        let name = if row.channel.number.is_empty() { row.movie.title.clone() }
            else { format!("{} {}", row.channel.number, row.movie.title) };
        let current = row.channel.on_at(self.age_ms());
        let times = current.map_or_else(String::new, |programme| format!("{} - {}", self.clock(programme.start_ms), self.clock(programme.end_ms)));
        let mut title_width = rect.w - 64.0;
        if row.channel.favourite {
            title_width -= 24.0;
            crate::ui::icons::draw(p, Icon::Star, Rect::new(rect.x+rect.w-43.0,rect.y+273.0,24.0,24.0), theme::stock_text());
        }
        for (index, (text, width)) in [(name.as_str(), title_width), (current.map_or("", |p| p.name.as_str()), rect.w-64.0), (times.as_str(), rect.w-45.0)].into_iter().enumerate() {
            let size = if index == 0 { size::LABEL } else { size::CAPTION };
            let text = measure.fit_line(text, width, size, false);
            Label::new(text.as_ptr(), size, if index == 0 { theme::stock_text() } else { theme::stock_caption() }).h(HAlign::Left)
                .draw(p, Rect::new(rect.x+32.0,rect.y+262.0+index as f32*31.0,width,42.0));
        }
        rect
    }

    /// Draw the native stock Guide programme cell without a secondary time label.
    fn draw_cell(&self,p:Painter,cell:Cell,focused:bool,_press:f32,measure:&dyn Measure)->Option<Rect>{
        use crate::jf::livetv::guide_options::Category;
        let rect=self.cell_rect(cell,self.scroll.pos,self.pan.pos)?;
        let programme=self.programme(cell);
        let settings=self.guide_settings.settings();
        let visible=programme.is_none_or(|item|self.guide_settings.show_programme(item.flags));
        let airing=programme.is_some_and(|item|item.start_ms<=self.age_ms()&&item.end_ms>self.age_ms());
        let category=programme.map_or(Category::Other,|item|item.flags.category);
        let colored=if visible&&settings.colors{match category{
            Category::Sports=>theme::JELLYFIN_GUIDE_SPORTS,Category::Movie=>theme::JELLYFIN_GUIDE_MOVIE,
            Category::Kids=>theme::JELLYFIN_GUIDE_KIDS,Category::News=>theme::JELLYFIN_GUIDE_NEWS,
            _=>theme::stock_page()}}else{theme::stock_page()};
        let fill=if focused{theme::stock_accent()}else if airing{theme::stock_panel()}else{colored};
        p.rrect(rect,0.0,0.0,fill);
        let ink=if focused{theme::TINT_WHITE}else{theme::stock_text()};
        if visible&&rect.w>2.0*CELL_PAD{
            let name=programme.map_or(msg::jellyfin_livetv_nothing_on(),|item|item.name.as_str());
            let mut badges=Vec::new();
            if let Some(item)=programme{
                let flags=item.flags;
                if flags.live&&settings.live{badges.push(msg::jellyfin_livetv_guide_live());}
                else if flags.premiere&&settings.premiere{badges.push(msg::jellyfin_livetv_guide_premiere());}
                else if flags.series&&!flags.repeat&&settings.new{badges.push(msg::jellyfin_livetv_guide_new());}
                else if flags.series&&flags.repeat&&settings.repeat{badges.push(msg::jellyfin_livetv_guide_repeat());}
                if flags.hd&&settings.hd{badges.push(msg::jellyfin_livetv_guide_hd());}
            }
            let available=rect.w-2.0*CELL_PAD;
            let name_width=measure.width_str(name,size::LABEL,false).min(available);
            let label=measure.fit_line(name,available,size::LABEL,false);
            Label::new(label.as_ptr(),size::LABEL,ink).draw(p,Rect::new(rect.x+CELL_PAD,rect.y,available,rect.h));
            let mut x=rect.x+CELL_PAD+name_width+14.0;
            for badge in badges{
                let badge_width=measure.width_str(badge,size::CAPTION,false)+18.0;
                if x+badge_width>rect.x+rect.w-CELL_PAD{break;}
                let badge_rect=Rect::new(x,rect.cy()-16.0,badge_width,32.0);
                p.rrect(badge_rect,4.0,4.0,theme::JELLYFIN_GUIDE_INDICATOR);
                let text=measure.fit_line(badge,badge_width-8.0,size::CAPTION,false);
                Label::new(text.as_ptr(),size::CAPTION,theme::TINT_WHITE).h(HAlign::Center).draw(p,badge_rect);
                x+=badge_width+8.0;
            }
        }
        p.rrect(Rect::new(rect.x,rect.y+rect.h-1.0,rect.w,1.0),0.0,0.0,theme::stock_panel());
        Some(rect)
    }

    /// The official guide prints the local time at each half-hour boundary.
    fn draw_axis(&self,p:Painter,measure:&dyn Measure){
        let origin=self.origin();
        let left=origin+(self.pan.pos*MINUTE_MS as f32) as i64;
        let mut mark=origin+(left-origin).div_euclid(HALF_HOUR_MS)*HALF_HOUR_MS;
        while mark<=left+WINDOW_MS+HALF_HOUR_MS{
            let x=self.x_of(mark,self.pan.pos);
            if x>=TIMELINE_X-1.0&&x<=SCR_W+MARK_W*0.5{
                let text=measure.fit_line(&self.clock(mark).to_lowercase(),MARK_W,size::HEADLINE,false);
                Label::new(text.as_ptr(),size::HEADLINE,theme::stock_text()).h(HAlign::Center)
                    .draw(p,Rect::new(x-MARK_W*0.5+13.0,AXIS_TOP,MARK_W,AXIS_H));
            }
            mark+=HALF_HOUR_MS;
        }
    }

    fn draw_header<H: MetadataLike + SyncPlayLike>(&self, f: &mut DrawFrame<'_, '_, H>) {
        let p = f.painter.alpha(f.page_alpha);
        let focused = f.focus.current.filter(|key| key.entry == self.entry).map(|key| key.elem);
        let keys = self.header_keys(f.cx);
        if self.dvr_browser.editor_open()||self.guide_settings.editing()||self.programs.editor_title().is_some(){
            let frame=Rect::new(0.0,0.0,1920.0,129.0);
            let title=if self.guide_settings.editing(){msg::jellyfin_livetv_guide_settings()}else if let Some(title)=self.programs.editor_title(){title}else{self.dvr_browser.title().unwrap_or_default()};
            widgets::draw_tv_page_header(p,f.measure,frame,title,Rect::new(112.0,0.0,1600.0,129.0),size::HEADLINE);
            let rect=Rect::new(22.0,28.0,75.0,75.0);
            crate::ui::icons::draw(p,Icon::BackArrow,Rect::new(40.0,47.0,38.0,38.0),if focused==Some(BACK){theme::stock_accent()}else{theme::stock_header_ink()});
            if f.records_stops()&&!self.dvr_browser.confirming(){f.stop(p,Stop{key:self.key(BACK),rect,rest_rect:rect,clip:frame,hover:Hover::Focus,activate:Activate::Direct});}
            return;
        }
        let tabs = self.header_tabs(f.cx);
        if self.detail.is_none() {
            if let Some(title)=if self.view.dvr().is_some(){self.dvr_browser.title()}else{self.programs.listing_label()}{
                widgets::draw_tv_page_header(p,f.measure,HEADER_FRAME,title,Rect::new(219.0,0.0,800.0,117.0),size::HEADLINE);
            }else{
            widgets::draw_tv_page_header(p, f.measure, HEADER_FRAME, msg::widgets_player_live_tv(),
                Rect::new(219.0, 0.0, Self::header_track(f.cx).x - 219.0, HEADER_FRAME.h), size::HEADLINE);
            tabs.draw(p, f.measure, &Self::header_labels(), self.tab_index(),
                focused.and_then(|elem| TAB_KEYS.iter().position(|key| *key == elem)));
            }
        }
        for (elem, icon) in [(BACK, Icon::BackArrow), (HOME, Icon::Home), (GROUP, Icon::SyncPlayGroup)] {
            if let Some(frame) = self.header_rect(elem, f.cx) {
                let active = focused == Some(elem) || (elem == GROUP && H::syncplay(f.cx).member.is_some());
                crate::ui::icons::draw(p, icon, Rect::new(frame.cx()-19.0, frame.cy()-19.0, 38.0, 38.0),
                    if active { theme::stock_accent() } else { if self.detail.is_some() { theme::stock_text() } else { theme::stock_header_ink() } });
            }
        }
        if let Some(frame) = self.header_rect(PLAYER, f.cx) { widgets::TvLibraryChrome::draw_audio_player_with_ink(p, frame, focused == Some(PLAYER), if self.detail.is_some() { theme::stock_text() } else { theme::stock_header_ink() }); }
        widgets::TvLibraryChrome::draw_with_ink(H::detail_chrome(f.cx), p, [widgets::TvLibraryChrome::SEARCH_FRAME, widgets::TvLibraryChrome::ACCOUNT_FRAME, widgets::TvLibraryChrome::CLOCK_FRAME], [focused == Some(SEARCH), focused == Some(ACCOUNT)], 38.0, size::LABEL, if self.detail.is_some() { theme::stock_text() } else { theme::stock_header_ink() });
        if f.records_stops() && !self.dvr.confirming() {
            for elem in keys {
                let (rect, hover, clip) = if let Some(index) = TAB_KEYS.iter().position(|key| *key == elem) {
                    let Some((rect, hover)) = tabs.hit(index) else { continue; };
                    (rect, hover, Self::header_track(f.cx))
                } else {
                    (self.header_rect(elem, f.cx).expect("available header control"), Hover::Focus, HEADER_FRAME)
                };
                f.stop(p, Stop { key: self.key(elem), rect, rest_rect: rect, clip, hover, activate: Activate::Direct });
            }
        }
    }

    fn draw_detail<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>) {
        let p = f.painter.alpha(f.page_alpha);
        let Some(row) = self.detail_row() else {
            let text = f.measure.fit_line(msg::jellyfin_livetv_failed(), 1200.0, size::BODY, false);
            Label::new(text.as_ptr(), size::BODY, theme::stock_text()).draw(p, Rect::new(623.0,200.0,1200.0,80.0));
            return;
        };
        let focused = f.focus.current.filter(|key| key.entry == self.entry).map(|key| key.elem);
        let programme = self.detail_programme();
        let name = programme.map_or_else(|| if row.channel.number.is_empty() { row.movie.title.clone() }
            else { format!("{} {}",row.channel.number,row.movie.title) }, |detail| detail.programme.name.clone());
        let art = if programme.is_some() { Rect::new(96.0,113.0,480.0,480.0) } else { Rect::new(96.0,113.0,480.0,720.0) };
        let art_key = programme.map_or(row.movie.thumb.as_str(), |detail| detail.programme.thumb.as_str());
        p.rrect(art, 7.0, 7.0, theme::JELLYFIN_DETAIL_PLACEHOLDER);
        widgets::draw_contained_art(p, art, row.movie.sid.raw(), art_key, 7.0);
        let title_bold=programme.is_none()||!self.dvr.is_series();
        let title=f.measure.fit_line(&name,1200.0,size::DISPLAY,title_bold);
        let title=Label::new(title.as_ptr(),size::DISPLAY,theme::stock_text()).h(HAlign::Left);
        if title_bold{title.bold().draw(p,Rect::new(623.0,113.0,1200.0,65.0));}else{title.draw(p,Rect::new(623.0,113.0,1200.0,65.0));}
        for &elem in self.detail_actions() {
            let rect = self.detail_action_rect(elem).expect("available detail action");
            let active = focused == Some(elem);
            if elem == DETAIL_PLAY {
                p.rrect(rect, 7.0, 7.0, theme::stock_accent());
            } else if active {
                p.rrect(rect, 10.0, 10.0, theme::stock_accent());
            }
            let icon = match elem { DETAIL_PLAY=>Icon::Play, DETAIL_FAVORITE=>Icon::FavoriteHeart, _=>Icon::MoreVertical };
            let ink = if elem==DETAIL_PLAY || active { theme::TINT_WHITE }
                else if elem==DETAIL_FAVORITE && row.channel.favourite { theme::stock_accent() } else { theme::stock_text() };
            let side = if elem==DETAIL_MORE { 40.0 } else if active { 47.0 } else { 40.0 };
            crate::ui::icons::draw(p, icon, Rect::new(rect.cx()-side/2.0,rect.cy()-side/2.0,side,side),ink);
            if f.records_stops() && !self.dvr.confirming() { f.stop(p, Stop { key: self.key(elem), rect, rest_rect: rect, clip: Rect::FULL, hover: Hover::Focus, activate: Activate::Direct }); }
        }
        if let Some(detail) = programme {
            let item=&detail.programme;
            let episode=self.dvr.episode_line();
            let shift=if let Some(episode)=episode.as_ref(){
                let title=f.measure.fit_line(episode,1200.0,size::HEADLINE,true);
                Label::new(title.as_ptr(),size::HEADLINE,theme::stock_text()).bold().h(HAlign::Left).draw(p,Rect::new(623.0,183.0,1200.0,45.0));54.0
            }else{0.0};
            let overview_y=if !self.detail_playable()&&self.dvr.actions().is_empty(){326.0+shift}else{self.dvr.overview_y(self.detail_playable()).max(453.0+shift)};
            if let (Some((meta,name)),Some(link))=(self.programme_meta(),self.detail_channel_rect(f.measure)){
                let text=f.measure.fit_line(&meta,link.x-623.0-8.0,size::LABEL,false);
                Label::new(text.as_ptr(),size::LABEL,theme::stock_text()).h(HAlign::Left).draw(p,Rect::new(623.0,177.0+shift,link.x-623.0-8.0,48.0));
                let active=focused==Some(DETAIL_CHANNEL_LINK);
                if active{p.rrect(Rect::new(link.x,link.cy()-19.0,link.w,38.0),1.0,1.0,theme::stock_accent());}
                let font=if active{size::HEADLINE}else{size::LABEL};
                let title=f.measure.fit_line(&name,link.w-6.0,font,false);
                Label::new(title.as_ptr(),font,if active{theme::TINT_WHITE}else{theme::stock_text()}).h(HAlign::Center).draw(p,link);
                if f.records_stops()&&!self.dvr.confirming(){f.stop(p,Stop{key:self.key(DETAIL_CHANNEL_LINK),rect:link,rest_rect:link,clip:Rect::FULL,hover:Hover::Focus,activate:Activate::Press});}
            }
            TextView::new(&item.overview,size::LABEL,theme::stock_text()).with_measure(f.measure).max_lines(3)
                .draw(p,Rect::new(623.0,overview_y,1200.0,130.0));
            if !item.genres.is_empty() {
                let genre = f.measure.fit_line(msg::browse_library_genre(),180.0,size::LABEL,false);
                Label::new(genre.as_ptr(),size::LABEL,theme::stock_text()).h(HAlign::Left).draw(p,Rect::new(623.0,overview_y+129.0,180.0,48.0));
                let value=f.measure.fit_line(&item.genres.join(", "),1030.0,size::LABEL,true);
                Label::new(value.as_ptr(),size::LABEL,theme::stock_text()).bold().h(HAlign::Left).draw(p,Rect::new(807.0,overview_y+129.0,1030.0,48.0));
            }
            self.dvr.draw(self.entry,self.detail_playable(),f);
            self.dvr.draw_confirmation(self.entry,f);
            return;
        }
        let programmes=self.detail_programmes();
        if self.channel_schedule.failed()||self.channel_schedule.busy(){let status=if self.channel_schedule.failed(){msg::jellyfin_livetv_failed()}else{msg::jellyfin_livetv_loading()};let text=f.measure.fit_line(status,600.0,size::LABEL,false);Label::new(text.as_ptr(),size::LABEL,theme::stock_caption()).draw(p,Rect::new(663.0,376.0,600.0,50.0));}
        if programmes.is_empty() { return; }
        let start = self.detail_clock() + programmes[self.detail_top.min(programmes.len()-1)].start_ms.div_euclid(1000);
        let date = crate::ui::fmt::date_of_day(start,true);
        let date=f.measure.fit_line(&date,1190.0,size::DISPLAY,false);
        Label::new(date.as_ptr(),size::DISPLAY,theme::stock_text()).h(HAlign::Left).draw(p,Rect::new(663.0,432.0,1190.0,68.0));
        let _scope=f.clip(p,DETAIL_PROGRAM_CLIP);
        let clipped=p.clipped(DETAIL_PROGRAM_CLIP);
        for (index, item) in programmes.iter().enumerate().skip(self.detail_top).take(DETAIL_PROGRAM_ROWS+1) {
            let rect=self.detail_program_rect(index,self.detail_top);
            let elem=DETAIL_PROGRAM_FIRST+index as u32;
            if focused==Some(elem) { clipped.rrect(rect,8.0,8.0,theme::JELLYFIN_DIALOG_FOCUS); }
            let absolute=self.detail_clock()+item.start_ms.div_euclid(1000);let time=f.measure.fit_line(&crate::ui::fmt::time_of_day(absolute,crate::ui::fmt::local_offset_s(absolute)),rect.w-28.0,size::LABEL,false);
            Label::new(time.as_ptr(),size::LABEL,theme::stock_text()).h(HAlign::Left).draw(clipped,Rect::new(rect.x+15.0,rect.y+6.0,rect.w-28.0,40.0));
            let text=f.measure.fit_line(&item.name,rect.w-28.0,size::LABEL,false);
            Label::new(text.as_ptr(),size::LABEL,theme::stock_caption()).h(HAlign::Left).draw(clipped,Rect::new(rect.x+15.0,rect.y+42.0,rect.w-28.0,40.0));
            if f.records_stops() { f.stop(clipped,Stop { key:self.key(elem),rect,rest_rect:rect,clip:DETAIL_PROGRAM_CLIP,hover:Hover::Focus,activate:Activate::Press }); }
        }
    }

    /// The heading and the toolbar, then the view on show.
    fn draw_page<H: MetadataLike + SyncPlayLike>(&mut self, f: &mut DrawFrame<'_, '_, H>) {
        let focus_elem = f.focus.current.filter(|k| k.entry == self.entry).map(|k| k.elem);
        let p = f.painter.alpha(f.page_alpha);
        let width = SCR_W - 2.0 * MARGIN_X;
        self.draw_header(f);
        if self.programs.editor_title().is_some(){self.programs.draw(self.entry,self.sid.raw(),self.read_unix_s*1000+self.age_ms(),f);return;}
        if self.guide_settings.editing(){self.guide_settings.draw(self.entry,f);return;}
        if self.dvr_browser.editor_open(){self.dvr_browser.draw(f,self.entry);return;}
        if self.detail.is_some() { self.draw_detail(f); return; }
        if self.view.dvr().is_some(){ self.dvr_browser.draw(f,self.entry);return; }
        for &elem in self.tools() {
            let rect = self.tool_rect(elem, f.measure);
            let on = focus_elem == Some(elem);
            if elem==guide_settings::MORE{guide_settings::State::draw_tool(p,on);if f.records_stops(){f.stop(p,Stop{key:self.key(elem),rect,rest_rect:rect,clip:Rect::FULL,hover:Hover::Focus,activate:Activate::Press});}continue;}
            if matches!(elem, CHANNEL_PREVIOUS | CHANNEL_NEXT) { continue; }
            if self.view == Show::Channels && elem == SHOW_FAVOURITES {
                channel_filter::draw_tool(p, rect, on, self.favourites_only);
                if f.records_stops() { f.stop(p, Stop { key: self.key(elem), rect, rest_rect: rect, clip: Rect::FULL, hover: Hover::Focus, activate: Activate::Direct }); }
                continue;
            }
            let scale = if on { widgets::CTRL_FOCUS_SCALE * press_scale(f.press.scale) } else { 1.0 };
            let mut button = Button::new(Self::tool_label(elem).as_ptr(), size::BODY, rect)
                .palette(self.ground.palette()).focused(on).scale(scale);
            if self.tool_checked(elem) { button = button.icon(Icon::Check); }
            button.draw(&Env::inert(), p);
            if f.records_stops() { f.stop(p, Stop { key: self.key(elem), rect: rect.scaled(scale), rest_rect: rect,
                clip: Rect::FULL, hover: Hover::Focus, activate: Activate::Press }); }
        }
        if self.rows.is_empty() && !(self.view==Show::Channels && self.landed.is_some() && self.favourites_only) {
            let status=if self.view==Show::Guide&&self.guide_settings.failed(){msg::jellyfin_livetv_failed()}else if self.view==Show::Guide&&self.guide_settings.busy(){msg::jellyfin_livetv_loading()}else{self.status()};
            TextView::new(status, size::BODY, theme::TEXT_READING).with_measure(f.measure)
                .max_lines(3).draw(p, Rect::new(MARGIN_X, TITLE + space::MD, width, 160.0));
            return;
        }
        match self.view {
            Show::Programs => self.programs.draw(self.entry,self.sid.raw(),self.read_unix_s*1000+self.age_ms(),f),
            Show::Channels => self.draw_channels(f),
            Show::Guide => self.draw_guide(f),
            _=>{}
        }
    }

    /// The native television station-card grid, with bounded row composition.
    fn draw_channels<H: AppLike>(&mut self, f: &mut DrawFrame<'_, '_, H>) {
        let p = f.painter.alpha(f.page_alpha);
        let focused = f.focus.current.filter(|k| k.entry == self.entry).and_then(|k| self.row_of(k.elem));
        let start = if self.rows.is_empty() { 0 } else { self.channel_page_start + 1 };
        let total = self.channel_total();
        let count = msg::music_artist_range(&start.to_string(), &(self.channel_page_start + self.rows.len()).to_string(), &total.to_string());
        let count = f.measure.fit_line(&count, 320.0, size::LABEL, false);
        let frame = if self.channel_paged() { Rect::new(745.0,208.0,115.0,75.0) } else { Rect::new(742.0,208.0,320.0,75.0) };
        Label::new(count.as_ptr(), size::LABEL, theme::stock_text()).h(HAlign::Center).draw(p, frame);
        if self.channel_paged() {
            self.draw_channel_pager(f, p, CHANNEL_PREVIOUS, 0.0);
            self.draw_channel_pager(f, p, CHANNEL_NEXT, 0.0);
        }
        let _scope = f.clip(p, LIST_CLIP);
        let clipped = p.clipped(LIST_CLIP);
        let first = (self.list_scroll.pos / LIST_PITCH).floor().max(0.0) as usize * LIST_COLUMNS;
        for channel in first..(first + (LIST_ROWS + 2)*LIST_COLUMNS).min(self.rows.len()) {
            let rect = self.draw_channel_card(clipped, channel, focused == Some(channel), f.measure);
            if f.records_stops() {
                f.stop(clipped, Stop { key: self.key(Self::row_elem(channel)), rect, rest_rect: rect,
                    clip: LIST_CLIP, hover: Hover::Focus, activate: Activate::Press });
            }
        }
        let bottom = LIST_TOP + self.rows.len().div_ceil(LIST_COLUMNS) as f32 * LIST_PITCH - self.list_scroll.pos;
        if self.channel_paged() {
            if bottom + 5.28 < SCR_H {
                Label::new(count.as_ptr(), size::LABEL, theme::stock_text()).h(HAlign::Center)
                    .draw(clipped, Rect::new(800.0,bottom+5.28,115.0,75.08));
                self.draw_channel_pager(f, clipped, CHANNEL_PREVIOUS_BOTTOM, self.list_scroll.pos);
                self.draw_channel_pager(f, clipped, CHANNEL_NEXT_BOTTOM, self.list_scroll.pos);
            }
        } else if bottom < SCR_H - 70.0 {
            Label::new(count.as_ptr(), size::LABEL, theme::stock_text()).h(HAlign::Center)
                .draw(clipped, Rect::new(800.0,bottom,320.0,55.0));
        }
    }

    fn draw_channel_pager<H: AppLike>(&self, f: &mut DrawFrame<'_, '_, H>, painter: Painter, elem: u32, scroll: f32) {
        let rect = self.channel_pager_rect(elem, scroll);
        let key = self.key(elem);
        let enabled = self.channel_pager_enabled(elem);
        let focused = f.focus.current == Some(key);
        let ink = if enabled { theme::stock_text() } else { theme::dim(theme::stock_text(),0.35) };
        let side = if focused { 49.4 } else { 38.0 };
        let icon = if matches!(elem,CHANNEL_PREVIOUS | CHANNEL_PREVIOUS_BOTTOM) { Icon::BackArrow } else { Icon::ForwardArrow };
        icons::draw(painter,icon,Rect::new(rect.cx()-side*0.5,rect.cy()-side*0.5,side,side),ink);
        if enabled && f.records_stops() {
            let clip = if matches!(elem,CHANNEL_PREVIOUS_BOTTOM | CHANNEL_NEXT_BOTTOM) { LIST_CLIP } else { Rect::FULL };
            f.stop(painter,Stop { key,rect,rest_rect:rect,clip,hover:Hover::Focus,activate:Activate::Direct });
        }
    }

    /// Stock Guide date strip and timeline, with the station column retained as a focus target.
    fn draw_guide<H:AppLike>(&mut self,f:&mut DrawFrame<'_,'_,H>){
        let p=f.painter.alpha(f.page_alpha);
        self.guide_dates.draw(self.entry,f);
        self.draw_axis(p,f.measure);
        if self.guide_dates.failed()||self.guide_dates.busy()||self.guide_settings.failed()||self.guide_settings.busy(){
            let status=if self.guide_dates.failed()||self.guide_settings.failed(){msg::jellyfin_livetv_failed()}else{msg::jellyfin_livetv_loading()};
            let text=f.measure.fit_line(status,600.0,size::CAPTION,false);
            Label::new(text.as_ptr(),size::CAPTION,theme::stock_caption()).h(HAlign::Right).draw(p,Rect::new(1256.0,118.0,600.0,34.0));
        }
        let focused=self.focused(f.focus.current);
        let station=f.focus.current.filter(|key|key.entry==self.entry).and_then(|key|self.row_of(key.elem));
        let _scope=f.clip(p,ROWS_CLIP);
        let clipped=p.clipped(ROWS_CLIP);
        let first=(self.scroll.pos/ROW_PITCH).floor().max(0.0) as usize;
        for channel in first..(first+ROWS+2).min(self.rows.len()){
            let rect=self.draw_channel(clipped,channel,station==Some(channel),f.measure);
            if f.records_stops(){f.stop(clipped,Stop{key:self.key(Self::row_elem(channel)),rect,rest_rect:rect,clip:ROWS_CLIP,hover:Hover::Focus,activate:Activate::Press});}
            for cell in self.cells(channel){
                let Some(rect)=self.draw_cell(clipped,cell,focused==Some(cell),1.0,f.measure)else{continue};
                if f.records_stops(){f.stop(clipped,Stop{key:self.key(self.elem(cell)),rect,rest_rect:rect,clip:ROWS_CLIP,hover:Hover::Focus,activate:Activate::Press});}
            }
        }
    }

}

/// Each channel's number, in the page's order: what number entry types against.
fn numbers(rows: &[Row]) -> impl Iterator<Item = &str> + Clone { rows.iter().map(|row| row.channel.number.as_str()) }

impl<H: MetadataLike + SyncPlayLike> Machine<H> for LiveTvScreen {
    type Ev = ScreenEvent<H>;
    fn step(&mut self, ev: &Self::Ev, cx: &Cx<'_, H>, fx: &mut Effects<'_, H>) -> Handled {
        match ev {
            ScreenEvent::Mount => {self.request(fx);if let Some(tab)=self.view.dvr(){self.dvr_browser.open(tab,fx);}},
            ScreenEvent::Uncover => {
                let size = usize::from(crate::jf::store::current_display_preferences().library_page_size);
                if self.channel_page_size != size {
                    self.channel_page_size = size;
                    self.channel_page_start = 0;
                    self.show();
                    self.list_scroll = crate::ui::Spring::at(0.0);
                    fx.invalidate(Provenance::Input);
                }
            },
            ScreenEvent::App(crate::screens::registry::AppMsg::MediaDeleted { sid, key, binding }) if *sid == self.sid => {
                self.dvr_browser.media_deleted(key,*binding,fx);
            },
            ScreenEvent::Tick(t) => {
                let minute = self.age_ms() / MINUTE_MS;
                self.now = t.ms;
                self.poll(fx);
                if self.guide_dates.poll(self.sid,self.binding,fx)&&self.view==Show::Guide{self.show();self.scroll=crate::ui::Spring::at(0.0);self.pan=crate::ui::Spring::at(0.0);if !self.rows.is_empty(){fx.remember(GUIDE,self.elem(self.landing(0,self.age_ms())));}}
                let editing_guide=self.guide_settings.editing();
                let selected_guide=if self.view==Show::Guide&&!editing_guide{cx.focus.current.filter(|key|key.entry==self.entry).and_then(|key|{
                    if let Some(cell)=self.cell(key.elem){Some((self.rows[cell.channel].channel.item.id.clone(),Some(self.cursor(cell))))}
                    else{self.row_of(key.elem).map(|row|(self.rows[row].channel.item.id.clone(),None))}
                })}else{None};
                if self.guide_settings.poll(self.sid,self.binding,fx)&&self.view==Show::Guide{
                    self.show();
                    if editing_guide&&!self.guide_settings.editing(){self.restore=Some(guide_settings::MORE);}
                    else if let Some((id,time))=selected_guide{self.restore=self.rows.iter().position(|row|row.channel.item.id==id).map(|row|time.map_or_else(||Self::row_elem(row),|at|self.elem(self.landing(row,at)))).or(Some(guide_settings::MORE));}
                }
                self.programs.poll(self.sid,self.binding,fx);
                let selected_schedule=cx.focus.current.filter(|key|key.entry==self.entry).and_then(|key|self.detail_program_index(key.elem)).and_then(|index|self.detail_programmes().get(index)).map(|item|item.id.clone());
                if self.channel_schedule.poll(self.sid,self.binding,fx)&&self.detail_programme().is_none(){if let Some(id)=selected_schedule{if let Some(index)=self.detail_programmes().iter().position(|item|item.id==id){self.restore=Some(DETAIL_PROGRAM_FIRST+index as u32);}}}
                self.dvr.poll(t.ms,fx);
                let editing=self.dvr_browser.editor_open();
                self.dvr_browser.poll(fx);
                if editing&&!self.dvr_browser.editor_open()&&self.detail.is_some(){self.restore_recording_editor(fx);}
                if let Some(key)=cx.focus.current.filter(|key|key.entry==self.entry){self.dvr_browser.clear_pending(key.elem);}
                if self.view==Show::Programs && self.detail.is_none(){
                    if let Some(key)=cx.focus.current.filter(|key|key.entry==self.entry){self.programs.acknowledge(key.elem);}
                }
                self.detail_top = self.detail_top.min(self.detail_programmes().len().saturating_sub(1));
                if self.landed.is_some() && t.ms.wrapping_sub(self.answered) >= REFRESH_MS { self.request(fx); }
                // The clock moves the "now" rule and ends programmes: the page redraws each minute.
                if self.age_ms() / MINUTE_MS != minute { fx.invalidate(Provenance::Input); }
                let (scroll, pan) = self.targets(self.selection(&cx.focus));
                self.scroll.step(scroll, STYLE.k_scroll, t.dt());
                self.pan.step(pan, STYLE.k_scroll, t.dt());
                let list = self.list_target(self.list_selection(&cx.focus));
                self.list_scroll.step(list, STYLE.k_scroll, t.dt());
                if self.jump.is_some_and(|at| self.focused_channel(&cx.focus) == Some(at)) { self.jump = None; }
                if self.restore.is_some_and(|elem| cx.focus.current.is_some_and(|key| key.entry == self.entry && key.elem == elem)) { self.restore = None; }
                let open = self.typing.open();
                let step = self.typing.tick(t.ms, numbers(&self.lineup));
                self.take(step);
                self.poll_marks(fx);
                if open != self.typing.open() { fx.invalidate(Provenance::Input); }
                if (self.scroll.pos - scroll).abs() > 0.25 || self.scroll.vel.abs() > 0.5
                    || (self.pan.pos - pan).abs() > 0.01 || self.pan.vel.abs() > 0.05
                    || (self.list_scroll.pos - list).abs() > 0.25 || self.list_scroll.vel.abs() > 0.5 {
                    fx.note(PresentEvent::Motion);
                }
            }
            ScreenEvent::Activate(key) => self.activate(*key, &cx.focus, fx),
            ScreenEvent::PressCommit(_) => {
                if let Some(key) = cx.focus.current.filter(|k| k.entry == self.entry) {
                    self.activate(key.elem, &cx.focus, fx);
                }
            }
            ScreenEvent::FocusMoved { to, .. } => {
                if self.view==Show::Programs && self.detail.is_none() { self.programs.focus(to.elem); }
                if self.view==Show::Guide {self.guide_dates.focus(to.elem);self.guide_settings.focus(to.elem);}
                if self.view.dvr().is_some()||self.dvr_browser.editor_open(){self.dvr_browser.focus(to.elem);}
                if self.detail.is_some() {
                    if let Some(index) = self.detail_program_index(to.elem) {
                        self.detail_top = index.saturating_sub(DETAIL_PROGRAM_ROWS-1).max(self.detail_top.min(index));
                    }
                }
                fx.invalidate(Provenance::Input);
            }
            ScreenEvent::PressHold(_) if self.programs.editor_title().is_some()||self.guide_settings.editing()||self.channel_filter.is_some()||self.view.dvr().is_some()||self.dvr_browser.editor_open() => return Handled::Yes,
            ScreenEvent::PressHold(_) => match self.focused_channel(&cx.focus) {
                Some(channel) => self.toggle_favourite(channel, fx),
                None => return Handled::No,
            },
            ScreenEvent::Input(input) => match &input.kind {
                kind if self.dvr_browser.input(kind,fx)=>{},
                InputKind::Key { key: key @ (Key::Left | Key::Right), edge:Edge::Down, .. } if self.dvr_browser.editor_open() && cx.focus.current.is_some_and(|focus|self.dvr_browser.adjust(focus.elem,if *key==Key::Left{-1}else{1},fx))=>{},
                InputKind::Key { key, sym, edge, .. } if self.programs.editor_title().is_none() && !self.guide_settings.editing() && self.channel_filter.is_none() && self.view.dvr().is_none() && !self.dvr_browser.editor_open() && self.number_key(*key, *sym, *edge, &cx.focus) => {
                    fx.invalidate(Provenance::Input);
                }
                InputKind::Key { key: Key::Back, edge: Edge::Down, .. } => {
                    self.back(fx);
                }
                _ => return Handled::No,
            },
            _ => return Handled::No,
        }
        Handled::Yes
    }
}

impl<H: MetadataLike + SyncPlayLike> Focusable<H> for LiveTvScreen {
    fn groups(&self, cx: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        if let Some(expanded) = self.channel_filter {
            out.push(GroupSpec { id:FILTER_GROUP, kind: GroupKind::Free, seat: Seat::Projected, reachable:AxisMask::BOTH, edge:[EdgeRule::Stop;4], extent:channel_filter::frame(expanded), len:if expanded {2}else{1}, elem:ElemKind::Control });
            return;
        }
        if self.dvr_browser.confirming(){out.push(GroupSpec{id:DVR_BROWSER,kind:GroupKind::Row{wrap:false},seat:Seat::Projected,reachable:AxisMask::BOTH,edge:[EdgeRule::Stop;4],extent:dvr_browser::CLIP,len:2,elem:ElemKind::Control});return;}
        if self.dvr.confirming(){out.push(GroupSpec{id:DVR_CONFIRM,kind:GroupKind::Row{wrap:false},seat:Seat::Projected,reachable:AxisMask::BOTH,edge:[EdgeRule::Stop;4],extent:dvr::CONFIRM_FRAME,len:2,elem:ElemKind::Control});return;}
        out.push(GroupSpec { id: CHROME, kind: GroupKind::Row { wrap: false }, seat: Seat::Projected,
            reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4], extent: HEADER_FRAME,
            len: self.header_keys(cx).len(), elem: ElemKind::Control });
        if self.guide_settings.editing(){out.push(GroupSpec{id:GUIDE_SETTINGS,kind:GroupKind::Free,seat:Seat::Remembered,reachable:AxisMask::BOTH,edge:[EdgeRule::Stop;4],extent:guide_settings::CLIP,len:guide_settings::COUNT,elem:ElemKind::Control});return;}
        if self.dvr_browser.editor_open(){
            if self.dvr_browser.count()>0{out.push(GroupSpec{id:DVR_BROWSER,kind:GroupKind::Free,seat:Seat::Remembered,reachable:AxisMask::BOTH,edge:[EdgeRule::Stop;4],extent:dvr_browser::CLIP,len:self.dvr_browser.count(),elem:ElemKind::Control});}
            return;
        }
        if self.detail.is_some() {
            if self.detail_programme().is_some(){out.push(GroupSpec{id:DETAIL_CHANNEL_GROUP,kind:GroupKind::Row{wrap:false},seat:Seat::Projected,reachable:AxisMask::BOTH,edge:[EdgeRule::Stop;4],extent:self.detail_channel_rect(cx.measure).unwrap_or(Rect::FULL),len:1,elem:ElemKind::Control});}
            if !self.detail_actions().is_empty() {
                out.push(GroupSpec { id: DETAIL_ACTIONS, kind: GroupKind::Row { wrap: false }, seat: Seat::Projected,
                    reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4], extent: Rect::new(614.0,199.0,if self.detail_actions().contains(&DETAIL_MORE){287.0}else{192.0},142.0),
                    len: self.detail_actions().len(), elem: ElemKind::Control });
            }
            if !self.dvr.actions().is_empty(){out.push(GroupSpec{id:DVR_ACTIONS,kind:GroupKind::Free,seat:Seat::Projected,reachable:AxisMask::BOTH,edge:[EdgeRule::Stop;4],extent:dvr::ACTION_FRAME,len:self.dvr.actions().len(),elem:ElemKind::Control});}
            if !self.detail_programmes().is_empty() {
                out.push(GroupSpec { id: DETAIL_PROGRAMS, kind: GroupKind::Free, seat: Seat::Remembered,
                    reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4], extent: DETAIL_PROGRAM_CLIP,
                    len: self.detail_programmes().len(), elem: ElemKind::Card });
            }
            return;
        }
        if self.view==Show::Guide&&self.guide_dates.len()>0{out.push(GroupSpec{id:GUIDE_DATES,kind:GroupKind::Row{wrap:false},seat:Seat::Remembered,reachable:AxisMask::BOTH,edge:[EdgeRule::Stop;4],extent:guide_dates::FRAME,len:self.guide_dates.len(),elem:ElemKind::Control});}
        if !self.tools().is_empty() {
            // Content actions remain separate from page navigation and the channel content.
            out.push(GroupSpec { id: TOOLS, kind: GroupKind::Row { wrap: false }, seat: Seat::Projected,
                reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4], extent: self.tools_extent(cx.measure),
                len: self.tools().len(), elem: ElemKind::Control });
        }
        let bottom = self.bottom_channel_controls();
        if !bottom.is_empty() {
            let y = self.channel_pager_rect(CHANNEL_PREVIOUS_BOTTOM,self.list_scroll.pos).y;
            out.push(GroupSpec { id: CHANNEL_PAGER, kind: GroupKind::Row { wrap: false }, seat: Seat::Projected,
                reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4], extent: Rect::new(922.89,y,165.78,75.08), len: bottom.len(), elem: ElemKind::Control });
        }
        match self.content() {
            Some(DVR_BROWSER)=>out.push(GroupSpec{id:DVR_BROWSER,kind:GroupKind::Free,seat:Seat::Remembered,reachable:AxisMask::BOTH,edge:[EdgeRule::Stop;4],extent:dvr_browser::CLIP,len:self.dvr_browser.count(),elem:ElemKind::Control}),
            Some(PROGRAMS) => out.push(GroupSpec { id:PROGRAMS,kind:GroupKind::Free,seat:Seat::Remembered,reachable:AxisMask::BOTH,edge:[EdgeRule::Stop;4],extent:programs::CLIP,len:self.programs.count(),elem:ElemKind::Card }),
            Some(GUIDE) => out.push(GroupSpec { id: GUIDE, kind: GroupKind::Free, seat: Seat::Remembered,
                reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4],
                extent: Rect::new(MARGIN_X, ROWS_TOP, SCR_W - 2.0 * MARGIN_X, ROWS as f32 * ROW_PITCH),
                len: self.rows.len(), elem: ElemKind::Card }),
            Some(_) => out.push(GroupSpec { id: LIST, kind: GroupKind::Free, seat: Seat::Remembered,
                reachable: AxisMask::BOTH, edge: [EdgeRule::Stop; 4],
                extent: Rect::new(LIST_X, LIST_TOP, LIST_X_PITCH * LIST_COLUMNS as f32, LIST_ROWS as f32 * LIST_PITCH),
                len: self.rows.len(), elem: ElemKind::Card }),
            None => {}
        }
    }
    fn group_of(&self, key: &u32, cx: &Cx<'_, H>) -> Option<GroupId> {
        if self.channel_filter.is_some() || self.dvr.confirming()||self.dvr_browser.confirming(){return self.group(*key);}
        if self.header_rect(*key, cx).is_some() { Some(CHROME) } else { self.group(*key) }
    }
    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, cx: &Cx<'_, H>) -> Step<u32> {
        if self.guide_settings.editing(){if self.guide_settings.contains(key.elem){let next=match dir{Dir::Up=>key.elem.checked_sub(1),Dir::Down=>key.elem.checked_add(1),_=>None};return next.filter(|elem|self.guide_settings.contains(*elem)).map_or(Step::Edge,|elem|Step::Move(self.key(elem)));}return Step::Edge;}
        if let Some(expanded) = self.channel_filter {
            return match (key.elem,dir,expanded) {
                (channel_filter::HEADING,Dir::Down,true)=>Step::Move(self.key(channel_filter::FAVOURITE)),
                (channel_filter::FAVOURITE,Dir::Up,true)=>Step::Move(self.key(channel_filter::HEADING)),
                _=>Step::Edge,
            };
        }
        if self.dvr_browser.confirming(){return self.dvr_browser.neighbour(key.elem,dir).map_or(Step::Edge,|elem|Step::Move(self.key(elem)));}
        if self.dvr.confirming(){return match (key.elem,dir){(dvr::KEEP,Dir::Right)=>Step::Move(self.key(dvr::CANCEL)),(dvr::CANCEL,Dir::Left)=>Step::Move(self.key(dvr::KEEP)),_=>Step::Edge};}
        let header = self.header_keys(cx);
        if let Some(index) = header.iter().position(|&elem| elem == key.elem) {
            let next = match dir { Dir::Left => index.checked_sub(1), Dir::Right => (index + 1 < header.len()).then_some(index + 1), _ => None };
            return next.map_or(Step::Edge, |index| Step::Move(self.key(header[index])));
        }
        if self.dvr_browser.editor_open(){return self.dvr_browser.neighbour(key.elem,dir).map_or(Step::Edge,|elem|Step::Move(self.key(elem)));}
        if self.detail.is_some() {
            let recording=self.dvr.actions();
            if recording.contains(&key.elem){
                let next=match (key.elem,dir){
                    (dvr::RECORD,Dir::Right)=>Some(dvr::SINGLE_SETTINGS),
                    (dvr::SERIES,Dir::Right)=>Some(dvr::SERIES_SETTINGS),
                    (dvr::SINGLE_SETTINGS,Dir::Left)=>Some(dvr::RECORD),
                    (dvr::SERIES_SETTINGS,Dir::Left)=>Some(dvr::SERIES),
                    (dvr::RECORD,Dir::Up)=>Some(dvr::SERIES),
                    (dvr::SERIES,Dir::Down)=>Some(dvr::RECORD),
                    (dvr::SINGLE_SETTINGS,Dir::Up)=>Some(if recording.contains(&dvr::SERIES_SETTINGS){dvr::SERIES_SETTINGS}else{dvr::SERIES}),
                    (dvr::SERIES_SETTINGS,Dir::Down)=>Some(if recording.contains(&dvr::SINGLE_SETTINGS){dvr::SINGLE_SETTINGS}else{dvr::RECORD}),
                    _=>None,
                };
                return next.filter(|elem|recording.contains(elem)).map_or(Step::Edge,|elem|Step::Move(self.key(elem)));
            }
            let actions = self.detail_actions();
            if let Some(index) = actions.iter().position(|&elem| elem == key.elem) {
                let other = match dir { Dir::Left => index.checked_sub(1), Dir::Right => (index+1<actions.len()).then_some(index+1), _=>None };
                return other.map_or(Step::Edge, |index| Step::Move(self.key(actions[index])));
            }
            if let Some(index) = self.detail_program_index(key.elem) {
                let next = match dir { Dir::Up => index.checked_sub(1), Dir::Down => (index+1<self.detail_programmes().len()).then_some(index+1), _=>None };
                return next.map_or(Step::Edge, |index| Step::Move(self.key(DETAIL_PROGRAM_FIRST + index as u32)));
            }
            return Step::Edge;
        }
        if self.view==Show::Guide{
            if let Some(index)=self.guide_dates.index(key.elem){
                let target=match dir{Dir::Left=>index.checked_sub(1),Dir::Right=>(index+1<self.guide_dates.len()).then_some(index+1),_=>None};
                return target.map_or(Step::Edge,|index|Step::Move(self.key(key.elem-self.guide_dates.index(key.elem).unwrap_or(0) as u32+index as u32)));
            }
            if let Some(channel)=self.row_of(key.elem){
                let target=match dir{Dir::Up=>channel.checked_sub(1).map(Self::row_elem),Dir::Down=>(channel+1<self.rows.len()).then(||Self::row_elem(channel+1)),Dir::Right=>Some(self.elem(self.landing(channel,self.origin()+(self.pan.pos*MINUTE_MS as f32) as i64))),_=>None};
                return target.map_or(Step::Edge,|elem|Step::Move(self.key(elem)));
            }
        }
        let tools = if self.bottom_channel_controls().contains(&key.elem) { self.bottom_channel_controls() } else { self.tools() };
        if let Some(i) = tools.iter().position(|&e| e == key.elem) {
            let next = match dir {
                Dir::Left => i.checked_sub(1),
                Dir::Right => (i + 1 < tools.len()).then_some(i + 1),
                _ => None,
            };
            return next.map_or(Step::Edge, |j| Step::Move(self.key(tools[j])));
        }
        if self.view.dvr().is_some(){return self.dvr_browser.neighbour(key.elem,dir).map_or(Step::Edge,|elem|Step::Move(self.key(elem)));}
        if self.view==Show::Programs { return self.programs.neighbour(key.elem,dir).map_or(Step::Edge,|elem|Step::Move(self.key(elem))); }
        if self.view == Show::Channels {
            let Some(channel) = self.row_of(key.elem) else { return Step::Edge };
            let next = match dir {
                Dir::Left => (channel % LIST_COLUMNS > 0).then(|| channel - 1),
                Dir::Right => ((channel % LIST_COLUMNS + 1 < LIST_COLUMNS) && channel + 1 < self.rows.len()).then_some(channel + 1),
                Dir::Up => channel.checked_sub(LIST_COLUMNS),
                Dir::Down => (channel / LIST_COLUMNS + 1 < self.rows.len().div_ceil(LIST_COLUMNS)).then_some((channel + LIST_COLUMNS).min(self.rows.len()-1)),
            };
            return next.map_or(Step::Edge, |c| Step::Move(self.key(Self::row_elem(c))));
        }
        let Some(cell) = self.cell(key.elem) else { return Step::Edge };
        let age = self.age_ms();
        let programmes = &self.rows[cell.channel].channel.programmes;
        let next = match (dir, cell.programme) {
            (Dir::Left, Some(i)) => (0..i).rev().find(|&j| programmes[j].end_ms > age)
                .map(|j| Cell { programme: Some(j), ..cell }),
            (Dir::Right, Some(i)) => (i + 1 < programmes.len()).then_some(Cell { programme: Some(i + 1), ..cell }),
            (Dir::Up, _) => cell.channel.checked_sub(1).map(|c| self.landing(c, self.cursor(cell))),
            (Dir::Down, _) => (cell.channel + 1 < self.rows.len())
                .then(|| self.landing(cell.channel + 1, self.cursor(cell))),
            _ => None,
        };
        next.map_or_else(||if dir==Dir::Left{Step::Move(self.key(Self::row_elem(cell.channel)))}else{Step::Edge},|c|Step::Move(self.key(self.elem(c))))
    }
    fn place(&self, key: &u32, cx: &Cx<'_, H>, at: At) -> Option<Placed> {
        if self.guide_settings.editing()&&*key!=BACK{let rect=self.guide_settings.rect(*key,at)?;return Some(Placed{rect,rest_rect:rect,clip:guide_settings::CLIP,index:None});}
        if let Some(expanded) = self.channel_filter {
            let rect=channel_filter::rect(*key,expanded)?;
            return Some(Placed{rect,rest_rect:rect,clip:Rect::FULL,index:None});
        }
        if self.view.dvr().is_some()||self.dvr_browser.editor_open(){if let Some(rect)=self.dvr_browser.rect(*key,at==At::Drawn){return Some(Placed{rect,rest_rect:rect,clip:dvr_browser::CLIP,index:None});}if self.dvr_browser.confirming(){return None;}}
        if let Some(rect)=self.dvr.rect(*key,self.detail_playable()){return Some(Placed{rect,rest_rect:rect,clip:Rect::FULL,index:None});}
        if self.dvr.confirming(){return None;}
        if let Some(rect) = self.header_rect(*key, cx) {
            let clip = if TAB_KEYS.contains(key) { Self::header_track(cx) } else { HEADER_FRAME };
            let index = self.header_keys(cx).iter().position(|elem| elem == key).map(|index| index as u32);
            return Some(Placed { rect, rest_rect: rect, clip, index });
        }
        if self.detail.is_some() {
            if *key==DETAIL_CHANNEL_LINK{let rect=self.detail_channel_rect(cx.measure)?;return Some(Placed{rect,rest_rect:rect,clip:Rect::FULL,index:None});}
            if let Some(rect) = self.detail_action_rect(*key) {
                let index = self.detail_actions().iter().position(|elem| elem == key).map(|index| index as u32);
                return Some(Placed { rect, rest_rect: rect, clip: Rect::FULL, index });
            }
            if let Some(index) = self.detail_program_index(*key) {
                let top = if at == At::Drawn { self.detail_top } else { index.saturating_sub(DETAIL_PROGRAM_ROWS-1).max(self.detail_top.min(index)) };
                let rect = self.detail_program_rect(index,top);
                return Some(Placed { rect, rest_rect: rect, clip: DETAIL_PROGRAM_CLIP, index: Some(index as u32) });
            }
            return None;
        }
        if self.view==Show::Guide {
            if let Some(rect)=self.guide_dates.rect(*key,at==At::Drawn){return Some(Placed{rect,rest_rect:rect,clip:guide_dates::FRAME,index:None});}
            if let Some(channel)=self.row_of(*key){
                let scroll=if at==At::Drawn{self.scroll.pos}else{self.targets(Some(self.landing(channel,self.age_ms()))).0};
                let rect=Rect::new(GUIDE_LEFT,self.row_y(channel,scroll),TIMELINE_X-GUIDE_LEFT,ROW_H);
                return Some(Placed{rect,rest_rect:rect,clip:ROWS_CLIP,index:Some(channel as u32)});
            }
        }
        if self.view==Show::Programs {
            if let Some(rect)=self.programs.rect(*key,at==At::Drawn) { return Some(Placed{rect,rest_rect:rect,clip:programs::CLIP,index:None}); }
        }
        if let Some(cell) = self.cell(*key) {
            let (scroll, pan) = if at == At::Drawn { (self.scroll.pos, self.pan.pos) }
                else { self.targets(self.selection(&cx.focus)) };
            // A cell off the window places as a sliver at its left edge, so it always has a rect.
            let rect = self.cell_rect(cell, scroll, pan)
                .unwrap_or_else(|| Rect::new(TIMELINE_X, self.row_y(cell.channel, scroll), SEAM, ROW_H));
            Some(Placed { rect, rest_rect: rect, clip: ROWS_CLIP, index: Some(*key - FIRST) })
        } else if self.group(*key) == Some(LIST) {
            let channel = self.row_of(*key)?;
            let scroll = if at == At::Drawn { self.list_scroll.pos } else { self.list_target(Some(channel)) };
            let rect = self.list_rect(channel, scroll);
            Some(Placed { rect, rest_rect: rect, clip: LIST_CLIP, index: Some(channel as u32) })
        } else if self.group(*key) == Some(CHANNEL_PAGER) {
            let scroll = if at == At::Drawn { self.list_scroll.pos } else { self.list_target(self.rows.len().checked_sub(1)) };
            let rect = self.channel_pager_rect(*key,scroll);
            let index = self.bottom_channel_controls().iter().position(|elem| elem == key).map(|i|i as u32);
            Some(Placed { rect, rest_rect: rect, clip: LIST_CLIP, index })
        } else if self.group(*key) == Some(TOOLS) {
            let rect = self.tool_rect(*key, cx.measure);
            let index = self.tools().iter().position(|e| e == key).map(|i| i as u32);
            Some(Placed { rect, rest_rect: rect, clip: Rect::FULL, index })
        } else { None }
    }
    fn reconcile(&self, want: FocusKey<u32>, cx: &Cx<'_, H>) -> FocusKey<u32> {
        if self.programs.editor_title().is_some(){if let Some(elem)=self.programs.pending().filter(|elem|self.programs.contains(*elem)){return self.key(elem);}return if self.group_of(&want.elem,cx).is_some(){want}else{self.key(self.programs.first().unwrap_or(BACK))};}
        if self.guide_settings.editing(){return if self.group_of(&want.elem,cx).is_some(){want}else{self.key(self.guide_settings.selected())};}
        if let Some(expanded) = self.channel_filter {
            return if channel_filter::rect(want.elem,expanded).is_some(){want}else{self.key(channel_filter::HEADING)};
        }
        if self.view.dvr().is_some()||self.dvr_browser.editor_open(){if let Some(elem)=self.dvr_browser.pending().filter(|elem|self.dvr_browser.contains(*elem)){return self.key(elem);}if self.dvr_browser.confirming(){return if self.dvr_browser.contains(want.elem){want}else{self.key(self.dvr_browser.first().unwrap_or(BACK))};}}
        if self.dvr_browser.editor_open(){return if self.group_of(&want.elem,cx).is_some(){want}else{self.key(self.dvr_browser.first().unwrap_or(BACK))};}
        if self.dvr.confirming(){return if matches!(want.elem,dvr::KEEP|dvr::CANCEL){want}else{self.key(dvr::KEEP)};}
        if let Some(elem) = self.restore.filter(|elem| self.group_of(elem,cx).is_some()) { return self.key(elem); }
        if self.detail.is_some() {
            return if self.group_of(&want.elem,cx).is_some() { want } else { self.seat_key(Some(DETAIL_ACTIONS),cx) };
        }
        if self.view==Show::Programs {
            if let Some(elem)=self.programs.pending().filter(|elem|self.programs.contains(*elem)){return self.key(elem);}
        }
        if let Some(at) = self.jump.filter(|&at| at < self.rows.len()) {
            return self.key(match self.view {
                Show::Programs => self.programs.first().unwrap_or(SHOW_PROGRAMS),
                Show::Channels => Self::row_elem(at),
                Show::Guide => self.elem(self.landing(at, self.age_ms())),
                _=>self.tab_key(),
            });
        }
        if self.group_of(&want.elem, cx).is_some() { return want; }
        // The selected programme has ended: what its channel airs now takes its place.
        match (self.view, self.lapsed(want.elem)) {
            (Show::Guide, Some(cell)) => self.key(self.elem(cell)),
            _ => self.seat_key(self.content(), cx),
        }
    }
    fn seat(&self, group: GroupId, _: Placed, cx: &Cx<'_, H>) -> FocusKey<u32> { self.seat_key(Some(group), cx) }
}

impl<H: MetadataLike + SyncPlayLike> Screen<H> for LiveTvScreen {
    fn name(&self) -> &'static str { NAME }
    fn strip_reachable(&self) -> bool { false }
    fn as_any(&self) -> Option<&dyn std::any::Any> { Some(self) }
    fn links(&self, out: &mut Vec<Link>) {
        if self.channel_filter.is_some() || self.dvr.confirming()||self.dvr_browser.confirming(){return;}
        if self.guide_settings.editing(){out.push(Link{from:CHROME,dir:Dir::Down,to:GUIDE_SETTINGS});out.push(Link{from:GUIDE_SETTINGS,dir:Dir::Up,to:CHROME});return;}
        if self.dvr_browser.editor_open(){if self.dvr_browser.count()>0{out.push(Link{from:CHROME,dir:Dir::Down,to:DVR_BROWSER});out.push(Link{from:DVR_BROWSER,dir:Dir::Up,to:CHROME});}return;}
        if self.detail.is_some() {
            let mut above = CHROME;
            if self.detail_programme().is_some(){out.push(Link{from:CHROME,dir:Dir::Down,to:DETAIL_CHANNEL_GROUP});out.push(Link{from:DETAIL_CHANNEL_GROUP,dir:Dir::Up,to:CHROME});above=DETAIL_CHANNEL_GROUP;}
            if !self.detail_actions().is_empty() {
                out.push(Link { from: above, dir: Dir::Down, to: DETAIL_ACTIONS });
                out.push(Link { from: DETAIL_ACTIONS, dir: Dir::Up, to: above });
                above = DETAIL_ACTIONS;
            }
            if !self.dvr.actions().is_empty(){out.push(Link{from:above,dir:Dir::Down,to:DVR_ACTIONS});out.push(Link{from:DVR_ACTIONS,dir:Dir::Up,to:above});above=DVR_ACTIONS;}
            if !self.detail_programmes().is_empty() {
                out.push(Link { from: above, dir: Dir::Down, to: DETAIL_PROGRAMS });
                out.push(Link { from: DETAIL_PROGRAMS, dir: Dir::Up, to: above });
            }
            return;
        }
        if self.view==Show::Guide&&self.guide_dates.len()>0{
            out.push(Link{from:CHROME,dir:Dir::Down,to:GUIDE_DATES});out.push(Link{from:GUIDE_DATES,dir:Dir::Up,to:CHROME});
            if !self.tools().is_empty(){out.push(Link{from:GUIDE_DATES,dir:Dir::Left,to:TOOLS});out.push(Link{from:TOOLS,dir:Dir::Right,to:GUIDE_DATES});out.push(Link{from:TOOLS,dir:Dir::Up,to:GUIDE_DATES});}
            if self.content().is_some(){out.push(Link{from:GUIDE_DATES,dir:Dir::Down,to:GUIDE});out.push(Link{from:GUIDE,dir:Dir::Up,to:GUIDE_DATES});if !self.tools().is_empty(){out.push(Link{from:GUIDE,dir:Dir::Left,to:TOOLS});out.push(Link{from:TOOLS,dir:Dir::Down,to:GUIDE});}}return;
        }
        if !self.tools().is_empty() {
            out.push(Link { from: CHROME, dir: Dir::Down, to: TOOLS });
            out.push(Link { from: TOOLS, dir: Dir::Up, to: CHROME });
        }
        if let Some(content) = self.content() {
            let above = if self.tools().is_empty() { CHROME } else { TOOLS };
            out.push(Link { from: above, dir: Dir::Down, to: content });
            out.push(Link { from: content, dir: Dir::Up, to: above });
            if content == LIST && !self.bottom_channel_controls().is_empty() {
                out.push(Link { from: LIST, dir: Dir::Down, to: CHANNEL_PAGER });
                out.push(Link { from: CHANNEL_PAGER, dir: Dir::Up, to: LIST });
            }
        }
    }
    fn state(&self) -> &dyn LogicalState { self }
    fn crumb(&self, _: &Cx<'_, H>) -> Option<Cow<'_, str>> { None }
    fn prepare(&mut self, _: &mut Budget, _: &Cx<'_, H>) {}
    fn draw(&mut self, f: &mut DrawFrame<'_, '_, H>) {
        theme::draw_stock_page(f.painter);
        self.ground_ready = f.page_alpha >= 0.995;
        self.draw_page(f);
        if let Some(expanded)=self.channel_filter { channel_filter::draw(f,self.entry,expanded,self.favourites_only); }
        if self.typing.open() {
            let reach = self.typing.best(numbers(&self.lineup)).map(|at| self.lineup[at].movie.title.as_str());
            channel_entry::draw(f.painter, &self.typing, reach, f.measure);
        }
    }
    fn ground_ready(&self) -> bool { self.ground_ready }
    fn render(&self) -> RenderStrategy { RenderStrategy::Page }
}

impl LogicalState for LiveTvScreen {
    fn write(&self, c: &mut Canon) {
        c.u32(u32::from(self.sid.raw())).option(self.binding, |c, (client, token)| { c.u32(client).u32(token); }).bool(self.receipt.is_some()).bool(self.failed)
            .option(self.landed.map(|at| self.now.wrapping_sub(at)), |c, age| { c.u32(age); })
            .u32(self.tab_index() as u32).u64(self.read_unix_s as u64).u64(self.offset_s as u64)
            .u32(self.lineup.len() as u32);
        for row in &self.lineup {
            let ch = &row.channel;
            c.str(&ch.item.id).str(&row.movie.title).str(&ch.number).bool(ch.favourite).str(&row.movie.thumb)
                .u32(ch.programmes.len() as u32);
            for p in &ch.programmes {
                c.str(&p.id).str(&p.name).u64(p.start_ms as u64).u64(p.end_ms as u64).u32(p.genres.len() as u32);
                for genre in &p.genres { c.str(genre); }
                c.str(&p.thumb).str(&p.episode_caption);guide_settings::write_flags(c,p.flags);
            }
        }
        c.f32(self.scroll.pos).f32(self.scroll.vel).f32(self.pan.pos).f32(self.pan.vel)
            .f32(self.list_scroll.pos).f32(self.list_scroll.vel);
        c.bool(self.favourites_only).u64(self.channel_page_start as u64).u64(self.channel_page_size as u64).option(self.channel_filter, |c, expanded| { c.bool(expanded); });
        c.u32(self.pending_marks.len() as u32);
        for (id,on) in &self.pending_marks { c.str(id).bool(*on); }
        c.str(self.typing.typed()).option(self.jump, |c, at| { c.u32(at as u32); });
        c.option(self.detail.as_ref(), |c, detail| {
            c.str(&detail.channel_id).option(detail.programme.as_ref(), |c, detail| {
                let p = &detail.programme;
                c.str(&p.id).str(&p.name).str(&p.overview).u32(p.genres.len() as u32);
                for genre in &p.genres { c.str(genre); }
                c.str(&p.thumb).str(&p.episode_caption).u64(p.start_ms as u64).u64(p.end_ms as u64).u64(detail.read_unix_s as u64);
            });
            c.bool(detail.returning_to_channel).option(detail.return_time, |c, at| { c.u64(at as u64); }).u32(detail.programme_index as u32).option(detail.return_program,|c,elem|{c.u32(elem);});
        }).option(self.restore, |c, elem| { c.u32(elem); }).u32(self.detail_top as u32);
        self.programs.write(c);
        self.dvr.write(c);
        self.dvr_browser.write(c);
        self.guide_dates.write(c);
        self.guide_settings.write(c);
        self.channel_schedule.write(c);
        c.u32(self.linked_details.len() as u32);
        for (detail,top) in &self.linked_details{c.str(&detail.channel_id).bool(detail.returning_to_channel).option(detail.return_time,|c,at|{c.u64(at as u64);}).u32(detail.programme_index as u32).option(detail.return_program,|c,elem|{c.u32(elem);}).u32(*top as u32).option(detail.programme.as_ref(),|c,detail|{
            let p=&detail.programme;c.str(&p.id).str(&p.name).str(&p.overview).str(&p.thumb).str(&p.episode_caption).u64(p.start_ms as u64).u64(p.end_ms as u64).u64(detail.read_unix_s as u64).u32(p.genres.len() as u32);for genre in &p.genres{c.str(genre);}guide_settings::write_flags(c,p.flags);
        });}

    }
    fn probe(&self, out: &mut String) {
        let programmes: usize = self.rows.iter().map(|r| r.channel.programmes.len()).sum();
        let view = self.view.name();
        out.push_str(&format!("livetv view={view} channels={} programmes={} channel_page_start={} channel_page_size={} channel_total={}", self.rows.len(), programmes,self.channel_page_start,self.channel_page_size,self.channel_total()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR_MS: i64 = 60 * MINUTE_MS;

    fn programme(name: &str, start_min: i64, end_min: i64) -> Programme {
        Programme { name: name.into(), overview: format!("About {name}."), start_ms: start_min * MINUTE_MS,
            end_ms: end_min * MINUTE_MS, ..Default::default() }
    }

    fn channel() -> Channel {
        Channel { number: "7".into(), programmes: vec![programme("News", -40, 20), programme("Weather", 20, 30)],
            ..Default::default() }
    }

    fn clock(ms: i64) -> String { format!("@{}", ms / MINUTE_MS) }

    #[test]
    fn the_readout_names_the_programme_its_channel_times_and_what_is_left() {
        let _lock = nj_base::testlock::serial();
        let ch = channel();
        let r = readout(&ch, "Seven", ch.programmes.first(), 0, clock);
        assert_eq!(r.title, "News");
        assert_eq!(r.meta, format!("7  ·  Seven  ·  @-40 – @20  ·  {}", crate::ui::fmt::time_left(20 * MINUTE_MS)));
        assert_eq!(r.overview, "About News.");
        // A programme yet to start says how soon.
        let r = readout(&ch, "Seven", ch.programmes.get(1), 0, clock);
        assert_eq!(r.meta, format!("7  ·  Seven  ·  @20 – @30  ·  {}", msg::jellyfin_livetv_starts_in(20)));
        // The guide ages without a refetch: once News ends, Weather is on with its time left.
        let r = readout(&ch, "Seven", ch.programmes.get(1), 25 * MINUTE_MS, clock);
        assert_eq!(r.meta, format!("7  ·  Seven  ·  @20 – @30  ·  {}", crate::ui::fmt::time_left(5 * MINUTE_MS)));
        // A channel with no programme reads as itself.
        let r = readout(&ch, "Seven", None, 0, clock);
        assert_eq!((r.title.as_str(), r.meta), ("Seven", format!("7  ·  {}", msg::jellyfin_livetv_nothing_on())));
    }

    /// The axis starts on the half hour of the TV's own clock: a zone off UTC by a quarter hour
    /// moves it.
    #[test]
    fn the_axis_starts_on_the_local_half_hour() {
        let read = 1_765_000_000 - 1_765_000_000 % 1800 + 10 * 60; // ten minutes past a UTC half hour
        assert_eq!(origin_ms(read, 0, 0), -10 * MINUTE_MS);
        assert_eq!(origin_ms(read, 0, 25 * MINUTE_MS), 20 * MINUTE_MS);
        assert_eq!(origin_ms(read, 45 * 60, 0), -25 * MINUTE_MS);
        assert_eq!(origin_ms(read, 11 * 3600, 0), -10 * MINUTE_MS);
    }

    /// The window holds still for the first hour and a half's starts, then follows a half hour at
    /// a time, so the selected programme's start is always on screen.
    #[test]
    fn the_window_follows_the_selection_in_half_hours() {
        assert_eq!(window_left(-HOUR_MS), 0);
        assert_eq!(window_left(LEAD_MS), 0);
        assert_eq!(window_left(LEAD_MS + MINUTE_MS), HALF_HOUR_MS);
        assert_eq!(window_left(LEAD_MS + HALF_HOUR_MS), HALF_HOUR_MS);
        assert_eq!(window_left(5 * HOUR_MS), 4 * HOUR_MS);
        for ahead in (0..10 * HOUR_MS).step_by(7 * MINUTE_MS as usize) {
            let left = window_left(ahead);
            assert!(left <= ahead && ahead - left <= LEAD_MS && left % HALF_HOUR_MS == 0, "{ahead}: window at {left}");
        }
    }

    #[test]
    fn the_station_grid_has_six_columns_and_scrolls_by_rows() {
        let screen = guide(1_765_092_600, (0..13).map(|_| channel()).collect());
        assert_eq!(screen.list_rect(0, 0.0).x, LIST_X);
        assert_eq!(screen.list_rect(5, 0.0).x, LIST_X + 5.0*LIST_X_PITCH);
        assert_eq!(screen.list_rect(6, 0.0).y, LIST_TOP+LIST_PITCH);
        assert_eq!(screen.list_target(Some(6)), LIST_PITCH);
        assert_eq!(screen.list_target(Some(12)), 2.0*LIST_PITCH);
    }

    fn guide(read_unix_s: i64, channels: Vec<Channel>) -> LiveTvScreen {
        let mut screen = LiveTvScreen::new(EntryId(7), InstanceId(7), ServerId::UNSET);
        screen.binding = Some((1, 1));
        screen.landed = Some(0);
        screen.view=Show::Channels;
        screen.channel_page_size = 100;
        screen.read_unix_s = read_unix_s;
        screen.lineup = channels.into_iter().enumerate().map(|(at, channel)| Row { movie: PmsMovie::default(), channel, at }).collect();
        screen.show();
        screen
    }

    #[test]
    fn channel_pages_keep_the_full_guide_and_number_jump() {
        let mut screen = guide(1_765_092_600, vec![named("a", "1", true), named("b", "2", true), named("c", "3", false)]);
        screen.channel_page_size = 1;
        screen.show();
        assert_eq!(screen.rows[0].channel.item.id, "a");
        assert_eq!(screen.channel_total(), 3);
        assert!(!screen.previous_channel_page() && screen.next_channel_page());
        assert_eq!(screen.reach(1), Some(0));
        assert_eq!(screen.channel_page_start, 1);
        assert_eq!(screen.rows[0].channel.item.id, "b");
        screen.favourites_only = true;
        screen.show();
        assert_eq!(screen.channel_total(), 2);
        assert!(!screen.next_channel_page());
        assert_eq!(screen.reach(0), Some(0));
        assert!(screen.favourites_only);
        assert_eq!(screen.reach(2), Some(0));
        assert!(!screen.favourites_only);
        assert_eq!(screen.channel_page_start, 2);
        assert_eq!(screen.rows[0].channel.item.id, "c");
        screen.view = Show::Guide;
        screen.show();
        assert_eq!(screen.rows.len(), 3);
        screen.view = Show::Channels;
        screen.channel_page_size = 0;
        screen.show();
        assert_eq!(screen.rows.len(), 3);
        assert_eq!(screen.channel_page_start, 0);
        assert!(!screen.channel_paged());
    }

    /// Every cell on the guide is found again from the element that keys it — the round trip focus,
    /// OK and the readout all ride on — whatever minute its programme starts on.
    #[test]
    fn every_cell_is_found_again_from_its_element() {
        let empty = Channel::default();
        for read in [1_765_092_600, 1_765_092_600 + 59 * 60, 1_765_000_000] {
            let screen = guide(read, vec![channel(), empty.clone(), channel()]);
            for c in 0..screen.rows.len() {
                for cell in screen.cells(c) {
                    let elem = screen.elem(cell);
                    assert!(elem < crate::ui::dispatch::STRIP_BASE && elem != RETRY);
                    assert_eq!(screen.cell(elem), Some(cell), "read {read}, element {elem}");
                }
            }
        }
    }

    /// A channel list row and a guide cell never share an element, whatever minute a programme
    /// starts on, so each view's group, OK and the handoff between views read the right one.
    #[test]
    fn a_list_row_is_never_a_guide_cell() {
        let empty = Channel::default();
        for read in [1_765_092_600, 1_765_000_000, (SLOT_SPAN - 1) * 60, SLOT_SPAN * 60 - 30 * 60] {
            let screen = guide(read, vec![channel(), empty.clone(), channel()]);
            for c in 0..screen.rows.len() {
                let row = LiveTvScreen::row_elem(c);
                assert!(row < crate::ui::dispatch::STRIP_BASE);
                assert_eq!(screen.row_of(row), Some(c));
                assert_eq!(screen.cell(row), None, "read {read}: row {c} reads as a cell");
                for cell in screen.cells(c) {
                    assert_eq!(screen.row_of(screen.elem(cell)), None, "read {read}: {cell:?} reads as a row");
                }
            }
            assert_eq!(screen.row_of(LiveTvScreen::row_elem(3)), None);
        }
    }

    /// The tab opens on the channel list; the toolbar switches between the views and back, and each
    /// view's controls belong to it alone.
    #[test]
    fn the_toolbar_switches_views_and_each_view_owns_its_elements() {
        assert_eq!(LiveTvScreen::new(EntryId(1),InstanceId(1),ServerId::UNSET).view,Show::Programs);
        let screen = guide(1_765_092_600, vec![channel(), channel()]);
        assert_eq!(screen.view, Show::Channels);
        assert_eq!(screen.tools(), &[SHOW_FAVOURITES]);
        assert!(screen.tool_checked(SHOW_CHANNELS) && !screen.tool_checked(SHOW_GUIDE));
        assert_eq!(screen.group(LiveTvScreen::row_elem(1)), Some(LIST));
        let cell = screen.landing(1, 0);
        assert_eq!(screen.group(screen.elem(cell)), None);
        let mut guide_view = guide(1_765_092_600, vec![channel(), channel()]);
        guide_view.view = Show::Guide;
        assert_eq!(guide_view.group(guide_view.elem(cell)), Some(GUIDE));
        assert_eq!(guide_view.group(LiveTvScreen::row_elem(1)), Some(GUIDE));
        assert!(guide_view.tool_checked(SHOW_GUIDE));
        // No channels: the toolbar is Retry alone.
        let none = guide(1_765_092_600, vec![]);
        assert_eq!(none.tools(), &[RETRY]);
    }

    /// A channel number typed while the channels have focus selects that channel: at once when no
    /// other number goes on from it, else on OK. BACK drops the digits without leaving the tab, and
    /// a key's release does not undo its press. On the toolbar, digits are not number entry's.
    #[test]
    fn typing_a_number_selects_its_channel() {
        let numbered = |n: &str| Channel { number: n.into(), ..channel() };
        let mut screen = guide(1_765_092_600, vec![numbered("1"), numbered("12"), numbered("3")]);
        let on = |elem| FocusRead { current: Some(FocusKey { entry: EntryId(7), elem }), ..Default::default() };
        let row = on(LiveTvScreen::row_elem(2));
        let digit = |d: char| d as u32;
        assert!(screen.number_key(Key::Other, digit('1'), Edge::Down, &row));
        assert_eq!(screen.jump, None, "1 may still be 12");
        assert!(screen.number_key(Key::Other, digit('2'), Edge::Down, &row));
        assert!(screen.number_key(Key::Other, digit('2'), Edge::Up, &row));
        assert_eq!(screen.jump, Some(1));
        assert!(screen.number_key(Key::Other, digit('1'), Edge::Down, &row));
        assert!(screen.number_key(Key::Ok, 0, Edge::Down, &row));
        assert_eq!(screen.jump, Some(0), "OK takes the exact number");
        assert!(screen.number_key(Key::Other, digit('3'), Edge::Down, &row));
        assert_eq!(screen.jump, Some(2));
        assert!(screen.number_key(Key::Other, digit('1'), Edge::Down, &row));
        assert!(screen.number_key(Key::Back, 0, Edge::Down, &row), "BACK answers the digits");
        assert!(!screen.typing.open());
        assert!(!screen.number_key(Key::Other, digit('1'), Edge::Down, &on(SHOW_GUIDE)));
    }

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

    /// Runs `f` with an `Effects` for [`TestHost`] and answers the favourite marks it sent.
    fn marks_sent(f: impl FnOnce(&mut Effects<'_, TestHost>)) -> Vec<(String, bool)> {
        let mut out = Vec::new();
        let mut present = nj_machine::present::Present::new();
        f(&mut Effects::new(&mut out, nj_machine::machine::MachineId::Session, &mut present));
        out.into_iter().filter_map(|e| match e.fx {
            Fx::App(AppFx::LiveFavourite { channel, on, .. }) => Some((channel, on)),
            _ => None,
        }).collect()
    }

    #[test]
    fn channel_and_programme_activation_wait_for_explicit_play_and_restore_the_parent() {
        let mut screen = guide(1_765_092_600, vec![named("fixture-channel", "7", false)]);
        screen.lineup[0].movie.part = "/LiveTv/Channels/fixture-channel".into();
        screen.lineup[0].movie.rk = "fixture-channel".into();
        screen.show();
        let mut out = Vec::new();
        let mut present = nj_machine::present::Present::new();
        let focus = FocusRead::default();
        {
            let mut effects = Effects::<TestHost>::new(&mut out, nj_machine::machine::MachineId::Session, &mut present);
            screen.activate(LiveTvScreen::row_elem(0), &focus, &mut effects);
        }
        assert!(screen.detail.is_some());
        assert!(out.iter().all(|effect| !matches!(&effect.fx, Fx::App(AppFx::Content(ContentReq::Play { .. })))));
        {
            let mut effects = Effects::<TestHost>::new(&mut out, nj_machine::machine::MachineId::Session, &mut present);
            screen.activate(DETAIL_PLAY, &focus, &mut effects);
        }
        assert_eq!(out.iter().filter(|effect| matches!(&effect.fx, Fx::App(AppFx::Content(ContentReq::Play { .. })))).count(), 1);
        {
            let mut effects = Effects::<TestHost>::new(&mut out, nj_machine::machine::MachineId::Session, &mut present);
            screen.activate(DETAIL_PROGRAM_FIRST+1, &focus, &mut effects);
            assert_eq!(screen.detail_programme().unwrap().programme.name, "Weather");
            assert!(!screen.detail_playable());
            screen.activate(DETAIL_PLAY, &focus, &mut effects);
            screen.back(&mut effects);
            assert!(screen.detail_programme().is_none());
            assert_eq!(screen.restore, Some(DETAIL_PROGRAM_FIRST+1));
            screen.back(&mut effects);
            assert!(screen.detail.is_none());
            assert_eq!(screen.restore, Some(LiveTvScreen::row_elem(0)));
        }
        assert_eq!(out.iter().filter(|effect| matches!(&effect.fx, Fx::App(AppFx::Content(ContentReq::Play { .. })))).count(), 1);
    }

    fn named(id: &str, number: &str, favourite: bool) -> Channel {
        Channel { item: crate::jf::models::BaseItemDto { id: id.into(), ..Default::default() }, number: number.into(),
            favourite, ..channel() }
    }

    fn ids(screen: &LiveTvScreen) -> Vec<&str> { screen.rows.iter().map(|r| r.channel.item.id.as_str()).collect() }

    /// The Channels filter remains available and active even when the last favourite is removed.
    #[test]
    fn the_favourites_switch_shows_only_the_favourite_channels() {
        let mut screen = guide(1_765_092_600, vec![named("a", "1", false), named("b", "2", false)]);
        assert_eq!(screen.tools(), &[SHOW_FAVOURITES], "the stock filter is always available after loading");
        let sent = marks_sent(|fx| screen.toggle_favourite(1, fx));
        assert_eq!(sent, [("b".to_owned(), true)]);
        assert!(marks_sent(|fx| screen.toggle_favourite(1, fx)).is_empty(), "one mutation per channel");
        screen.marks.0.send(("b".into(), true, true)).unwrap();
        marks_sent(|fx| screen.poll_marks(fx));
        assert_eq!(screen.tools(), &[SHOW_FAVOURITES]);
        marks_sent(|fx| screen.filter(true, fx));
        assert!(screen.tool_checked(SHOW_FAVOURITES));
        assert_eq!(ids(&screen), ["b"]);
        let sent = marks_sent(|fx| screen.toggle_favourite(0, fx));
        assert_eq!(sent, [("b".to_owned(), false)]);
        assert!(screen.favourites_only, "an empty filter remains active");
        assert!(ids(&screen).is_empty());
        marks_sent(|fx| screen.filter(false, fx));
        assert_eq!(ids(&screen), ["a", "b"]);
    }

    #[test]
    fn stale_route_without_a_captured_account_cannot_dispatch_a_favourite_write() {
        let mut screen = guide(1_765_092_600, vec![named("a", "1", false)]);
        screen.binding = None;
        assert!(marks_sent(|fx| screen.toggle_favourite(0, fx)).is_empty());
        assert!(!screen.rows[0].channel.favourite);
    }

    /// A mark the server refuses is put back.
    #[test]
    fn a_refused_mark_is_put_back() {
        let mut screen = guide(1_765_092_600, vec![named("a", "1", false)]);
        marks_sent(|fx| screen.toggle_favourite(0, fx));
        assert!(screen.rows[0].channel.favourite);
        screen.marks.0.send(("a".into(), true, false)).unwrap();
        marks_sent(|fx| screen.poll_marks(fx));
        assert!(!screen.rows[0].channel.favourite && !screen.lineup[0].channel.favourite);
    }

    /// A number typed under the Favourites filter reaches any channel: one the filter hides shows
    /// every channel again and selects it.
    #[test]
    fn a_number_typed_under_the_filter_reaches_a_hidden_channel() {
        let mut screen = guide(1_765_092_600, vec![named("a", "1", false), named("b", "2", true)]);
        marks_sent(|fx| screen.filter(true, fx));
        assert_eq!(ids(&screen), ["b"]);
        let row = FocusRead { current: Some(FocusKey { entry: EntryId(7), elem: LiveTvScreen::row_elem(0) }),
            ..Default::default() };
        assert!(screen.number_key(Key::Other, '1' as u32, Edge::Down, &row));
        assert!(!screen.favourites_only);
        assert_eq!(screen.jump, Some(0));
        assert_eq!(ids(&screen), ["a", "b"]);
    }

    #[test]
    fn guide_station_and_programme_rows_share_the_stock_grid() {
        let mut screen = guide(1_765_092_600, vec![channel(), channel()]);
        screen.view = Show::Guide;
        let cell = screen.landing(1, 0);
        let rect = screen.cell_rect(cell, 0.0, 0.0).unwrap();
        assert_eq!(rect.y, ROWS_TOP + ROW_PITCH);
        assert_eq!(rect.h, ROW_H);
        assert_eq!(rect.x, TIMELINE_X);
    }

    /// Moving between channels lands on what airs at the selection's time, as down a printed guide.
    #[test]
    fn a_channel_change_lands_on_the_programme_airing_at_the_selection() {
        let ps = [programme("Ended", -90, -30), programme("A", -30, 30), programme("B", 30, 90), programme("C", 90, 150)];
        assert_eq!(programme_at(&ps, 0, 0), Some(1));
        assert_eq!(programme_at(&ps, 45 * MINUTE_MS, 0), Some(2));
        // An ended programme is not on the guide, even at its own time.
        assert_eq!(programme_at(&ps, -HOUR_MS, 0), Some(1));
        // Past the schedule: its last programme; in a gap: the next one.
        assert_eq!(programme_at(&ps, 10 * HOUR_MS, 0), Some(3));
        let gap = [programme("A", -30, 0), programme("B", 30, 60)];
        assert_eq!(programme_at(&gap, 10 * MINUTE_MS, 0), Some(1));
        // Nothing left on: no programme.
        assert_eq!(programme_at(&ps[..1], 0, 0), None);
    }
}
