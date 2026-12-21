//! Stock expanded Live TV category list sorting, persisted per signed viewer and category.
use super::{capture, ProgramSection};
use crate::catalog::ServerId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum SortBy {
    AirDate,
    #[default]
    Name,
    CommunityRating,
    ParentalRating,
    ReleaseDate,
    Runtime,
}
impl SortBy {
    pub(crate) const ALL: [Self; 6] = [
        Self::AirDate,
        Self::Name,
        Self::CommunityRating,
        Self::ParentalRating,
        Self::ReleaseDate,
        Self::Runtime,
    ];
    pub(super) fn query(self) -> &'static str {
        match self {
            Self::AirDate => "StartDate,SortName",
            Self::Name => "SortName",
            Self::CommunityRating => "CommunityRating,SortName",
            Self::ParentalRating => "OfficialRating,SortName",
            Self::ReleaseDate => "ProductionYear,PremiereDate,SortName",
            Self::Runtime => "Runtime,SortName",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Sort {
    pub by: SortBy,
    pub descending: bool,
}
impl Sort {
    pub(super) fn order(self) -> &'static str {
        if self.descending {
            "Descending"
        } else {
            "Ascending"
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Image {
    #[default]
    Primary,
    Banner,
    Disc,
    Logo,
    Thumb,
    List,
}
impl Image {
    pub(crate) const ALL: [Self; 6] = [
        Self::Primary,
        Self::Banner,
        Self::Disc,
        Self::Logo,
        Self::Thumb,
        Self::List,
    ];
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct View {
    pub image: Image,
    pub show_title: bool,
}
impl Default for View {
    fn default() -> Self {
        Self {
            image: Image::Primary,
            show_title: true,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Options {
    pub sort: Sort,
    pub view: View,
}

pub(crate) fn current(
    sid: ServerId,
    binding: Option<(u32, u32)>,
    section: ProgramSection,
) -> Options {
    if binding.is_none() || super::super::music::binding(sid) != binding {
        return Options::default();
    }
    super::super::store::current_program_options(section)
}
pub(crate) fn save(
    sid: ServerId,
    binding: (u32, u32),
    section: ProgramSection,
    options: Options,
) -> bool {
    let Ok(session) = capture(sid, binding) else {
        return false;
    };
    if !session.is_current() {
        return false;
    }
    let Some(client) = crate::catalog::client_for(sid) else {
        return false;
    };
    super::super::store::set_program_options(
        &client.origin().server_url(),
        &session.user,
        section,
        options,
    )
}
