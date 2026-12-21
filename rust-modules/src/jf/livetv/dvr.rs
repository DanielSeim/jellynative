//! Signed Live TV recording actions. The server owns timer identity, settings and recording
//! policy. Defaults are passed back intact as the official client does.
use super::Error;
use crate::catalog::ServerId;
use crate::http::Method;
use crate::jf::{
    api::Q,
    ids::normalize,
    models::{QueryResult, UserDto},
    signed_in::SignedIn,
};
use serde::Deserialize;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProgrammeTimers {
    pub can_manage: bool,
    pub is_series: bool,
    pub episode_title: Option<String>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub single: Option<String>,
    pub series: Option<String>,
    pub in_progress: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Record,
    RecordSeries,
    Cancel(String),
    CancelSeries(String),
}

#[derive(Deserialize)]
#[serde(default, rename_all = "PascalCase")]
#[derive(Default)]
struct ProgrammeDto {
    id: String,
    channel_id: Option<String>,
    is_series: Option<bool>,
    episode_title: Option<String>,
    parent_index_number: Option<i64>,
    index_number: Option<i64>,
    timer_id: Option<String>,
    series_timer_id: Option<String>,
    status: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct TimerDto {
    id: String,
    program_id: Option<String>,
    series_timer_id: Option<String>,
    status: Option<String>,
}

fn guid(value: &str) -> Result<String, Error> {
    let id = normalize(value);
    if id.len() == 32 {
        Ok(id)
    } else {
        Err(Error::Failed)
    }
}

fn capture(sid: ServerId, binding: (u32, u32)) -> Result<SignedIn, Error> {
    let session = SignedIn::capture(sid)?;
    if session.binding() != binding {
        return Err(Error::Forbidden);
    }
    Ok(session)
}

fn get<T: for<'de> Deserialize<'de>>(session: &SignedIn, path: &str) -> Result<T, Error> {
    let body = session.send(Method::Get, path, None)?;
    serde_json::from_slice(&body).map_err(|_| Error::Failed)
}

fn can_manage(session: &SignedIn) -> Result<bool, Error> {
    let user: UserDto = get(session, "/Users/Me")?;
    if normalize(&user.id) != normalize(&session.user) {
        return Err(Error::Forbidden);
    }
    Ok(user.policy.enable_live_tv_management)
}

fn state(
    session: &SignedIn,
    program_id: &str,
    managed: bool,
) -> Result<(ProgrammeDto, ProgrammeTimers), Error> {
    let path = Q::new(format!("/LiveTv/Programs/{program_id}"))
        .s("UserId", &session.user)
        .build();
    let item: ProgrammeDto = get(session, &path)?;
    if normalize(&item.id) != program_id {
        return Err(Error::Failed);
    }
    let mut result = ProgrammeTimers {
        can_manage: managed,
        is_series: item.is_series.unwrap_or(false),
        episode_title: item.episode_title.clone(),
        season: item.parent_index_number,
        episode: item.index_number,
        single: item.timer_id.clone().filter(|id| !id.is_empty()),
        series: item.series_timer_id.clone().filter(|id| !id.is_empty()),
        in_progress: item.status.as_deref() == Some("InProgress"),
    };
    if managed {
        let timers: QueryResult<TimerDto> = get(session, "/LiveTv/Timers")?;
        let current = timers.items.iter().find(|timer| {
            timer
                .program_id
                .as_deref()
                .is_some_and(|id| normalize(id) == program_id)
                && !matches!(
                    timer.status.as_deref(),
                    Some("Cancelled" | "Completed" | "Error")
                )
        });
        if let Some(timer) = current {
            result.single = Some(timer.id.clone());
            result.in_progress = timer.status.as_deref() == Some("InProgress");
            if let Some(id) = timer.series_timer_id.as_ref().filter(|id| !id.is_empty()) {
                result.series = Some(id.clone());
            }
        } else {
            result.single = None;
            result.in_progress = false;
        }
        if item.is_series.unwrap_or(false) {
            let series: QueryResult<TimerDto> = get(session, "/LiveTv/SeriesTimers")?;
            result.series = series
                .items
                .iter()
                .find(|timer| {
                    result.series.as_deref() == Some(timer.id.as_str())
                        || timer
                            .program_id
                            .as_deref()
                            .is_some_and(|id| normalize(id) == program_id)
                })
                .map(|timer| timer.id.clone());
        } else {
            result.series = None;
        }
    }
    Ok((item, result))
}

pub(crate) fn programme(
    sid: ServerId,
    binding: (u32, u32),
    program_id: &str,
) -> Result<ProgrammeTimers, Error> {
    let session = capture(sid, binding)?;
    let program_id = guid(program_id)?;
    let managed = can_manage(&session)?;
    state(&session, &program_id, managed).map(|(_, status)| status)
}

fn defaults(session: &SignedIn, item: &ProgrammeDto, program_id: &str) -> Result<Vec<u8>, Error> {
    let path = Q::new("/LiveTv/Timers/Defaults")
        .s("ProgramId", program_id)
        .build();
    let body = session.send(Method::Get, &path, None)?;
    let value: serde_json::Value = serde_json::from_slice(&body).map_err(|_| Error::Failed)?;
    let expected_channel = item
        .channel_id
        .as_deref()
        .map(normalize)
        .filter(|id| !id.is_empty())
        .ok_or(Error::Failed)?;
    if value
        .get("ProgramId")
        .and_then(|v| v.as_str())
        .map(normalize)
        .as_deref()
        != Some(program_id)
        || value
            .get("ChannelId")
            .and_then(|v| v.as_str())
            .map(normalize)
            .as_deref()
            != Some(expected_channel.as_str())
    {
        return Err(Error::Failed);
    }
    Ok(body)
}

pub(crate) fn change(
    sid: ServerId,
    binding: (u32, u32),
    program_id: &str,
    change: Change,
) -> Result<ProgrammeTimers, Error> {
    let session = capture(sid, binding)?;
    let program_id = guid(program_id)?;
    if !can_manage(&session)? {
        return Err(Error::Forbidden);
    }
    let (item, current) = state(&session, &program_id, true)?;
    match &change {
        Change::Record => {
            if current.single.is_some() {
                return Ok(current);
            }
            let body = defaults(&session, &item, &program_id)?;
            session.send(Method::Post, "/LiveTv/Timers", Some(&body))?;
        }
        Change::RecordSeries => {
            if !current.is_series {
                return Err(Error::Forbidden);
            }
            if current.series.is_some() {
                return Ok(current);
            }
            let body = defaults(&session, &item, &program_id)?;
            session.send(Method::Post, "/LiveTv/SeriesTimers", Some(&body))?;
        }
        Change::Cancel(id) => {
            if current.single.as_deref() != Some(id) {
                return Err(Error::Failed);
            }
            let id = guid(id)?;
            session.send(Method::Delete, &format!("/LiveTv/Timers/{id}"), None)?;
        }
        Change::CancelSeries(id) => {
            if current.series.as_deref() != Some(id) {
                return Err(Error::Failed);
            }
            let id = guid(id)?;
            session.send(Method::Delete, &format!("/LiveTv/SeriesTimers/{id}"), None)?;
        }
    }
    // The timer database may publish after the accepted HTTP request. Never resend a mutation
    // here: observe the signed-in state and allow an explicit retry to read it first.
    let mut last = None;
    for _ in 0..5 {
        let (_, status) = state(&session, &program_id, true)?;
        let observed = match &change {
            Change::Record => status.single.is_some(),
            Change::RecordSeries => status.series.is_some(),
            Change::Cancel(id) => status.single.as_deref() != Some(id),
            Change::CancelSeries(id) => status.series.as_deref() != Some(id),
        };
        if observed {
            return Ok(status);
        }
        last = Some(status);
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    last.ok_or(Error::Failed)
}
