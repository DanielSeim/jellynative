//! Complete account-bound episode queues. Server Random is paginated independently, so fetch
//! stable episode pages and apply one local permutation for the entire requested scope.
use super::{api::Q, ids, models::{BaseItemDto, QueryResult}, signed_in::SignedIn};
use crate::catalog::{QueueRow, ServerId};
use crate::http::Method;
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Scope {
    pub sid: ServerId,
    pub series: String,
    pub season: Option<String>,
}

pub(crate) fn shuffled(scope: &Scope, binding: (u32, u32), seed: u64) -> Option<Vec<QueueRow>> {
    let mut rows = ordered(scope, binding, None)?;
    permute(&mut rows, seed);
    Some(rows)
}

/// Capture the stock ordered queue from this episode through the end of its series.
pub(crate) fn suffix(scope: &Scope, binding: (u32, u32), selected: &str) -> Option<Vec<QueueRow>> {
    let guid = ids::guid_of_key(selected)?;
    let mut rows = ordered(scope, binding, Some(&guid))?;
    if rows.first()?.rk != selected { return None; }
    number(&mut rows);
    Some(rows)
}

fn ordered(scope: &Scope, binding: (u32, u32), start_item: Option<&str>) -> Option<Vec<QueueRow>> {
    let seat = SignedIn::capture(scope.sid).ok()?;
    if seat.binding() != binding || !seat.is_current() { return None; }
    let series = ids::guid_of_key(&scope.series)?;
    let season = match &scope.season { Some(key) => Some(ids::guid_of_key(key)?), None => None };
    let mut rows = Vec::new();
    let mut ids = HashSet::new();
    let mut total = None;
    loop {
        let start = rows.len();
        let mut query = Q::new(format!("/Shows/{series}/Episodes")).s("UserId", &seat.user)
            .s("Fields", super::api::PLAYABLE_FIELDS).b("IsMissing", false).i("StartIndex", start as i64)
            .i("Limit", 200).b("EnableTotalRecordCount", true);
        if let Some(season) = &season { query = query.s("SeasonId", season); }
        if let Some(start_item) = start_item { query = query.s("StartItemId", start_item); }
        let data = seat.send(Method::Get, &query.build(), None).ok()?;
        let page: QueryResult<BaseItemDto> = serde_json::from_slice(&data).ok()?;
        let count = usize::try_from(page.total_record_count).ok()?;
        if total.is_some_and(|prior| prior != count) || start > count || page.start_index != start as i64 || page.items.len() > count - start { return None; }
        total = Some(count);
        for item in page.items {
            if item.kind != "Episode" || !item.series_id.as_deref().is_some_and(|id| super::ids::normalize(id) == series)
                || season.as_ref().is_some_and(|season| !item.season_id.as_deref().is_some_and(|id| super::ids::normalize(id) == *season))
                || !ids.insert(super::ids::normalize(&item.id)) { return None; }
            let row = QueueRow::of(super::convert::item(&item, 0), scope.sid);
            if row.rk.is_empty() || row.rk == "0" { return None; }
            rows.push(row);
        }
        if rows.len() == count { break; }
        if rows.len() == start { return None; }
    }
    if rows.is_empty() || !seat.is_current() { return None; }
    Some(rows)
}

/// Sort a compact borrowed-key index once, then apply its permutation in place.
/// Both the catalog and queue retain the original seeded ordering without sorting large rows.
#[inline(never)]
fn destinations(keys: &[&str], seed: u64) -> Vec<usize> {
    let mut order: Vec<_> = keys.iter().enumerate().map(|(index, &key)| {
        let mut hash = DefaultHasher::new();
        (seed, key).hash(&mut hash);
        (hash.finish(), key, index)
    }).collect();
    order.sort_unstable();
    let mut result = vec![0; keys.len()];
    for (destination, (_, _, source)) in order.into_iter().enumerate() {
        result[source] = destination;
    }
    result
}

pub(super) fn permute_rows<T>(rows: &mut [T], seed: u64, key: fn(&T) -> &str) {
    let mut order = {
        let keys: Vec<_> = rows.iter().map(key).collect();
        destinations(&keys, seed)
    };
    for index in 0..rows.len() {
        while order[index] != index {
            let target = order[index];
            rows.swap(index, target);
            order.swap(index, target);
        }
    }
}

pub(super) fn permute(rows: &mut [QueueRow], seed: u64) {
    permute_rows(rows, seed, |row| &row.rk);
    number(rows);
}

pub(super) fn number(rows: &mut [QueueRow]) {
    for (index, row) in rows.iter_mut().enumerate() {
        row.item_id = index as i64 + 1;
        row.resume_ms = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_key_permutation_retains_the_original_seeded_order() {
        let mut expected = vec!["a", "b", "b", "c", "d", "e"];
        let mut actual = expected.clone();
        let seed = 51u64;
        expected.sort_by_cached_key(|key| {
            let mut hash = DefaultHasher::new();
            (seed, key).hash(&mut hash);
            (hash.finish(), *key)
        });
        permute_rows(&mut actual, seed, |key| key);
        assert_eq!(actual, expected);
    }

    #[test]
    fn full_shuffle_is_seeded_and_starts_every_episode_from_the_beginning() {
        let original: Vec<_> = (1..=16).map(|id| QueueRow { rk: id.to_string(), resume_ms: 500, ..Default::default() }).collect();
        let mut a = original.clone();
        let mut b = original.clone();
        permute(&mut a, 17);
        permute(&mut b, 17);
        assert_eq!(a, b);
        permute(&mut b, 29);
        assert_ne!(a, b);
        assert_eq!(a.iter().map(|row| &row.rk).collect::<HashSet<_>>(), original.iter().map(|row| &row.rk).collect());
        assert!(a.iter().enumerate().all(|(index, row)| row.resume_ms == 0 && row.item_id == index as i64 + 1));
    }
}
