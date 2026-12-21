//! Signed guide range and on-demand programme pages for an actual selected local day.
use super::{capture, convert_programme, iso, Error, Page, Programme};
use crate::catalog::ServerId;
use crate::http::Method;
use crate::jf::{api::Q, convert::iso_to_unix, ids, signed_in::SignedIn};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Range {
    pub start: i64,
    pub end: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct GuideInfo {
    start_date: String,
    end_date: String,
}

pub(super) fn read_range(session: &SignedIn) -> Result<Range, Error> {
    let body = session.send(Method::Get, "/LiveTv/GuideInfo", None)?;
    let info: GuideInfo = serde_json::from_slice(&body).map_err(|_| Error::Failed)?;
    let start = iso_to_unix(&info.start_date);
    let end = iso_to_unix(&info.end_date);
    if start <= 0 || end <= start {
        return Err(Error::Failed);
    }
    Ok(Range { start, end })
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Day {
    pub start: i64,
    pub end: i64,
    pub read_unix_s: i64,
    pub programmes: BTreeMap<String, Vec<Programme>>,
}

const PAGE_SIZE: usize = 512;

/// The server's start/end range is authoritative. Days are passed as absolute local calendar
/// boundaries by the native UI, including 23/25-hour transitions. Read pages off the UI loop.
pub(crate) fn day(sid: ServerId, binding: (u32, u32), start: i64, end: i64) -> Result<Day, Error> {
    let session = capture(sid, binding)?;
    let range = read_range(&session)?;
    if start <= 0
        || end <= start
        || end - start > 26 * 3600
        || start > range.end
        || end < range.start
    {
        return Err(Error::Failed);
    }
    let read_unix_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64);
    let mut programmes: BTreeMap<String, Vec<Programme>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut offset = 0usize;
    loop {
        let path = Q::new("/LiveTv/Programs")
            .s("UserId", &session.user)
            .s("MinEndDate", &iso(start))
            .s("MaxStartDate", &iso(end))
            .s("SortBy", "StartDate")
            .s("Fields", "Overview,Genres,ChannelInfo,IsHD")
            .s("EnableImageTypes", "Primary")
            .i("ImageTypeLimit", 1)
            .b("EnableUserData", false)
            .b("EnableTotalRecordCount", true)
            .i("StartIndex", offset as i64)
            .i("Limit", PAGE_SIZE as i64)
            .build();
        let body = session.send(Method::Get, &path, None)?;
        let page: Page = serde_json::from_slice(&body).map_err(|_| Error::Failed)?;
        let received = page.items.len();
        let before = seen.len();
        for item in page.items.into_iter().take(PAGE_SIZE) {
            let Some(channel) = item
                .channel_id
                .as_deref()
                .map(ids::normalize)
                .filter(|id| !id.is_empty())
            else {
                continue;
            };
            let Some(programme) = convert_programme(&item, read_unix_s) else {
                continue;
            };
            let id = ids::normalize(&programme.id);
            if id.is_empty() || !seen.insert((channel.clone(), id)) {
                continue;
            }
            if programme.end_ms <= (start - read_unix_s) * 1000
                || programme.start_ms >= (end - read_unix_s) * 1000
            {
                continue;
            }
            programmes.entry(channel).or_default().push(programme);
        }
        offset = offset.saturating_add(received);
        if received < PAGE_SIZE || offset >= page.total_record_count && page.total_record_count > 0
        {
            break;
        }
        // If a server ignores pagination, stop rather than repeatedly accepting the same page.
        if seen.len() == before {
            return Err(Error::Failed);
        }
    }
    for items in programmes.values_mut() {
        items.sort_by_key(|programme| (programme.start_ms, programme.end_ms));
    }
    Ok(Day {
        start,
        end,
        read_unix_s,
        programmes,
    })
}
