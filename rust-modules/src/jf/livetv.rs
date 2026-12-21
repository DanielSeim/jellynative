//! The Live TV guide: every channel in the server's order, each with its programmes from the one on
//! now to [`HORIZON_S`] ahead. Programme times are kept RELATIVE to the moment the answer was read
//! ([`Programme::start_ms`]), so a reader ages them by how long ago it received the guide; the
//! guide also carries that moment ([`Guide::read_unix_s`]) for a reader that labels a time axis.
pub(crate) mod channel_schedule;
pub(crate) mod dvr;
pub(crate) mod guide_dates;
pub(crate) mod guide_options;
pub(crate) mod program_preferences;

use super::api::Q;
use super::models::BaseItemDto;
use super::signed_in::{RequestError, SignedIn};
use super::convert::iso_to_unix;
use crate::catalog::ServerId;
use crate::http::Method;
use serde::Deserialize;

/// How far ahead the guide reads: the programmes starting within it.
pub(crate) const HORIZON_S: i64 = 12 * 3600;
/// At most this many programmes a channel within [`HORIZON_S`] (one every quarter hour), so a
/// server with hundreds of channels answers a bounded page; sorted by start, a cut shortens the far
/// end of the guide for every channel alike.
const PER_CHANNEL: i64 = 48;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Programme {
    pub id: String,
    pub name: String,
    pub overview: String,
    pub genres: Vec<String>,
    pub thumb: String,
    pub episode_caption: String,
    pub flags: guide_options::Flags,
    /// When it starts and ends, in milliseconds from the moment the guide was read; a programme
    /// on air now starts at or before 0.
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Channel {
    /// The channel item itself, as the server sent it: the catalog row a tile draws and a play
    /// starts from is built from it (`catalog_fetch::jf_row::row`).
    pub item: BaseItemDto,
    /// As the tuner numbers it (`"7"`, `"7.1"`), else as [`super::convert::lineup_numbers`] does.
    pub number: String,
    /// Marked a favourite by the signed-in user ([`set_favourite`]).
    pub favourite: bool,
    /// In start order and never overlapping, from the one on air when the guide was read (if
    /// any); none has ended by then.
    pub programmes: Vec<Programme>,
}

impl Channel {
    /// The programme on air `at_ms` after the guide was read.
    pub(crate) fn on_at(&self, at_ms: i64) -> Option<&Programme> {
        self.programmes.iter().find(|p| p.start_ms <= at_ms && at_ms < p.end_ms)
    }

    /// The first programme to start after `at_ms`.
    pub(crate) fn after(&self, at_ms: i64) -> Option<&Programme> {
        self.programmes.iter().find(|p| p.start_ms > at_ms)
    }
}

/// The six sections on the official TV Programs page. The actual service decides which programmes
/// match each category; the client retains the returned order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProgramSection { OnNow, Shows, Movies, Sports, Kids, News }

impl ProgramSection {
    pub(crate) const ALL: [Self; 6] = [Self::OnNow,Self::Shows,Self::Movies,Self::Sports,Self::Kids,Self::News];

    fn limit(self) -> usize { if self==Self::OnNow { 24 } else { 12 } }

    fn query(self, user:&str) -> String { self.request(user,None,None) }

    fn request(self,user:&str,page:Option<usize>,sort:Option<program_preferences::Sort>)->String {
        let now=self==Self::OnNow;
        let query=Q::new(if now { "/LiveTv/Programs/Recommended" } else { "/LiveTv/Programs" })
            .s("UserId",user).i("Limit",if page.is_some(){PROGRAM_PAGE_SIZE as i64}else{self.limit() as i64})
            .b("EnableTotalRecordCount",page.is_some()).i("ImageTypeLimit",1)
            .s("Fields","ChannelInfo,PrimaryImageAspectRatio,Overview,Genres")
            .s("EnableImageTypes",if page.is_some(){"Primary,Thumb,Backdrop,Banner,Disc,Logo"}else if now{"Primary,Thumb,Backdrop"}else{"Primary,Thumb"});
        let query=if let Some(start)=page {query.i("StartIndex",start as i64).b("HasAired",false)}
            else if now {query}else{query.b("HasAired",false)};
        let query=if let Some(sort)=sort{query.s("SortBy",sort.by.query()).s("SortOrder",sort.order())}else{query};
        match self {
            Self::OnNow=>query.b("IsAiring",true),
            Self::Shows=>{
                let query=query.b("IsSeries",true).b("IsMovie",false).b("IsNews",false);
                if page.is_some(){query}else{query.b("IsSports",false).b("IsKids",false)}
            }
            Self::Movies=>query.b("IsMovie",true),
            Self::Sports=>query.b("IsSports",true),
            Self::Kids=>query.b("IsKids",true),
            Self::News=>query.b("IsNews",true),
        }.build()
    }

}

#[derive(Clone, Debug)]
pub(crate) struct ProgramCard {
    pub channel_id: String,
    pub programme: Programme,
    pub artwork: String,
}

pub(crate) const PROGRAM_PAGE_SIZE:usize=300;

#[derive(Clone,Debug)]
pub(crate) struct ProgramPage {
    pub section:ProgramSection,
    pub cards:Vec<ProgramCard>,
    pub start:usize,
    pub received:usize,
    pub total:usize,
    pub read_unix_s:i64,
}

#[derive(Clone, Debug)]
pub(crate) struct ProgramShelf {
    pub section: ProgramSection,
    pub cards: Option<Vec<ProgramCard>>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Guide {
    pub range: Option<guide_dates::Range>,
    pub channels: Vec<Channel>,
    pub programs: Vec<ProgramShelf>,
    /// The moment the guide was read, in Unix seconds: programme time 0.
    pub read_unix_s: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    /// The sign-in changed or was refused.
    Forbidden,
    Failed,
}

impl From<RequestError> for Error {
    fn from(error: RequestError) -> Self {
        match error {
            RequestError::Changed | RequestError::Refused => Self::Forbidden,
            RequestError::Unavailable => Self::Failed,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page {
    #[serde(default)]
    items: Vec<BaseItemDto>,
    #[serde(default)]
    total_record_count:usize,
}

fn capture(sid: ServerId, binding: (u32, u32)) -> Result<SignedIn, Error> {
    let session = SignedIn::capture(sid)?;
    if session.binding() != binding {
        return Err(Error::Forbidden);
    }
    Ok(session)
}

/// Read the guide from `sid`'s signed-in user. A server with no Live TV answers no channels.
pub(crate) fn guide(sid: ServerId, binding: (u32, u32)) -> Result<Guide, Error> {
    let session = capture(sid, binding)?;
    let read = |path: String| -> Result<Vec<BaseItemDto>, Error> {
        let body = session.send(Method::Get, &path, None)?;
        Ok(serde_json::from_slice::<Page>(&body).map_err(|_| Error::Failed)?.items)
    };
    let channels = read(Q::new("/LiveTv/Channels").s("userId", &session.user).b("AddCurrentProgram", true)
        .s("Fields", "Overview,Genres").b("EnableUserData", true).i("ImageTypeLimit", 1)
        .s("EnableImageTypes", "Primary").build())?;
    let now_s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    // The schedule is a nicety: a guide that will not say leaves the programmes out, not the
    // channels, and each keeps the one on now that the channel list carried.
    let (upcoming,program_data) = if channels.is_empty() { (Vec::new(),Vec::new()) } else {
        std::thread::scope(|scope| {
            let read = &read;
            let user = &session.user;
            let channel_count=channels.len() as i64;
            let schedule=nj_base::task::beside(scope,"live-guide", move || read(Q::new("/LiveTv/Programs").s("UserId",user)
                .s("MinEndDate",&iso(now_s)).s("MaxStartDate",&iso(now_s+HORIZON_S))
                .s("SortBy","StartDate").s("Fields","Overview,Genres,IsHD").i("ImageTypeLimit",1).s("EnableImageTypes","Primary")
                .b("EnableUserData",false).i("Limit",PER_CHANNEL*channel_count).build()).unwrap_or_default());
            let asks: Vec<_> = ProgramSection::ALL.into_iter().map(|section| {
                let worker = nj_base::task::beside(scope,"live-programs",move || read(section.query(user)).ok());
                (section,worker)
            }).collect();
            let programs:Vec<_>=asks.into_iter().map(|(section,worker)|(section,worker.finish())).collect();
            (schedule.finish(),programs)
        })
    };
    if !session.is_current() { return Err(Error::Forbidden); }
    let read_unix_s=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(now_s,|d|d.as_secs() as i64);
    let programs=program_data.into_iter().map(|(section,items)|ProgramShelf{section,
        cards:items.map(|items|items.iter().take(section.limit()).filter_map(|item|program_card(item,section,read_unix_s)).collect())
    }).collect();
    Ok(Guide { range:guide_dates::read_range(&session).ok(), channels: assemble(channels, &upcoming, read_unix_s), programs, read_unix_s })
}

/// The channels, each with its programmes of `upcoming` and its `CurrentProgram`, in start order:
/// none that has ended by `now_s`, and none overlapping one that starts before it (a guide that
/// lists two at once keeps the earlier).
fn program_card(item:&BaseItemDto,section:ProgramSection,now_s:i64)->Option<ProgramCard>{
    let channel_id=item.channel_id.clone().filter(|id|!id.is_empty())?;
    let programme=convert_programme(item,now_s)?;
    if programme.id.is_empty(){return None;}
    let thumb=super::images::thumb(item);
    let backdrop=super::images::backdrop(item);
    let artwork=if section==ProgramSection::OnNow{[thumb,backdrop,programme.thumb.clone()]}
        else{[programme.thumb.clone(),thumb,backdrop]}.into_iter().find(|key|!key.is_empty()).unwrap_or_default();
    Some(ProgramCard{channel_id,programme,artwork})
}

/// The stock expanded category list, bound to the account that selected the heading.
pub(crate) fn program_page(sid:ServerId,binding:(u32,u32),section:ProgramSection,start:usize,options:program_preferences::Options)->Result<ProgramPage,Error>{
    let session=capture(sid,binding)?;
    let response=session.send(Method::Get,&section.request(&session.user,Some(start),Some(options.sort)),None)?;
    let page:Page=serde_json::from_slice(&response).map_err(|_|Error::Failed)?;
    let read_unix_s=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0,|d|d.as_secs() as i64);
    let received=page.items.len().min(PROGRAM_PAGE_SIZE);
    let total=page.total_record_count.max(start.saturating_add(received));
    let cards=page.items.iter().take(received).filter_map(|item|{
        let mut card=program_card(item,section,read_unix_s)?;
        use program_preferences::Image;
        let selected=match options.view.image{
            Image::Primary|Image::List=>String::new(),
            Image::Banner=>super::images::art_path(&item.id,"banner",item.image_tags.get("Banner").map(String::as_str)),
            Image::Disc=>super::images::art_path(&item.id,"disc",item.image_tags.get("Disc").map(String::as_str)),
            Image::Logo=>super::images::art_path(&item.id,"clearLogo",item.image_tags.get("Logo").map(String::as_str)),
            Image::Thumb=>super::images::art_path(&item.id,"thumbLand",item.image_tags.get("Thumb").map(String::as_str)),
        };
        if !selected.is_empty(){card.artwork=selected;}
        Some(card)
    }).collect();
    Ok(ProgramPage{section,cards,start,received,total,read_unix_s})
}

fn episode_caption(p: &BaseItemDto) -> String {
    if !p.is_series.unwrap_or(false) {
        return String::new();
    }
    let number = match (p.parent_index_number, p.index_number) {
        (Some(season), Some(episode)) => format!("S{season}:E{episode}"),
        (None, Some(episode)) => format!("E{episode}"),
        _ => String::new(),
    };
    match (number.is_empty(), p.episode_title.as_deref().filter(|title| !title.is_empty())) {
        (false, Some(title)) => format!("{number} - {title}"),
        (true, Some(title)) => title.to_owned(),
        (_, None) => number,
    }
}

fn convert_programme(p: &BaseItemDto, now_s: i64) -> Option<Programme> {
        let start = iso_to_unix(p.start_date.as_deref()?);
        let end = iso_to_unix(p.end_date.as_deref()?);
        (start > 0 && end > start).then(|| Programme {
            id: p.id.clone(),
            name: p.name.clone(),
            overview: p.overview.clone().unwrap_or_default(),
            genres: p.genres.clone(),
            thumb: super::images::primary(p),
            episode_caption: episode_caption(p),
            flags: guide_options::Flags::from_item(p),
            start_ms: (start - now_s) * 1000,
            end_ms: (end - now_s) * 1000,
        })
    }

fn assemble(channels: Vec<BaseItemDto>, upcoming: &[BaseItemDto], now_s: i64) -> Vec<Channel> {
    let numbers = super::convert::lineup_numbers(&channels);
    channels.into_iter().zip(numbers).map(|(mut item, number)| {
        let mut all: Vec<Programme> = item.current_program.take().and_then(|p| convert_programme(&p,now_s)).into_iter()
            .chain(upcoming.iter().filter(|p| p.channel_id.as_deref() == Some(item.id.as_str()))
                .filter_map(|p| convert_programme(p,now_s)))
            .filter(|p| p.end_ms > 0)
            .collect();
        all.sort_by_key(|p| (p.start_ms, p.end_ms));
        let mut programmes: Vec<Programme> = Vec::with_capacity(all.len());
        for p in all {
            if programmes.last().is_none_or(|last| p.start_ms >= last.end_ms) { programmes.push(p); }
        }
        let favourite = item.user_data.as_ref().is_some_and(|data| data.is_favorite);
        Channel { number, favourite, item, programmes }
    }).collect()
}

/// Mark channel `id` a favourite of `sid`'s signed-in user (`on`), or unmark it:
/// `POST`/`DELETE /UserFavoriteItems/{id}`, the server's own favourites, which every client shares.
pub(crate) fn set_favourite(sid: ServerId, binding: (u32, u32), id: &str, on: bool) -> Result<(), Error> {
    let session = capture(sid, binding)?;
    let path = Q::new(format!("/UserFavoriteItems/{}", super::ids::normalize(id))).s("userId", &session.user).build();
    session.send(if on { Method::Post } else { Method::Delete }, &path, None)?;
    Ok(())
}

/// Unix seconds as the UTC timestamp the server's date filters read.
fn iso(unix_s: i64) -> String {
    let days = unix_s.div_euclid(86_400);
    let secs = unix_s.rem_euclid(86_400);
    // civil from days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", secs / 3600, secs % 3600 / 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn programme(channel: &str, name: &str, start: &str, end: &str) -> BaseItemDto {
        BaseItemDto { name: name.into(), channel_id: Some(channel.into()),
            start_date: Some(start.into()), end_date: Some(end.into()), ..Default::default() }
    }

    #[test]
    fn stock_program_sections_use_the_server_categories_and_bounded_limits() {
        let now=ProgramSection::OnNow.query("viewer");
        assert!(now.starts_with("/LiveTv/Programs/Recommended?"));
        assert!(now.contains("IsAiring=true") && now.contains("Limit=24"));
        let shows=ProgramSection::Shows.query("viewer");
        assert!(shows.starts_with("/LiveTv/Programs?"));
        assert!(shows.contains("IsSeries=true") && shows.contains("IsMovie=false") && shows.contains("HasAired=false") && shows.contains("Limit=12"));
        assert!(ProgramSection::News.query("viewer").contains("IsNews=true"));
    }

    #[test]
    fn a_timestamp_reads_back_as_the_same_instant() {
        for s in ["2026-12-07T04:30:00Z", "2024-02-29T23:59:59Z", "1999-12-31T00:00:00Z"] {
            assert_eq!(iso(iso_to_unix(s)), s);
        }
    }

    #[test]
    fn each_channel_carries_its_programmes_in_order_from_the_one_on_now() {
        let now = iso_to_unix("2026-12-07T04:40:00Z");
        let mut one = BaseItemDto { id: "c1".into(), name: "One".into(), number: Some("1".into()), ..Default::default() };
        one.current_program = Some(Box::new(programme("c1", "Test Card Hour", "2026-12-07T04:00:00Z", "2026-12-07T05:00:00Z")));
        let two = BaseItemDto { id: "c2".into(), name: "Two".into(), ..Default::default() };
        let upcoming = [
            programme("c2", "Later on two", "2026-12-07T06:00:00Z", "2026-12-07T07:00:00Z"),
            programme("c1", "The Tone Show", "2026-12-07T05:00:00Z", "2026-12-07T05:30:00Z"),
            programme("c1", "Bars After Dark", "2026-12-07T05:30:00Z", "2026-12-07T06:00:00Z"),
            programme("c2", "Sooner on two", "2026-12-07T05:00:00Z", "2026-12-07T06:00:00Z"),
        ];
        let guide = assemble(vec![one, two], &upcoming, now);
        let names = |c: &Channel| c.programmes.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        assert_eq!(guide.iter().map(|c| c.item.name.as_str()).collect::<Vec<_>>(), ["One", "Two"]);
        assert_eq!(guide[0].number, "1");
        assert_eq!(names(&guide[0]), ["Test Card Hour", "The Tone Show", "Bars After Dark"]);
        assert_eq!(guide[0].on_at(0), Some(&Programme { name: "Test Card Hour".into(), overview: String::new(),
            start_ms: -40 * 60_000, end_ms: 20 * 60_000, ..Default::default() }));
        assert_eq!(guide[0].after(0).map(|p| (p.name.as_str(), p.start_ms)), Some(("The Tone Show", 20 * 60_000)));
        // Nothing on air: the next is the soonest to start.
        assert_eq!(guide[1].on_at(0), None);
        assert_eq!(names(&guide[1]), ["Sooner on two", "Later on two"]);
    }

    /// The schedule repeats the programme on now, and a guide may list two at once: each shows once.
    #[test]
    fn a_programme_listed_twice_or_overlapping_shows_once() {
        let now = iso_to_unix("2026-12-07T04:40:00Z");
        let mut one = BaseItemDto { id: "c1".into(), ..Default::default() };
        one.current_program = Some(Box::new(programme("c1", "On now", "2026-12-07T04:00:00Z", "2026-12-07T05:00:00Z")));
        let upcoming = [
            programme("c1", "On now", "2026-12-07T04:00:00Z", "2026-12-07T05:00:00Z"),
            programme("c1", "Clash", "2026-12-07T04:30:00Z", "2026-12-07T05:30:00Z"),
            programme("c1", "After", "2026-12-07T05:00:00Z", "2026-12-07T06:00:00Z"),
        ];
        let guide = assemble(vec![one], &upcoming, now);
        assert_eq!(guide[0].programmes.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["On now", "After"]);
    }

    #[test]
    fn a_programme_that_has_already_ended_is_not_on_now() {
        let now = iso_to_unix("2026-12-07T05:10:00Z");
        let mut one = BaseItemDto { id: "c1".into(), ..Default::default() };
        one.current_program = Some(Box::new(programme("c1", "Over", "2026-12-07T04:00:00Z", "2026-12-07T05:00:00Z")));
        assert!(assemble(vec![one], &[], now)[0].programmes.is_empty());
    }
}
