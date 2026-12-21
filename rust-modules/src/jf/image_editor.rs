//! Signed administrator artwork editor. Every mutation rechecks the exact item and image.
use super::{
    api::Q,
    ids,
    music::Binding,
    signed_in::{RequestError, SignedIn},
};
use crate::{catalog::ServerId, http::Method};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub(crate) enum ImageType {
    Primary,
    Art,
    Backdrop,
    Banner,
    Logo,
    Thumb,
    Disc,
    Box,
    BoxRear,
    Menu,
    Screenshot,
}
impl ImageType {
    pub(crate) const ALL: [Self; 11] = [
        Self::Primary,
        Self::Art,
        Self::Backdrop,
        Self::Banner,
        Self::Logo,
        Self::Thumb,
        Self::Disc,
        Self::Box,
        Self::BoxRear,
        Self::Menu,
        Self::Screenshot,
    ];
    pub(crate) fn wire(self) -> &'static str {
        match self {
            Self::Primary => "Primary",
            Self::Art => "Art",
            Self::Backdrop => "Backdrop",
            Self::Banner => "Banner",
            Self::Logo => "Logo",
            Self::Thumb => "Thumb",
            Self::Disc => "Disc",
            Self::Box => "Box",
            Self::BoxRear => "BoxRear",
            Self::Menu => "Menu",
            Self::Screenshot => "Screenshot",
        }
    }
    pub(crate) fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|ty| ty.wire() == text)
    }
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Image {
    pub image_type: ImageType,
    pub image_index: Option<u32>,
    #[serde(default)]
    pub image_tag: String,
    #[serde(default)]
    pub path: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}
impl Image {
    pub(crate) fn index(&self) -> u32 {
        self.image_index.unwrap_or(0)
    }
    pub(crate) fn art(&self, key: &str) -> String {
        let Some(guid) = ids::guid_of_key(key) else {
            return String::new();
        };
        super::images::art_path(
            &guid,
            &format!("editor-{}-{}", self.image_type.wire(), self.index()),
            Some(&self.image_tag),
        )
    }
    fn same(&self, other: &Self) -> bool {
        !self.image_tag.is_empty()
            && self.image_type == other.image_type
            && self.index() == other.index()
            && self.image_tag == other.image_tag
            && self.path == other.path
    }
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Provider {
    pub name: String,
    #[serde(default)]
    supported_images: Vec<String>,
}
#[derive(Clone, Debug)]
pub(crate) struct Document {
    pub target: Target,
    pub images: Vec<Image>,
    pub providers: Vec<Provider>,
}
impl Document {
    pub(crate) fn providers_for(&self, kind: ImageType) -> impl Iterator<Item = &str> {
        self.providers
            .iter()
            .filter(move |p| p.supported_images.iter().any(|ty| ty == kind.wire()))
            .map(|p| p.name.as_str())
    }
}
#[derive(Clone, Debug)]
pub(crate) struct Target {
    pub sid: ServerId,
    pub key: String,
    pub binding: Binding,
}
#[derive(Clone, Debug)]
pub(crate) enum Mutation {
    Delete(Image),
    Swap { from: Image, to: Image },
    Download(RemoteImage),
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct RemoteImage {
    #[serde(rename = "Type")]
    pub kind: ImageType,
    pub provider_name: String,
    pub url: String,
    pub thumbnail_url: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub language: Option<String>,
}
impl RemoteImage {
    pub(crate) fn art(&self) -> String {
        super::images::remote_preview(self.thumbnail_url.as_deref().unwrap_or(&self.url))
    }
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Results {
    #[serde(default)]
    pub images: Vec<RemoteImage>,
    #[serde(default)]
    pub total_record_count: usize,
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Search {
    pub kind: Option<ImageType>,
    pub provider: Option<String>,
    pub all_languages: bool,
    pub start: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Error {
    Changed,
    Refused,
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
fn seat(target: &Target) -> Result<(SignedIn, String), Error> {
    let seat = SignedIn::capture(target.sid)?;
    if seat.binding() != target.binding {
        return Err(Error::Changed);
    }
    let me = seat.send(Method::Get, "/Users/Me", None)?;
    if !super::media_refresh::administrator(&seat.user, &me) {
        return Err(Error::Refused);
    }
    let item = ids::guid_of_key(&target.key).ok_or(Error::Changed)?;
    let raw = seat.send(
        Method::Get,
        &Q::new(format!("/Items/{item}"))
            .s("userId", &seat.user)
            .build(),
        None,
    )?;
    let dto: super::models::BaseItemDto =
        serde_json::from_slice(&raw).map_err(|_| Error::Unavailable)?;
    if ids::normalize(&dto.id) != item || !matches!(dto.kind.as_str(), "Movie" | "Episode") {
        return Err(Error::Refused);
    }
    Ok((seat, item))
}
fn list(seat: &SignedIn, item: &str) -> Result<Vec<Image>, Error> {
    let raw = seat.send(Method::Get, &format!("/Items/{item}/Images"), None)?;
    // Ignore chapter and future unrelated image kinds, but keep the precise item rows.
    let values: Vec<serde_json::Value> =
        serde_json::from_slice(&raw).map_err(|_| Error::Unavailable)?;
    let mut images = Vec::new();
    for row in values {
        if row
            .get("ImageType")
            .and_then(serde_json::Value::as_str)
            .and_then(ImageType::parse)
            .is_none()
        {
            continue;
        }
        let image: Image = serde_json::from_value(row).map_err(|_| Error::Unavailable)?;
        images.push(image);
    }
    images.sort_by_key(|image| (image.image_type == ImageType::Backdrop, image.index()));
    Ok(images)
}
fn providers(seat: &SignedIn, item: &str) -> Result<Vec<Provider>, Error> {
    let raw = seat.send(
        Method::Get,
        &format!("/Items/{item}/RemoteImages/Providers"),
        None,
    )?;
    serde_json::from_slice(&raw).map_err(|_| Error::Unavailable)
}
pub(crate) fn open(target: Target) -> Result<Document, Error> {
    let (seat, item) = seat(&target)?;
    let images = list(&seat, &item)?;
    let providers = providers(&seat, &item)?;
    Ok(Document {
        target,
        images,
        providers,
    })
}
fn matching(images: &[Image], selected: &Image) -> bool {
    images.iter().filter(|image| image.same(selected)).count() == 1
        && images
            .iter()
            .filter(|image| {
                image.image_type == selected.image_type && image.index() == selected.index()
            })
            .count()
            == 1
}
fn search_signed(seat: &SignedIn, item: &str, search: &Search) -> Result<Results, Error> {
    let mut query = Q::new(format!("/Items/{item}/RemoteImages"))
        .b("includeAllLanguages", search.all_languages)
        .i("startIndex", search.start as i64)
        .i("limit", 30);
    if let Some(kind) = search.kind {
        query = query.s("type", kind.wire());
    }
    if let Some(provider) = &search.provider {
        query = query.s("providerName", provider);
    }
    let raw = seat.send(Method::Get, &query.build(), None)?;
    serde_json::from_slice(&raw).map_err(|_| Error::Unavailable)
}
pub(crate) fn search(target: &Target, search: &Search) -> Result<Results, Error> {
    let (seat, item) = seat(target)?;
    search_signed(&seat, &item, search)
}
fn send_mutation(seat: &SignedIn, method: Method, path: &str) -> Result<(), Error> {
    seat.send(method, path, None)
        .map(|_| ())
        .map_err(|error| match error {
            RequestError::Changed => Error::Changed,
            RequestError::Refused => Error::Refused,
            RequestError::Unavailable => Error::Unconfirmed,
        })
}
fn identities(images: &[Image], kind: ImageType) -> Vec<String> {
    images
        .iter()
        .filter(|image| image.image_type == kind)
        .map(|i| i.image_tag.clone())
        .collect()
}
pub(crate) fn mutate(target: &Target, operation: Mutation) -> Result<Document, Error> {
    let (seat, item) = seat(target)?;
    let current = list(&seat, &item)?;
    let verify = match &operation {
        Mutation::Delete(image) => {
            if !matching(&current, image) {
                return Err(Error::Changed);
            }
            let mut expected = identities(&current, image.image_type);
            let Some(index) = expected.iter().position(|tag| tag == &image.image_tag) else {
                return Err(Error::Changed);
            };
            // Tags distinguish remote-visible image identities; reject ambiguous duplicates.
            if expected
                .iter()
                .filter(|tag| *tag == &image.image_tag)
                .count()
                != 1
            {
                return Err(Error::Changed);
            }
            expected.remove(index);
            send_mutation(
                &seat,
                Method::Delete,
                &format!(
                    "/Items/{item}/Images/{}/{}",
                    image.image_type.wire(),
                    image.index()
                ),
            )?;
            Some((image.image_type, expected))
        }
        Mutation::Swap { from, to } => {
            if from.image_type != ImageType::Backdrop
                || to.image_type != from.image_type
                || from.index().abs_diff(to.index()) != 1
                || !matching(&current, from)
                || !matching(&current, to)
                || from.image_tag == to.image_tag
            {
                return Err(Error::Changed);
            }
            let mut expected = identities(&current, from.image_type);
            let (Some(a), Some(b)) = (
                expected.iter().position(|tag| tag == &from.image_tag),
                expected.iter().position(|tag| tag == &to.image_tag),
            ) else {
                return Err(Error::Changed);
            };
            expected.swap(a, b);
            let path = Q::new(format!(
                "/Items/{item}/Images/{}/{}/Index",
                from.image_type.wire(),
                from.index()
            ))
            .i("newIndex", to.index() as i64)
            .build();
            send_mutation(&seat, Method::Post, &path)?;
            Some((from.image_type, expected))
        }
        Mutation::Download(image) => {
            if !image.url.starts_with("https://") && !image.url.starts_with("http://") {
                return Err(Error::Refused);
            }
            // The chosen URL is never assembled from user input: it must still be a result from
            // this item's provider. Enumerate the provider's signed results with a bounded page.
            let mut found = false;
            for start in (0..990).step_by(30) {
                let page = search_signed(
                    &seat,
                    &item,
                    &Search {
                        kind: Some(image.kind),
                        provider: Some(image.provider_name.clone()),
                        all_languages: true,
                        start,
                    },
                )?;
                if page.images.iter().any(|candidate| {
                    candidate.kind == image.kind
                        && candidate.provider_name == image.provider_name
                        && candidate.url == image.url
                }) {
                    found = true;
                    break;
                }
                if start + page.images.len() >= page.total_record_count || page.images.is_empty() {
                    break;
                }
            }
            if !found {
                return Err(Error::Changed);
            }
            let path = Q::new(format!("/Items/{item}/RemoteImages/Download"))
                .s("type", image.kind.wire())
                .s("imageUrl", &image.url)
                .build();
            send_mutation(&seat, Method::Post, &path)?;
            None
        }
    };
    let images = list(&seat, &item).map_err(|_| Error::Unconfirmed)?;
    if let Some((kind, expected)) = verify {
        if identities(&images, kind) != expected {
            return Err(Error::Unconfirmed);
        }
    } else if let Mutation::Download(image) = operation {
        if identities(&images, image.kind) == identities(&current, image.kind) {
            return Err(Error::Unconfirmed);
        }
    }
    let providers = providers(&seat, &item).map_err(|_| Error::Unconfirmed)?;
    Ok(Document {
        target: target.clone(),
        images,
        providers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(tag: &str, index: u32) -> Image {
        Image {
            image_type: ImageType::Backdrop,
            image_index: Some(index),
            image_tag: tag.into(),
            path: format!("fixture-{index}"),
            width: Some(640),
            height: Some(360),
        }
    }
    #[test]
    fn exact_selected_slot_refuses_replaced_or_ambiguous_identity() {
        let selected = row("old", 0);
        assert!(matching(&[selected.clone(), row("other", 1)], &selected));
        assert!(!matching(&[row("changed", 0), row("old", 1)], &selected));
        assert!(!matching(&[selected.clone(), selected.clone()], &selected));
    }
}
