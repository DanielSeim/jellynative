//! Search state for one mounted music library.

use super::{Action, MusicForm, Rows, write_row};
use crate::jf::music::{self, SearchKind};
use crate::ui::form::{RowKey, RowKind};
use crate::ui::table::Row;
use crate::ui::text_buffer::TextBuffer;
use nj_machine::machine::{Canon, TextEdit};
use nj_platform::i18n::msg;
use std::sync::mpsc::{Receiver, TryRecvError};

pub(super) const FIELD: u32 = super::BAND - 16;
const RESULT_BASE: u32 = 0x2000_0000;
const DEBOUNCE_US: u32 = 250_000;
const MAX_TERM_BYTES: usize = 512;

struct Hit {
    key: u32,
    row: music::Row,
}

#[derive(Default)]
struct Results {
    rows: Vec<Hit>,
    next: Option<usize>,
    receipt: Option<Receiver<Option<music::Page>>>,
    failed: bool,
}

pub(super) struct Search {
    draft: TextBuffer,
    term: String,
    delay: u32,
    editing: bool,
    shelves: [Results; 3],
    next_key: u32,
}

impl Default for Search {
    fn default() -> Self {
        Self { draft: TextBuffer::new(String::new(), 0), term: String::new(), delay: 0,
            editing: false, shelves: Default::default(), next_key: RESULT_BASE }
    }
}

impl Search {
    pub fn edit(&mut self, edit: &TextEdit) {
        if matches!(edit, TextEdit::Commit(text) if text.len() > MAX_TERM_BYTES) { return; }
        let mut next = self.draft.clone();
        next.edit(edit);
        if next.text().len() > MAX_TERM_BYTES { return; }
        self.draft = next;
        if self.term == self.draft.text().trim() { return; }
        self.term = self.draft.text().trim().to_owned();
        // Retiring receivers immediately prevents a reply to the previous term from entering
        // this publication, even if the worker has already sent it.
        self.shelves = Default::default();
        self.delay = if self.term.is_empty() { 0 } else { DEBOUNCE_US };
    }

    pub fn term(&self) -> &str { &self.term }
    pub fn editing(&self) -> bool { self.editing }
    pub fn set_editing(&mut self, editing: bool) { self.editing = editing; }

    pub fn due(&mut self, elapsed_us: u32) -> bool {
        if self.delay == 0 { return false; }
        self.delay = self.delay.saturating_sub(elapsed_us);
        if self.delay != 0 { return false; }
        for shelf in &mut self.shelves { shelf.next = Some(0); }
        true
    }

    pub fn next(&self, kind: SearchKind) -> Option<usize> {
        let shelf = &self.shelves[kind as usize];
        if shelf.receipt.is_some() { None } else { shelf.next }
    }

    pub fn requesting(&mut self, kind: SearchKind, receipt: Receiver<Option<music::Page>>) {
        let shelf = &mut self.shelves[kind as usize];
        shelf.receipt = Some(receipt);
        shelf.failed = false;
    }

    pub fn first(&self) -> Option<u32> {
        self.shelves.iter().find_map(|shelf| shelf.rows.first().map(|hit| hit.key))
    }

    pub fn poll(&mut self, selected: Option<Action>) -> (bool, Option<Action>) {
        let mut changed = false;
        let mut first_new = None;
        for (kind, shelf) in SearchKind::ALL.into_iter().zip(&mut self.shelves) {
            let Some(receipt) = &shelf.receipt else { continue; };
            let page = match receipt.try_recv() {
                Ok(page) => page,
                Err(TryRecvError::Disconnected) => None,
                Err(TryRecvError::Empty) => continue,
            };
            shelf.receipt = None;
            if let Some(page) = page {
                shelf.next = page.next;
                for row in page.rows {
                    if self.next_key >= super::BAND - 128 {
                        shelf.next = None;
                        break;
                    }
                    let key = self.next_key;
                    self.next_key += 1;
                    if selected == Some(Action::SearchMore(kind)) && first_new.is_none() {
                        first_new = Some(Action::SearchHit(kind, key));
                    }
                    shelf.rows.push(Hit { key, row });
                }
            } else {
                shelf.failed = true;
            }
            changed = true;
        }
        (changed, first_new)
    }

    pub fn row(&self, kind: SearchKind, key: u32) -> Option<&music::Row> {
        self.shelves[kind as usize].rows.iter().find(|hit| hit.key == key).map(|hit| &hit.row)
    }

    pub fn status(&self) -> &'static str {
        if self.term.is_empty() { "" }
        else if self.delay != 0 || self.shelves.iter().any(|shelf| shelf.receipt.is_some()) { msg::music_loading() }
        else if self.shelves.iter().all(|shelf| shelf.rows.is_empty() && shelf.next.is_none()) { msg::music_empty() }
        else { "" }
    }

    pub fn rows(&self) -> MusicForm {
        let mut query = self.draft.text().to_owned();
        if self.editing { query.insert(self.draft.caret(), '│'); }
        let field = Rows::new("").item_keyed(Action::SearchField, RowKey(FIELD), RowKind::Button, (),
            Row::new(msg::music_search()).value(query));
        let mut form = MusicForm::new().section(field);
        for kind in SearchKind::ALL {
            let shelf = &self.shelves[kind as usize];
            let more = shelf.next.is_some() && shelf.receipt.is_none();
            if shelf.rows.is_empty() && !more { continue; }
            let name = match kind {
                SearchKind::Artists => msg::music_artists(),
                SearchKind::Albums => msg::music_albums(),
                SearchKind::Songs => msg::music_tracks(),
            };
            let mut section = Rows::new(name);
            for hit in &shelf.rows {
                section = section.item_keyed(Action::SearchHit(kind, hit.key), RowKey(hit.key),
                    RowKind::Button, (), Row::new(&hit.row.name).server_label().value(&hit.row.artist).chevron(true));
            }
            if more {
                let label = if shelf.failed { msg::music_retry() } else { msg::music_load_more() };
                section = section.item_keyed(Action::SearchMore(kind), RowKey(FIELD - 1 - kind as u32),
                    RowKind::Button, (), Row::new(label));
            }
            form = form.section(section);
        }
        form
    }

    pub fn probe(&self, out: &mut String) {
        use std::fmt::Write as _;
        let _ = write!(out, " results={}/{}/{} keyboard={} searching={}",
            self.shelves[0].rows.len(), self.shelves[1].rows.len(), self.shelves[2].rows.len(),
            self.editing, self.delay != 0 || self.shelves.iter().any(|shelf| shelf.receipt.is_some()));
    }

    pub fn write(&self, c: &mut Canon) {
        c.str(self.draft.text()).u64(self.draft.caret() as u64).str(&self.term)
            .u32(self.delay).bool(self.editing).u32(self.next_key);
        for shelf in &self.shelves {
            c.u64(shelf.next.map_or(u64::MAX, |position| position as u64))
                .bool(shelf.receipt.is_some()).bool(shelf.failed).seq(shelf.rows.len());
            for hit in &shelf.rows {
                c.u32(hit.key);
                write_row(c, &hit.row);
            }
        }
    }
}
