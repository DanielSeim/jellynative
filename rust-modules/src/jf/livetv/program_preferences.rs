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

pub(crate) fn current(sid: ServerId, binding: Option<(u32, u32)>, section: ProgramSection) -> Sort {
    if binding.is_none() || super::super::music::binding(sid) != binding {
        return Sort::default();
    }
    super::super::store::current_program_sort(section)
}
pub(crate) fn save(
    sid: ServerId,
    binding: (u32, u32),
    section: ProgramSection,
    sort: Sort,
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
    super::super::store::set_program_sort(
        &client.origin().server_url(),
        &session.user,
        section,
        sort,
    )
}
