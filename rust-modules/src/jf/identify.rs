//! Movie identification uses the stock signed search and apply endpoints. Provider results
//! are retained exactly as received; no user-supplied response can reach the mutation path.
use super::{
    api::Q,
    ids,
    music::Binding,
    signed_in::{RequestError, SignedIn},
};
use crate::{catalog::ServerId, http::Method};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub(crate) struct Target {
    pub sid: ServerId,
    pub key: String,
    pub binding: Binding,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Provider {
    pub key: String,
    pub name: String,
    #[serde(rename = "Type")]
    pub kind: Option<String>,
}
#[derive(Clone, Debug)]
pub(crate) struct Form {
    pub target: Target,
    pub path: String,
    pub providers: Vec<Provider>,
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Criteria {
    pub name: String,
    pub year: Option<u32>,
    pub ids: BTreeMap<String, String>,
}
#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    target: Target,
    pub name: String,
    pub year: Option<u32>,
    pub provider: String,
    pub image: String,
    raw: Value,
}
impl Candidate {
    pub(crate) fn art(&self) -> String {
        super::images::remote_preview(&self.image)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Error {
    Changed,
    Refused,
    Invalid,
    Unavailable,
    Unconfirmed,
}
impl From<RequestError> for Error {
    fn from(error: RequestError) -> Self {
        match error {
            RequestError::Changed => Self::Changed,
            RequestError::Refused => Self::Refused,
            RequestError::Unavailable => Self::Unavailable,
        }
    }
}
fn read(seat: &SignedIn, item: &str) -> Result<Value, Error> {
    let body = seat.send(
        Method::Get,
        &Q::new(format!("/Items/{item}"))
            .s("userId", &seat.user)
            .build(),
        None,
    )?;
    let value: Value = serde_json::from_slice(&body).map_err(|_| Error::Unavailable)?;
    if value
        .get("Id")
        .and_then(Value::as_str)
        .map(ids::normalize)
        .as_deref()
        != Some(item)
        || value.get("Type").and_then(Value::as_str) != Some("Movie")
    {
        return Err(Error::Refused);
    }
    Ok(value)
}
fn access(target: &Target) -> Result<(SignedIn, String, Value), Error> {
    let seat = SignedIn::capture(target.sid)?;
    if seat.binding() != target.binding {
        return Err(Error::Changed);
    }
    let user = seat.send(Method::Get, "/Users/Me", None)?;
    if !super::media_refresh::administrator(&seat.user, &user) {
        return Err(Error::Refused);
    }
    let item = ids::guid_of_key(&target.key).ok_or(Error::Changed)?;
    let raw = read(&seat, &item)?;
    Ok((seat, item, raw))
}
fn providers(seat: &SignedIn, item: &str) -> Result<Vec<Provider>, Error> {
    let body = seat.send(Method::Get, &format!("/Items/{item}/ExternalIdInfos"), None)?;
    let rows: Vec<Provider> = serde_json::from_slice(&body).map_err(|_| Error::Unavailable)?;
    let mut keys = std::collections::BTreeSet::new();
    Ok(rows
        .into_iter()
        .filter(|row| {
            !row.key.is_empty() && !row.name.is_empty() && keys.insert(row.key.to_ascii_lowercase())
        })
        .collect())
}
pub(crate) fn open(target: Target) -> Result<Form, Error> {
    let (seat, item, raw) = access(&target)?;
    let provider = providers(&seat, &item)?;
    let path = raw
        .get("Path")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Ok(Form {
        target,
        path,
        providers: provider,
    })
}
fn clean(value: &str) -> bool {
    value.len() <= 1024 && !value.contains('\0')
}
fn query(item: &str, criteria: &Criteria, available: &[Provider]) -> Result<Value, Error> {
    if !clean(&criteria.name)
        || criteria
            .year
            .is_some_and(|year| !(1800..=9999).contains(&year))
        || criteria
            .ids
            .iter()
            .any(|(key, value)| !clean(value) || !available.iter().any(|p| &p.key == key))
        || (criteria.name.trim().is_empty()
            && criteria.ids.values().all(|value| value.trim().is_empty()))
    {
        return Err(Error::Invalid);
    }
    let ids: Map<String, Value> = criteria
        .ids
        .iter()
        .filter(|(_, value)| !value.trim().is_empty())
        .map(|(key, value)| (key.clone(), json!(value.trim())))
        .collect();
    let mut search = Map::new();
    search.insert("ProviderIds".into(), Value::Object(ids));
    if !criteria.name.trim().is_empty() {
        search.insert("Name".into(), json!(criteria.name.trim()));
    }
    if let Some(year) = criteria.year {
        search.insert("Year".into(), json!(year));
    }
    Ok(json!({"ItemId":item,"SearchInfo":search}))
}
fn text(raw: &Value, key: &str) -> String {
    raw.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}
pub(crate) fn search(form: &Form, criteria: &Criteria) -> Result<Vec<Candidate>, Error> {
    let (seat, item, _) = access(&form.target)?;
    let available = providers(&seat, &item)?;
    let body =
        serde_json::to_vec(&query(&item, criteria, &available)?).map_err(|_| Error::Invalid)?;
    let body = seat.send(Method::Post, "/Items/RemoteSearch/Movie", Some(&body))?;
    let rows: Vec<Value> = serde_json::from_slice(&body).map_err(|_| Error::Unavailable)?;
    Ok(rows
        .into_iter()
        .filter_map(|raw| {
            let name = text(&raw, "Name");
            let provider = text(&raw, "SearchProviderName");
            if name.is_empty() || provider.is_empty() {
                return None;
            }
            let image = text(&raw, "ImageUrl");
            let year = raw
                .get("ProductionYear")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok());
            Some(Candidate {
                target: form.target.clone(),
                name,
                year,
                provider,
                image,
                raw,
            })
        })
        .collect())
}
fn confirms(actual: &Value, expected: &Map<String, Value>) -> bool {
    let Some(actual) = actual.get("ProviderIds").and_then(Value::as_object) else {
        return false;
    };
    !expected.is_empty()
        && expected.iter().all(|(key, value)| {
            value.as_str().is_some_and(|v| !v.is_empty())
                && actual
                    .iter()
                    .any(|(k, v)| k.eq_ignore_ascii_case(key) && v == value)
        })
}
pub(crate) fn apply(candidate: Candidate, replace_images: bool) -> Result<(), Error> {
    let (seat, item, _) = access(&candidate.target)?;
    let expected = candidate
        .raw
        .get("ProviderIds")
        .and_then(Value::as_object)
        .filter(|map| !map.is_empty())
        .ok_or(Error::Invalid)?;
    if expected
        .values()
        .any(|value| !value.as_str().is_some_and(|text| !text.is_empty()))
    {
        return Err(Error::Invalid);
    }
    let body = serde_json::to_vec(&candidate.raw).map_err(|_| Error::Invalid)?;
    let path = Q::new(format!("/Items/RemoteSearch/Apply/{item}"))
        .b("replaceAllImages", replace_images)
        .build();
    seat.send(Method::Post, &path, Some(&body))
        .map_err(|error| match error {
            RequestError::Changed => Error::Changed,
            RequestError::Refused => Error::Refused,
            RequestError::Unavailable => Error::Unconfirmed,
        })?;
    let actual = read(&seat, &item).map_err(|_| Error::Unconfirmed)?;
    if confirms(&actual, expected) {
        Ok(())
    } else {
        Err(Error::Unconfirmed)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_accepts_stock_name_year_or_current_provider_and_excludes_unset_fields() {
        let providers = [Provider {
            key: "Imdb".into(),
            name: "IMDb".into(),
            kind: None,
        }];
        let query = query(
            "synthetic",
            &Criteria {
                name: " Fixture Aurora ".into(),
                year: Some(2026),
                ids: BTreeMap::new(),
            },
            &providers,
        )
        .unwrap();
        assert_eq!(
            query,
            json!({"ItemId":"synthetic","SearchInfo":{"Name":"Fixture Aurora","Year":2026,"ProviderIds":{}}})
        );
        let only_id = Criteria {
            ids: BTreeMap::from([("Imdb".into(), "tt0000001".into())]),
            ..Default::default()
        };
        assert!(super::query("synthetic", &only_id, &providers).is_ok());
        assert_eq!(
            super::query("synthetic", &only_id, &[]),
            Err(Error::Invalid)
        );
        assert_eq!(
            super::query("synthetic", &Criteria::default(), &providers),
            Err(Error::Invalid)
        );
    }
    #[test]
    fn acceptance_requires_exact_provider_identity_even_if_server_case_differs() {
        let expected = json!({"Imdb":"tt0000001","Tmdb":"123"});
        let expected = expected.as_object().unwrap();
        assert!(confirms(
            &json!({"ProviderIds":{"imdb":"tt0000001","TMDB":"123","Extra":"keep"}}),
            expected
        ));
        assert!(!confirms(
            &json!({"ProviderIds":{"Imdb":"tt0000002","Tmdb":"123"}}),
            expected
        ));
    }
}
