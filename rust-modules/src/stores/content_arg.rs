//! The identity of a content page (a detail, a person, a filmography, a collection), as the
//! navigation entry carries it. It is defined here, in the data layer, because a search hit names
//! the page it opens (`search::CollectionHit::route`); `screens::registry` re-exports it for the
//! screens and the app, which spell it `registry::ContentArg`.

/// A Jellyfin library and the heading shown on its recently added page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RecentLibraryRef {
    pub(crate) sid: crate::catalog::ServerId,
    pub(crate) section: i64,
    pub(crate) episodes: bool,
    pub(crate) name: String,
}

impl RecentLibraryRef {
    pub(crate) fn same_library(&self, other: &Self) -> bool {
        self.sid == other.sid && self.section == other.section && self.episodes == other.episodes
    }
}

/// An item's or person's identity travels with the navigation entry, never in a screen global.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ContentArg {
    Detail { sid: crate::catalog::ServerId, rk: String },
    Person { sid: crate::catalog::ServerId, key: String, guid: String, name: String, thumb: String },
    Filmography { sid: crate::catalog::ServerId, key: String },
    Collection(crate::catalog::collections::CollectionRef),
    RecentlyAdded(RecentLibraryRef),
    Favorites(crate::jf::favorites::FavoriteGroupRef),
    VideoLibrary(crate::jf::video_library::Library),
    UserPreferences(crate::jf::user_preferences::Preferences),
    GlobalSearch(crate::jf::global_search::Scope),
}

impl nj_machine::machine::LogicalState for ContentArg {
    fn write(&self, c: &mut nj_machine::machine::Canon) {
        match self {
            Self::Detail { sid, rk } => { c.u32(0).u32(u32::from(sid.raw())).str(rk); }
            Self::Person { sid, key, guid, name, thumb } => { c.u32(1).u32(u32::from(sid.raw())).str(key).str(guid).str(name).str(thumb); }
            Self::Filmography { sid, key } => { c.u32(2).u32(u32::from(sid.raw())).str(key); }
            Self::Collection(id) => {
                c.u32(3).u32(u32::from(id.sid.raw())).str(&id.rk).u64(id.sec as u64).u64(id.tag as u64).str(&id.name);
            }
            Self::RecentlyAdded(id) => {
                c.u32(4).u32(u32::from(id.sid.raw())).u64(id.section as u64).bool(id.episodes).str(&id.name);
            }
            Self::Favorites(id) => { c.u32(5); id.write(c); }
            Self::VideoLibrary(id) => { c.u32(6); id.write(c); }
            Self::UserPreferences(id) => { c.u32(7); id.write(c); }
            Self::GlobalSearch(id) => { c.u32(8); id.write(c); }
        }
    }
    fn probe(&self, out: &mut String) { out.push_str("content_arg"); }
}

impl ContentArg {
    pub(crate) fn same_item(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Detail { sid: a, rk: x }, Self::Detail { sid: b, rk: y }) =>
                a == b && x == y,
            (Self::Person { sid: a, key: x, guid: g, .. },
             Self::Person { sid: b, key: y, guid: h, .. }) =>
                if !g.is_empty() && !h.is_empty() { g == h } else { a == b && x == y },
            (Self::Filmography { sid: a, key: x }, Self::Filmography { sid: b, key: y }) =>
                a == b && x == y,
            (Self::Collection(a), Self::Collection(b)) => a.same_collection(b),
            (Self::RecentlyAdded(a), Self::RecentlyAdded(b)) => a.same_library(b),
            (Self::Favorites(a), Self::Favorites(b)) => a.same_group(b),
            (Self::GlobalSearch(a), Self::GlobalSearch(b)) => a == b,
            (Self::UserPreferences(a), Self::UserPreferences(b)) => a.sid==b.sid && a.binding==b.binding && a.page==b.page,
            (Self::VideoLibrary(a), Self::VideoLibrary(b)) => a.sid == b.sid && a.section == b.section && a.binding == b.binding,
            _ => false,
        }
    }
}
