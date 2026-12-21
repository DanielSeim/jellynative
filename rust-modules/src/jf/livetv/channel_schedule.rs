//! Signed channel detail programme list, independent of the Guide's current date window.
use super::{capture, convert_programme, Error, Page, Programme};
use crate::catalog::ServerId;
use crate::http::Method;
use crate::jf::{api::Q, ids};
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
pub(crate) struct Schedule {
    pub channel: String,
    pub read_unix_s: i64,
    pub programmes: Vec<Programme>,
}

pub(crate) fn read(sid: ServerId, binding: (u32, u32), channel: &str) -> Result<Schedule, Error> {
    let session = capture(sid, binding)?;
    let channel = ids::normalize(channel);
    if channel.len() != 32 {
        return Err(Error::Failed);
    }
    let read_unix_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64);
    const LIMIT: usize = 512;
    let mut programmes = Vec::new();
    let mut seen = BTreeSet::new();
    let mut start = 0usize;
    loop {
        let path = Q::new("/LiveTv/Programs")
            .s("UserId", &session.user)
            .s("ChannelIds", &channel)
            .b("HasAired", false)
            .s("SortBy", "StartDate")
            .s("Fields", "Overview,Genres,IsHD")
            .b("EnableTotalRecordCount", true)
            .b("EnableUserData", false)
            .b("EnableImages", true)
            .s("EnableImageTypes", "Primary")
            .i("ImageTypeLimit", 1)
            .i("StartIndex", start as i64)
            .i("Limit", LIMIT as i64)
            .build();
        let body = session.send(Method::Get, &path, None)?;
        let page: Page = serde_json::from_slice(&body).map_err(|_| Error::Failed)?;
        let received = page.items.len();
        let before = seen.len();
        for item in page.items.into_iter().take(LIMIT) {
            if item
                .channel_id
                .as_deref()
                .is_none_or(|id| ids::normalize(id) != channel)
            {
                continue;
            }
            let Some(programme) = convert_programme(&item, read_unix_s) else {
                continue;
            };
            let id = ids::normalize(&programme.id);
            if id.is_empty() || !seen.insert(id) {
                continue;
            }
            if programme.end_ms > 0 {
                programmes.push(programme);
            }
        }
        start = start.saturating_add(received);
        if received < LIMIT || page.total_record_count > 0 && start >= page.total_record_count {
            break;
        }
        if seen.len() == before {
            return Err(Error::Failed);
        }
    }
    programmes.sort_by_key(|programme| (programme.start_ms, programme.end_ms));
    if !session.is_current() {
        return Err(Error::Forbidden);
    }
    Ok(Schedule {
        channel,
        read_unix_s,
        programmes,
    })
}
