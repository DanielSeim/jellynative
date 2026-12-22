//! The Jellyfin backend.
//!
//! A server registered as a Jellyfin [`seat`] is reached through [`Jf`]. The list stores (Home,
//! Library, Search, Person, Collection, Related) ask it for Jellyfin results directly — shelves,
//! pages and `BaseItemDto` rows — and build their screen rows from those. The detail page, the
//! player and the route planner still read the full item record [`convert`] assembles.
//!
//! * [`ids`] — Jellyfin GUIDs interned to the integer keys the app's types carry.
//! * [`ticks`] — 100 ns ticks ⇄ milliseconds.
//! * [`url`] — the `Authorization: MediaBrowser …` header, the per-user DeviceId and the
//!   `ApiKey=` query credential media URLs carry.
//! * [`models`] — the Jellyfin DTOs.
//! * [`images`] — artwork paths and the image request each resolves to.
//! * [`convert`] — DTO → the full item record the detail page and player read, markers.
//! * `api` / `playback` — the operations.
//! * [`address`] / [`store`] — what a typed server address can mean, and the kept sign-in.
#![allow(dead_code)]

pub mod address;
pub(crate) mod discovery;
mod api;
pub mod auth;
pub mod blurhash;
pub mod convert;
pub mod ids;
pub mod images;
pub(crate) mod livetv;
pub mod models;
pub(crate) mod music;
pub(crate) mod media_info;
pub(crate) mod media_delete;
pub(crate) mod media_refresh;
pub(crate) mod metadata_editor;
pub(crate) mod image_editor;
pub(crate) mod identify;
pub(crate) mod video_queue;
pub(crate) mod video_library;
pub(crate) mod user_preferences;
pub(crate) mod home_preferences;
pub(crate) mod video_preferences;
pub(crate) mod global_search;
pub(crate) mod playback;
pub(crate) mod playback_information;
pub mod plaintext;
pub(crate) mod playlists;
pub(crate) mod favorites;
pub(crate) mod preferences;
pub(crate) mod screensaver;
pub(crate) mod theme_media;
pub mod seat;
mod signed_in;
pub mod store;
pub(crate) mod subtitles;
pub(crate) mod syncplay;
pub mod ticks;
pub(crate) mod trickplay;
pub(crate) mod url;

pub use api::{Jf, JfHomeShelf, JfPage, JfSearch, JfShelf, ACTIVE_RECORDINGS_SHELF, HOME_AUDIO_RESUME, HOME_MUSIC_RECENT, LIVE_SHELF, MY_MEDIA_SHELF, NEXT_UP_SHELF, SEARCH_GROUPS};

#[cfg(test)]
pub(crate) mod live_tests;
