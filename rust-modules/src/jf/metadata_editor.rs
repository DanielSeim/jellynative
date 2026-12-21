//! Signed administrator editing over the stock Jellyfin item-update contract.
//! Keep the current server values of every nonedited property, and never retry a mutation
//! whose acceptance could not be verified.
use super::{
    api::Q,
    ids,
    music::Binding,
    signed_in::{RequestError, SignedIn},
};
use crate::catalog::ServerId;
use crate::http::Method;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Field {
    Name,
    OriginalTitle,
    SortName,
    DateCreated,
    CommunityRating,
    CriticRating,
    Tagline,
    Overview,
    PremiereDate,
    Year,
    OfficialRating,
    CustomRating,
    AspectRatio,
    Video3d,
    EpisodeNumber,
    SeasonNumber,
    AirsBeforeSeason,
    AirsAfterSeason,
    AirsBeforeEpisode,
    Provider(String),
    Genres,
    People,
    Studios,
    Tags,
    Language,
    Country,
    LockData,
    Enabled(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Text,
    Multiline,
    Date,
    Integer,
    Decimal,
    Options(Vec<Choice>),
    Toggle,
    Strings,
    People,
}

#[derive(Clone)]
pub(crate) struct Document {
    pub sid: ServerId,
    pub key: String,
    pub binding: Binding,
    item: Map<String, Value>,
    info: Value,
}

pub(crate) type Draft = BTreeMap<Field, Value>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Refused,
    Unavailable,
    Changed,
    Conflict,
    Invalid,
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

fn string(value: Option<&Value>) -> String {
    value.and_then(Value::as_str).unwrap_or_default().to_owned()
}
fn array(value: Option<&Value>) -> Vec<Value> {
    value.and_then(Value::as_array).cloned().unwrap_or_default()
}
fn date(value: Option<&Value>) -> Value {
    let value = string(value);
    json!(value
        .get(..10)
        .filter(|date| valid_date(date))
        .unwrap_or_default())
}
fn valid_date(value: &str) -> bool {
    if value.len() != 10
        || !value.is_ascii()
        || value.as_bytes()[4] != b'-'
        || value.as_bytes()[7] != b'-'
    {
        return false;
    }
    let Ok(year) = value[..4].parse::<u32>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = value[8..].parse::<u32>() else {
        return false;
    };
    if year == 0 || !(1..=12).contains(&month) {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ][month as usize - 1];
    (1..=days).contains(&day)
}

fn key(field: &Field) -> &'static str {
    match field {
        Field::Name => "Name",
        Field::OriginalTitle => "OriginalTitle",
        Field::SortName => "ForcedSortName",
        Field::DateCreated => "DateCreated",
        Field::CommunityRating => "CommunityRating",
        Field::CriticRating => "CriticRating",
        Field::Tagline => "Taglines",
        Field::Overview => "Overview",
        Field::PremiereDate => "PremiereDate",
        Field::Year => "ProductionYear",
        Field::OfficialRating => "OfficialRating",
        Field::CustomRating => "CustomRating",
        Field::AspectRatio => "AspectRatio",
        Field::Video3d => "Video3DFormat",
        Field::EpisodeNumber => "IndexNumber",
        Field::SeasonNumber => "ParentIndexNumber",
        Field::AirsBeforeSeason => "AirsBeforeSeasonNumber",
        Field::AirsAfterSeason => "AirsAfterSeasonNumber",
        Field::AirsBeforeEpisode => "AirsBeforeEpisodeNumber",
        Field::Provider(_) => "ProviderIds",
        Field::Genres => "Genres",
        Field::People => "People",
        Field::Studios => "Studios",
        Field::Tags => "Tags",
        Field::Language => "PreferredMetadataLanguage",
        Field::Country => "PreferredMetadataCountryCode",
        Field::LockData => "LockData",
        Field::Enabled(_) => "LockedFields",
    }
}

fn value(item: &Map<String, Value>, field: &Field) -> Value {
    let raw = item.get(key(field));
    match field {
        Field::DateCreated|Field::PremiereDate=>date(raw),
        Field::Tagline=>json!(array(raw).first().and_then(Value::as_str).unwrap_or_default()),
        Field::CommunityRating|Field::CriticRating|Field::Year|Field::EpisodeNumber|Field::SeasonNumber|
        Field::AirsBeforeSeason|Field::AirsAfterSeason|Field::AirsBeforeEpisode=>raw.filter(|v|v.is_number()).cloned().unwrap_or(Value::Null),
        Field::Provider(provider)=>json!(raw.and_then(Value::as_object).and_then(|map|map.iter().find(|(k,_)|k.eq_ignore_ascii_case(provider))).and_then(|(_,v)|v.as_str()).unwrap_or_default()),
        Field::Genres|Field::Tags=>json!(array(raw).into_iter().filter_map(|v|v.as_str().map(str::to_owned)).collect::<Vec<_>>()),
        Field::Studios=>json!(array(raw).into_iter().filter_map(|v|v.get("Name").and_then(Value::as_str).map(str::to_owned)).collect::<Vec<_>>()),
        Field::People=>json!(array(raw).into_iter().map(|person|json!({
            "Name":string(person.get("Name")),"Role":string(person.get("Role")),"Type":string(person.get("Type"))
        })).collect::<Vec<_>>()),
        Field::LockData=>json!(raw.and_then(Value::as_bool).unwrap_or(false)),
        Field::Enabled(name)=>json!(!array(raw).iter().any(|v|v.as_str()==Some(name))),
        _=>json!(string(raw)),
    }
}

fn choices(info: &Value, field: &str, value_key: &str, label_key: &str) -> Vec<Choice> {
    let mut list = vec![Choice {
        value: String::new(),
        label: String::new(),
    }];
    for row in array(info.get(field)) {
        let value = string(row.get(value_key));
        if !value.is_empty()
            && !list
                .iter()
                .any(|choice| choice.value.eq_ignore_ascii_case(&value))
        {
            let label = string(row.get(label_key));
            list.push(Choice {
                label: if label.is_empty() {
                    value.clone()
                } else {
                    label
                },
                value,
            });
        }
    }
    list
}

const ENABLED: &[&str] = &[
    "Name",
    "Overview",
    "Genres",
    "OfficialRating",
    "Cast",
    "ProductionLocations",
    "Studios",
    "Tags",
];
pub(crate) const PERSON_TYPES: &[&str] = &[
    "Unknown",
    "Actor",
    "Director",
    "Composer",
    "Writer",
    "GuestStar",
    "Producer",
    "Conductor",
    "Lyricist",
    "Arranger",
    "Engineer",
    "Mixer",
    "Remixer",
    "Creator",
    "Artist",
    "AlbumArtist",
    "Author",
    "Illustrator",
    "Penciller",
    "Inker",
    "Colorist",
    "Letterer",
    "CoverArtist",
    "Editor",
    "Translator",
];

impl Document {
    pub(crate) fn is_movie(&self) -> bool {
        self.item.get("Type").and_then(Value::as_str) == Some("Movie")
    }
    pub(crate) fn can_delete(&self) -> bool {
        self.item.get("CanDelete").and_then(Value::as_bool) == Some(true)
    }
    pub(crate) fn path(&self) -> String {
        string(self.item.get("Path"))
    }
    pub(crate) fn fields(&self) -> Vec<Field> {
        let mut fields = vec![
            Field::Name,
            Field::OriginalTitle,
            Field::SortName,
            Field::DateCreated,
        ];
        if self.item.get("Type").and_then(Value::as_str) == Some("Episode") {
            fields.extend([
                Field::SeasonNumber,
                Field::EpisodeNumber,
                Field::AirsBeforeSeason,
                Field::AirsAfterSeason,
                Field::AirsBeforeEpisode,
            ]);
        }
        fields.extend([
            Field::CommunityRating,
            Field::CriticRating,
            Field::Tagline,
            Field::Overview,
            Field::PremiereDate,
            Field::Year,
            Field::OfficialRating,
            Field::CustomRating,
            Field::AspectRatio,
            Field::Video3d,
        ]);
        for row in array(self.info.get("ExternalIdInfos")) {
            let provider = string(row.get("Key"));
            if !provider.is_empty() && !fields.contains(&Field::Provider(provider.clone())) {
                fields.push(Field::Provider(provider));
            }
        }
        fields.extend([
            Field::Genres,
            Field::People,
            Field::Studios,
            Field::Tags,
            Field::Language,
            Field::Country,
            Field::LockData,
        ]);
        fields.extend(
            ENABLED
                .iter()
                .map(|name| Field::Enabled((*name).to_owned())),
        );
        fields
    }
    pub(crate) fn provider_label(&self, provider: &str) -> String {
        array(self.info.get("ExternalIdInfos"))
            .iter()
            .find(|row| row.get("Key").and_then(Value::as_str) == Some(provider))
            .map(|row| string(row.get("Name")))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| provider.to_owned())
    }
    pub(crate) fn value(&self, field: &Field) -> Value {
        value(&self.item, field)
    }
    pub(crate) fn kind(&self, field: &Field) -> Kind {
        let kind = match field {
            Field::Overview => Kind::Multiline,
            Field::DateCreated | Field::PremiereDate => Kind::Date,
            Field::Year
            | Field::EpisodeNumber
            | Field::SeasonNumber
            | Field::AirsBeforeSeason
            | Field::AirsAfterSeason
            | Field::AirsBeforeEpisode => Kind::Integer,
            Field::CommunityRating | Field::CriticRating => Kind::Decimal,
            Field::OfficialRating | Field::CustomRating => {
                Kind::Options(choices(&self.info, "ParentalRatingOptions", "Name", "Name"))
            }
            Field::Language => Kind::Options(choices(
                &self.info,
                "Cultures",
                "TwoLetterISOLanguageName",
                "DisplayName",
            )),
            Field::Country => Kind::Options(choices(
                &self.info,
                "Countries",
                "TwoLetterISORegionName",
                "DisplayName",
            )),
            Field::Video3d => Kind::Options(
                [
                    "",
                    "HalfSideBySide",
                    "FullSideBySide",
                    "HalfTopAndBottom",
                    "FullTopAndBottom",
                    "MVC",
                ]
                .into_iter()
                .map(|raw| Choice {
                    value: raw.into(),
                    label: match raw {
                        "HalfSideBySide" => "HSBS",
                        "FullSideBySide" => "FSBS",
                        "HalfTopAndBottom" => "HTAB",
                        "FullTopAndBottom" => "FTAB",
                        _ => raw,
                    }
                    .into(),
                })
                .collect(),
            ),
            Field::Genres | Field::Studios | Field::Tags => Kind::Strings,
            Field::People => Kind::People,
            Field::LockData | Field::Enabled(_) => Kind::Toggle,
            _ => Kind::Text,
        };
        if let Kind::Options(mut options) = kind {
            let current = self.value(field);
            if let Some(raw) = current
                .as_str()
                .filter(|raw| !options.iter().any(|choice| choice.value == *raw))
            {
                options.push(Choice {
                    value: raw.to_owned(),
                    label: raw.to_owned(),
                });
            }
            Kind::Options(options)
        } else {
            kind
        }
    }
}

fn valid_string(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|s| s.len() <= 16384 && !s.contains('\0'))
}
pub(crate) fn valid(doc: &Document, field: &Field, value: &Value) -> bool {
    match doc.kind(field) {
        Kind::Text | Kind::Multiline => {
            valid_string(value)
                && (field != &Field::Name || value.as_str().is_some_and(|s| !s.trim().is_empty()))
        }
        Kind::Date => value
            .as_str()
            .is_some_and(|s| valid_date(s) || (s.is_empty() && field != &Field::DateCreated)),
        Kind::Integer => {
            value.is_null()
                || value.as_i64().is_some_and(|n| {
                    if field == &Field::Year {
                        (1..=9999).contains(&n)
                    } else {
                        (0..=99999).contains(&n)
                    }
                })
        }
        Kind::Decimal => {
            value.is_null()
                || value.as_f64().is_some_and(|n| {
                    n.is_finite()
                        && (0.0..=if field == &Field::CriticRating {
                            100.0
                        } else {
                            10.0
                        })
                            .contains(&n)
                })
        }
        Kind::Options(options) => value
            .as_str()
            .is_some_and(|raw| options.iter().any(|choice| choice.value == raw)),
        Kind::Toggle => value.is_boolean(),
        Kind::Strings => value.as_array().is_some_and(|rows| {
            rows.len() <= 500
                && rows
                    .iter()
                    .all(|v| valid_string(v) && v.as_str().is_some_and(|s| !s.trim().is_empty()))
        }),
        Kind::People => value.as_array().is_some_and(|rows| {
            rows.len() <= 500
                && rows.iter().all(|person| {
                    let name = person.get("Name");
                    let role = person.get("Role");
                    let t = person.get("Type").and_then(Value::as_str);
                    name.is_some_and(|v| {
                        valid_string(v) && v.as_str().is_some_and(|s| !s.trim().is_empty())
                    }) && role.is_some_and(valid_string)
                        && t.is_some_and(|t| PERSON_TYPES.contains(&t))
                })
        }),
    }
}

pub(crate) fn parse_text(doc: &Document, field: &Field, text: &str) -> Option<Value> {
    let value = match doc.kind(field) {
        Kind::Integer => {
            if text.trim().is_empty() {
                Value::Null
            } else {
                json!(text.trim().parse::<i64>().ok()?)
            }
        }
        Kind::Decimal => {
            if text.trim().is_empty() {
                Value::Null
            } else {
                let n = text.trim().replace(',', ".").parse::<f64>().ok()?;
                if !n.is_finite() {
                    return None;
                }
                json!(n)
            }
        }
        Kind::Text | Kind::Multiline | Kind::Date => json!(text),
        _ => return None,
    };
    valid(doc, field, &value).then_some(value)
}

fn apply(item: &mut Map<String, Value>, field: &Field, new: &Value) {
    let target = key(field);
    match field {
        Field::Provider(provider) => {
            let mut providers = item
                .get(target)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            if let Some(old) = providers
                .keys()
                .find(|k| k.eq_ignore_ascii_case(provider))
                .cloned()
            {
                providers.remove(&old);
            }
            if new.as_str().is_some_and(|s| !s.is_empty()) {
                providers.insert(provider.clone(), new.clone());
            }
            item.insert(target.into(), Value::Object(providers));
        }
        Field::Enabled(name) => {
            let mut locked = array(item.get(target));
            locked.retain(|v| v.as_str() != Some(name));
            if new == &Value::Bool(false) {
                locked.push(json!(name));
            }
            item.insert(target.into(), json!(locked));
        }
        Field::Tagline => {
            item.insert(
                target.into(),
                if new.as_str() == Some("") {
                    json!([])
                } else {
                    json!([new])
                },
            );
        }
        Field::Studios => {
            item.insert(
                target.into(),
                json!(array(Some(new))
                    .into_iter()
                    .map(|name| json!({"Name":name}))
                    .collect::<Vec<_>>()),
            );
        }
        Field::PremiereDate | Field::Video3d if new.as_str() == Some("") => {
            item.insert(target.into(), Value::Null);
        }
        _ => {
            item.insert(target.into(), new.clone());
        }
    }
}

fn admin(seat: &SignedIn) -> Result<(), Error> {
    let user = seat.send(Method::Get, "/Users/Me", None)?;
    if !super::media_refresh::administrator(&seat.user, &user) {
        return Err(Error::Refused);
    }
    Ok(())
}
fn seat(sid: ServerId, binding: Binding) -> Result<SignedIn, Error> {
    let seat = SignedIn::capture(sid)?;
    if seat.binding() != binding {
        return Err(Error::Changed);
    }
    admin(&seat)?;
    Ok(seat)
}
fn read_item(seat: &SignedIn, item: &str) -> Result<Map<String, Value>, Error> {
    let body = seat.send(
        Method::Get,
        &Q::new(format!("/Items/{item}"))
            .s("userId", &seat.user)
            .build(),
        None,
    )?;
    let raw: Map<String, Value> = serde_json::from_slice(&body).map_err(|_| Error::Unavailable)?;
    if ids::normalize(&string(raw.get("Id"))) != item
        || !matches!(
            raw.get("Type").and_then(Value::as_str),
            Some("Movie" | "Episode")
        )
    {
        return Err(Error::Refused);
    }
    Ok(raw)
}
pub(crate) fn open(sid: ServerId, binding: Binding, key: &str) -> Result<Document, Error> {
    let seat = seat(sid, binding)?;
    let item_id = ids::guid_of_key(key).ok_or(Error::Changed)?;
    let item = read_item(&seat, &item_id)?;
    let body = seat.send(
        Method::Get,
        &format!("/Items/{item_id}/MetadataEditor"),
        None,
    )?;
    let info = serde_json::from_slice(&body).map_err(|_| Error::Unavailable)?;
    Ok(Document {
        sid,
        key: key.to_owned(),
        binding,
        item,
        info,
    })
}

fn equal(field: &Field, left: &Value, right: &Value) -> bool {
    if matches!(field, Field::CommunityRating | Field::CriticRating) {
        if let (Some(left), Some(right)) = (left.as_f64(), right.as_f64()) {
            return left as f32 == right as f32;
        }
    }
    left == right
}

fn merge(
    doc: &Document,
    current: Map<String, Value>,
    draft: &Draft,
) -> Result<Map<String, Value>, Error> {
    let allowed = doc.fields();
    let mut merged = current;
    for (field, new) in draft {
        if !allowed.contains(field) || !valid(doc, field, new) {
            return Err(Error::Invalid);
        }
        let now = value(&merged, field);
        if !equal(field, &now, &doc.value(field)) && !equal(field, &now, new) {
            return Err(Error::Conflict);
        }
        if !equal(field, &now, new) {
            apply(&mut merged, field, new);
        }
    }
    Ok(merged)
}
pub(crate) fn save(doc: &Document, draft: &Draft) -> Result<Document, Error> {
    let seat = seat(doc.sid, doc.binding)?;
    let item_id = ids::guid_of_key(&doc.key).ok_or(Error::Changed)?;
    let current = read_item(&seat, &item_id)?;
    if current.get("Type") != doc.item.get("Type") {
        return Err(Error::Changed);
    }
    let updated = merge(doc, current.clone(), draft)?;
    if updated != current {
        // UpdateItem replaces these properties. Preserve their current server values,
        // without forwarding playback sources, paths, user state or other DTO members.
        const PROPERTIES: &[&str] = &[
            "Id",
            "Name",
            "ForcedSortName",
            "OriginalTitle",
            "CriticRating",
            "CommunityRating",
            "IndexNumber",
            "ParentIndexNumber",
            "Overview",
            "Genres",
            "AirsAfterSeasonNumber",
            "AirsBeforeEpisodeNumber",
            "AirsBeforeSeasonNumber",
            "Taglines",
            "Studios",
            "DateCreated",
            "EndDate",
            "PremiereDate",
            "ProductionYear",
            "OfficialRating",
            "CustomRating",
            "Tags",
            "ProductionLocations",
            "PreferredMetadataCountryCode",
            "PreferredMetadataLanguage",
            "AspectRatio",
            "LockData",
            "LockedFields",
            "ProviderIds",
            "Video3DFormat",
            "People",
        ];
        let mut payload = updated;
        payload.retain(|name, _| PROPERTIES.contains(&name.as_str()));
        if !draft.contains_key(&Field::People) {
            payload.remove("People");
        }
        // The server expects nonnull collection values for these replacement properties.
        for property in ["Genres", "Tags"] {
            if !payload.get(property).is_some_and(Value::is_array) {
                payload.insert(property.to_owned(), json!([]));
            }
        }
        if !payload.get("ProviderIds").is_some_and(Value::is_object) {
            payload.insert("ProviderIds".to_owned(), json!({}));
        }
        let body = serde_json::to_vec(&payload).map_err(|_| Error::Invalid)?;
        seat.send(Method::Post, &format!("/Items/{item_id}"), Some(&body))
            .map_err(|error| match error {
                RequestError::Refused => Error::Refused,
                RequestError::Changed => Error::Changed,
                RequestError::Unavailable => Error::Unconfirmed,
            })?;
    }
    let current = read_item(&seat, &item_id).map_err(|_| Error::Unconfirmed)?;
    if draft
        .iter()
        .any(|(field, new)| !equal(field, &value(&current, field), new))
    {
        return Err(Error::Unconfirmed);
    }
    Ok(Document {
        item: current,
        ..doc.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn doc() -> Document {
        Document{sid:ServerId::UNSET,key:"fixture".into(),binding:(1,1),
        item:json!({"Id":"fixture","Type":"Movie","Name":"Title","Overview":"Old","Tags":["keep"],"ProviderIds":{"Imdb":"fixture"}}).as_object().unwrap().clone(),
        info:json!({"ExternalIdInfos":[{"Key":"Imdb","Name":"IMDb"}]})}
    }
    #[test]
    fn only_drafted_fields_replace_current_values_and_concurrent_edits_refuse() {
        let doc = doc();
        let mut current = doc.item.clone();
        current.insert("Tags".into(), json!(["new"]));
        let draft = Draft::from([(Field::Name, json!("Edited"))]);
        let result = merge(&doc, current.clone(), &draft).unwrap();
        assert_eq!(result.get("Name"), Some(&json!("Edited")));
        assert_eq!(result.get("Tags"), Some(&json!(["new"])));
        current.insert("Name".into(), json!("Other"));
        assert_eq!(merge(&doc, current, &draft), Err(Error::Conflict));
    }
    #[test]
    fn editor_rejects_invalid_numbers_and_dates() {
        let doc = doc();
        assert!(parse_text(&doc, &Field::Name, "").is_none());
        assert!(parse_text(&doc, &Field::CommunityRating, "NaN").is_none());
        assert_eq!(
            parse_text(&doc, &Field::CommunityRating, "8,5"),
            Some(json!(8.5))
        );
        assert!(parse_text(&doc, &Field::PremiereDate, "2025-02-29").is_none());
        assert_eq!(
            parse_text(&doc, &Field::PremiereDate, "2024-02-29"),
            Some(json!("2024-02-29"))
        );
    }
    #[test]
    fn provider_edits_preserve_unrelated_keys_and_disable_only_selected_lock() {
        let doc = doc();
        let mut current = doc.item.clone();
        current.insert(
            "ProviderIds".into(),
            json!({"Imdb":"fixture","Other":"preserve"}),
        );
        current.insert("LockedFields".into(), json!(["Overview"]));
        let draft = Draft::from([
            (Field::Provider("Imdb".into()), json!("updated")),
            (Field::Enabled("Name".into()), json!(false)),
        ]);
        let updated = merge(&doc, current, &draft).unwrap();
        assert_eq!(
            updated.get("ProviderIds"),
            Some(&json!({"Imdb":"updated","Other":"preserve"}))
        );
        assert_eq!(
            updated.get("LockedFields"),
            Some(&json!(["Overview", "Name"]))
        );
    }
}
