//! The Favorites tab has its own session-scoped publication. It shares Home's shelf renderer.
use std::sync::mpsc::{self, Receiver, TryRecvError};
use crate::catalog::ServerId;
use crate::catalog_fetch::{HubState, HubsSnapshot};
use crate::jf::favorites::{self, Batch, Binding};

#[derive(Default)]
pub(super) struct FavoritesTab {
    selected: Option<Selection>,
    generation: u32,
    dirty: bool,
}

struct Selection {
    sid: ServerId,
    binding: Binding,
    snapshot: HubsSnapshot,
    result: Option<Receiver<Option<Batch>>>,
}

impl FavoritesTab {
    pub(super) fn select(&mut self, sid: ServerId) {
        let Some(binding) = favorites::binding(sid) else { self.leave(); return; };
        self.generation = self.generation.wrapping_add(1);
        let (sender, receiver) = mpsc::channel();
        let result = nj_base::task::spawn("jf-favorites", move || {
            let _ = sender.send(favorites::fetch(sid, binding));
        }).map(|_| receiver);
        let state = if result.is_some() { HubState::Loading } else { HubState::Failed };
        let snapshot = HubsSnapshot::favorites(sid, self.generation, state, binding, vec![]);
        self.selected = Some(Selection { sid, binding, snapshot, result });
        self.dirty = true;
    }

    pub(super) fn leave(&mut self) {
        self.dirty |= self.selected.take().is_some();
    }

    pub(super) fn snapshot(&self) -> Option<&HubsSnapshot> {
        self.selected.as_ref().map(|seat| &seat.snapshot)
    }

    pub(super) fn active(&self) -> bool { self.selected.is_some() }

    pub(super) fn poll(&mut self) -> bool {
        if self.selected.as_ref().is_some_and(|seat| favorites::binding(seat.sid) != Some(seat.binding)) {
            self.leave();
        }
        if let Some(selected) = &mut self.selected {
            let result = selected.result.as_ref().and_then(|result| match result.try_recv() {
                Ok(answer) => Some(answer),
                Err(TryRecvError::Disconnected) => Some(None),
                Err(TryRecvError::Empty) => None,
            });
            if let Some(answer) = result {
                self.generation = self.generation.wrapping_add(1);
                let (state, shelves) = match answer {
                    Some(batch) => (if batch.complete { HubState::Ready } else { HubState::Failed }, batch.shelves),
                    None => (HubState::Failed, Vec::new()),
                };
                selected.snapshot = HubsSnapshot::favorites(selected.sid, self.generation, state, selected.binding, shelves);
                selected.result = None;
                self.dirty = true;
            }
        }
        std::mem::take(&mut self.dirty)
    }
}
