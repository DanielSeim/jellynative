//! The faces every subtitle renderer starts with, and the order it adds them (plan D6).
//!
//! libass here runs with no font provider: it finds a face by FAMILY NAME among the faces handed
//! to `plx_ass_add_font`, and anything those faces lack falls to the default path (the CJK file,
//! with no coverage check). So Thai, Devanagari, Arabic and the other scripts of the account
//! language picker are reachable only because a face named for them is in the library:
//!
//!   * `appfont.ttf`, `appfont-bold.ttf` - Inter, the family the synthesized subtitle style names
//!     (`text_ass::header`). Bold also answers to the family **"PlxSubs"** (a name record under
//!     Windows langID 0x0407), as cut upstream in PlxNative.
//!   * `fonts/subs/NotoSans<Script>-Bold.ttf` - one per script, cut by `tools/cut-noto-subs.py`,
//!     listed in `fonts/subs/manifest.json`. Each answers to "PlxSubs" and "Inter" as well as to its
//!     own name, and carries no Latin, digit or punctuation codepoint Inter Bold has.
//!
//! **The order is load-bearing.** libass breaks a tie between equally good members of a family by
//! the order they were added, and takes the first member for code 0 without a coverage check, so
//! both Inter faces go in before every Noto face: Latin, digits and punctuation can never be drawn
//! by a Noto face. The Noto faces follow in manifest order.
//!
//! **Read at create.** The files are read from disk each time a renderer is created, handed to
//! libass (`ass_add_font` copies the bytes) and dropped. Nothing here is a process-lifetime copy:
//! the resident cost is libass's one copy per live renderer.

use super::Fault;
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Inter Regular, then Inter Bold.
const INTER: [&str; 2] = ["appfont.ttf", "appfont-bold.ttf"];
/// Where the Noto faces and their manifest sit, under the app directory.
const SUBS_DIR: &str = "fonts/subs";
const MANIFEST: &str = "manifest.json";

#[derive(Deserialize)]
struct Manifest {
    faces: Vec<Entry>,
    #[serde(default)]
    appearance_faces: Vec<AppearanceEntry>,
}

#[derive(Deserialize)]
struct Entry {
    file: String,
}

#[derive(Deserialize)]
struct AppearanceEntry {
    file: String,
    family: String,
}

fn manifest(dir: &Path) -> Result<Manifest, Fault> {
    std::fs::read(dir.join(MANIFEST))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or(Fault::FontsUnavailable)
}

fn face_path(dir: &Path, file: &str) -> Result<PathBuf, Fault> {
    if file.is_empty() || !file.ends_with(".ttf") || file.contains(['/', '\\', '\0']) || file.starts_with('.') {
        return Err(Fault::FontsUnavailable);
    }
    Ok(dir.join(file))
}

/// The selected non-default font alone is added to a text-origin renderer.
pub(super) fn appearance(asset_dir: &Path, font: crate::catalog::session::SubtitleFont) -> Result<Vec<PathBuf>, Fault> {
    if font == crate::catalog::session::SubtitleFont::Default { return Ok(Vec::new()); }
    let dir = asset_dir.join(SUBS_DIR);
    let paths = manifest(&dir)?.appearance_faces.into_iter()
        .filter(|entry| entry.family == font.family())
        .map(|entry| face_path(&dir, &entry.file)).collect::<Result<Vec<_>, _>>()?;
    if paths.is_empty() { return Err(Fault::FontsUnavailable); }
    Ok(paths)
}

/// Every bundled face, in the order the renderer adds it. A missing or unreadable manifest is
/// `FontsUnavailable`, like a missing Inter: a package without them is broken, and subtitles that
/// silently lose a script are worse than a subtitle error that says why.
pub(super) fn bundled(asset_dir: &Path) -> Result<Vec<PathBuf>, Fault> {
    let dir = asset_dir.join(SUBS_DIR);
    let manifest = manifest(&dir)?;
    if manifest.faces.is_empty() {
        return Err(Fault::FontsUnavailable);
    }
    let mut files: Vec<PathBuf> = INTER.iter().map(|name| asset_dir.join(name)).collect();
    for entry in manifest.faces {
        files.push(face_path(&dir, &entry.file)?);
    }
    Ok(files)
}

#[cfg(test)]
mod tests;
