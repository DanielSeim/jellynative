//! Playback order for a music session. Queue positions identify occurrences,
//! so adding or repeating an identical Jellyfin item never merges two entries.

use crate::jf::{ids, models::PlaybackQueueItem, music::Row};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub(crate) fn cycle(self) -> Self {
        match self { Self::Off => Self::All, Self::All => Self::One, Self::One => Self::Off }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Advance { Manual, Ended }

#[derive(Clone)]
pub(super) struct QueueReport {
    pub(super) revision: u64,
    pub(super) repeat: Repeat,
    pub(super) shuffle: bool,
    pub(super) occurrence: String,
    pub(super) items: Arc<[PlaybackQueueItem]>,
}

impl QueueReport {
    pub(super) fn stamp(&self) -> (u64, Repeat, bool) { (self.revision, self.repeat, self.shuffle) }
}

pub(super) struct Queue {
    tracks: Vec<Row>,
    occurrences: Vec<String>,
    next_occurrence: u64,
    order: Vec<usize>,
    cursor: usize,
    repeat: Repeat,
    shuffle: bool,
    random: u64,
}

impl Queue {
    pub(super) fn new(tracks: Vec<Row>, selected: usize, seed: u64) -> Option<Self> {
        if selected >= tracks.len() { return None; }
        let order = (0..tracks.len()).collect();
        let occurrences = (1..=tracks.len()).map(|index| index.to_string()).collect();
        let next_occurrence = tracks.len() as u64 + 1;
        Some(Self { tracks, occurrences, next_occurrence, order, cursor: selected, repeat: Repeat::Off, shuffle: false, random: seed })
    }

    pub(super) fn current(&self) -> &Row { &self.tracks[self.order[self.cursor]] }
    pub(super) fn row_at(&self, index: usize) -> Option<&Row> {
        self.tracks.get(*self.order.get(index)?)
    }

    pub(super) fn select(&mut self, index: usize) -> bool {
        if index >= self.order.len() { return false; }
        self.cursor = index;
        true
    }

    pub(super) fn len(&self) -> usize { self.tracks.len() }
    pub(super) fn place(&self) -> usize { self.cursor + 1 }
    pub(super) fn shuffle_enabled(&self) -> bool { self.shuffle }
    pub(super) fn repeat(&self) -> Repeat { self.repeat }

    pub(super) fn cycle_repeat(&mut self) { self.repeat = self.repeat.cycle(); }

    /// The server has already shuffled the group playlist. Project its order verbatim.
    pub(super) fn group_modes(&mut self, shuffle: bool, repeat: Repeat, occurrences: Vec<String>) -> bool {
        if occurrences.len() != self.tracks.len() || occurrences.iter().any(String::is_empty)
            || occurrences.iter().collect::<std::collections::HashSet<_>>().len() != occurrences.len() { return false; }
        self.occurrences = occurrences;
        self.shuffle = shuffle;
        self.repeat = repeat;
        true
    }

    fn allocate_occurrences(&mut self, count: usize) -> Vec<String> {
        (0..count).map(|_| {
            let id = self.next_occurrence;
            self.next_occurrence += 1;
            id.to_string()
        }).collect()
    }

    pub(super) fn report(&self, revision: u64) -> Option<QueueReport> {
        let items = self.order.iter().map(|&index| Some(PlaybackQueueItem {
            id: ids::guid_of(self.tracks[index].id)?,
            playlist_item_id: self.occurrences[index].clone(),
        })).collect::<Option<Vec<_>>>()?;
        Some(QueueReport { revision, repeat: self.repeat, shuffle: self.shuffle,
            occurrence: self.occurrences[self.order[self.cursor]].clone(), items: items.into() })
    }

    pub(super) fn clear_except_current(&mut self) {
        let current = self.current().clone();
        self.replace(vec![current], 0);
    }

    /// Replace the initial single-song view with the ordered server result.
    /// Transport stays on the same occurrence and queue preferences survive.
    pub(super) fn replace(&mut self, tracks: Vec<Row>, selected: usize) {
        if selected >= tracks.len() { return; }
        let current = (self.current().id == tracks[selected].id)
            .then(|| self.occurrences[self.order[self.cursor]].clone());
        self.occurrences = self.allocate_occurrences(tracks.len());
        if let Some(current) = current { self.occurrences[selected] = current; }
        self.tracks = tracks;
        self.order = (0..self.tracks.len()).collect();
        self.cursor = selected;
        if self.shuffle { self.shuffle_remaining(self.cursor + 1); }
    }

    /// Shuffle a whole freshly loaded library, including the first song. Keep the
    /// original tracks in library order so disabling Shuffle restores that order.
    pub(super) fn shuffle_all(&mut self) {
        self.cursor = 0;
        self.shuffle = true;
        self.order.iter_mut().enumerate().for_each(|(index, slot)| *slot = index);
        self.shuffle_remaining(0);
    }

    pub(super) fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        if self.shuffle {
            self.shuffle_remaining(self.cursor + 1);
        } else {
            self.cursor = self.order[self.cursor];
            self.order.iter_mut().enumerate().for_each(|(i, slot)| *slot = i);
        }
    }

    pub(super) fn append(&mut self, tracks: Vec<Row>) {
        if tracks.is_empty() { return; }
        let start = self.tracks.len();
        let occurrences = self.allocate_occurrences(tracks.len());
        self.occurrences.extend(occurrences);
        self.tracks.extend(tracks);
        self.order.extend(start..self.tracks.len());
        if self.shuffle { self.shuffle_remaining(self.cursor + 1); }
    }

    /// Insert a group immediately after the current occurrence, also in the
    /// unshuffled order so turning Shuffle off preserves the explicit request.
    pub(super) fn insert_next(&mut self, tracks: Vec<Row>) {
        if tracks.is_empty() { return; }
        let start = self.order[self.cursor] + 1;
        let count = tracks.len();
        let occurrences = self.allocate_occurrences(count);
        drop(self.occurrences.splice(start..start, occurrences));
        drop(self.tracks.splice(start..start, tracks));
        for index in &mut self.order {
            if *index >= start { *index += count; }
        }
        let after = self.cursor + 1;
        drop(self.order.splice(after..after, start..start + count));
    }

    pub(super) fn next(&mut self, reason: Advance) -> Option<&Row> {
        if matches!(reason, Advance::Ended) && self.repeat == Repeat::One {
            return Some(self.current());
        }
        if self.cursor + 1 == self.order.len() {
            if self.repeat != Repeat::All { return None; }
            self.cursor = 0;
        } else {
            self.cursor += 1;
        }
        Some(self.current())
    }

    pub(super) fn previous(&mut self) -> Option<&Row> {
        if self.cursor == 0 {
            if self.repeat != Repeat::All { return None; }
            self.cursor = self.order.len() - 1;
        } else {
            self.cursor -= 1;
        }
        Some(self.current())
    }

    fn shuffle_remaining(&mut self, first: usize) {
        for last in ((first + 1)..self.order.len()).rev() {
            let other = first + self.random_below(last - first + 1);
            self.order.swap(last, other);
        }
    }

    fn random_below(&mut self, bound: usize) -> usize {
        // SplitMix64 for deterministic queue ordering from a per-session seed.
        // Rejection removes the modulo bias when the number of choices varies.
        let bound = bound as u64;
        let threshold = bound.wrapping_neg() % bound;
        loop {
            self.random = self.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut value = self.random;
            value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            value ^= value >> 31;
            if value >= threshold { return (value % bound) as usize; }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: i64, pos: usize) -> Row {
        Row { id, position: pos, name: String::new(), artwork: String::new(),
            artist: String::new(), album: String::new(), duration_ms: 0, disc: None, track: None }
    }

    #[test]
    fn queue_occurrences_survive_reordering_insertion_and_replacement() {
        let mut queue = Queue::new(vec![song(1, 0), song(1, 1), song(2, 2)], 1, 33).unwrap();
        let current = queue.occurrences[queue.order[queue.cursor]].clone();
        let first = queue.occurrences[0].clone();
        queue.toggle_shuffle();
        queue.insert_next(vec![song(1, 3)]);
        assert_eq!(queue.occurrences[queue.order[queue.cursor]], current);
        assert_eq!(queue.occurrences[queue.order[queue.cursor + 1]], "4");
        queue.toggle_shuffle();
        assert_eq!(queue.occurrences[0], first);
        queue.clear_except_current();
        assert_eq!(queue.occurrences, vec![current]);
    }

    #[test]
    fn clearing_a_shuffled_queue_retains_the_exact_current_occurrence() {
        let mut queue = Queue::new(vec![song(1, 0), song(1, 1), song(2, 2)], 1, 33).unwrap();
        queue.toggle_shuffle();
        let current = queue.current().clone();
        queue.cycle_repeat();
        let repeat = queue.repeat();
        queue.clear_except_current();
        assert_eq!(queue.len(), 1);
        assert_eq!(queue.place(), 1);
        assert_eq!(queue.current(), &current);
        assert_eq!(queue.repeat(), repeat);
        assert!(queue.shuffle_enabled());
    }

    #[test]
    fn play_next_keeps_the_current_occurrence_and_inserted_order_even_when_shuffled() {
        let rows = (0..8).map(|pos| song(pos as i64 + 1, pos)).collect();
        let mut queue = Queue::new(rows, 2, 1).unwrap();
        queue.toggle_shuffle();
        let current = queue.current().position;
        let inserted = vec![song(1, 100), song(2, 101)];
        let expected = inserted.iter().map(|row| row.position).collect::<Vec<_>>();
        queue.insert_next(inserted);
        assert_eq!(queue.current().position, current);
        assert_eq!(queue.row_at(queue.place()).unwrap().position, expected[0]);
        assert_eq!(queue.row_at(queue.place() + 1).unwrap().position, expected[1]);
        queue.toggle_shuffle();
        assert_eq!(queue.current().position, current);
        assert_eq!(queue.next(Advance::Manual).unwrap().position, expected[0]);
        assert_eq!(queue.next(Advance::Manual).unwrap().position, expected[1]);
    }

    #[test]
    fn whole_library_shuffle_can_restore_the_original_order() {
        let rows: Vec<_> = (0..20).map(|i| song(i as i64 + 1, i)).collect();
        let mut queue = Queue::new(rows.clone(), 0, 12345).unwrap();
        queue.shuffle_all();
        assert!(queue.shuffle_enabled());
        assert_eq!(queue.place(), 1);
        let order: Vec<_> = (0..20).map(|i| queue.row_at(i).unwrap().id).collect();
        assert_ne!(order, rows.iter().map(|row| row.id).collect::<Vec<_>>());
        assert_eq!(order.iter().copied().collect::<std::collections::HashSet<_>>().len(), 20);
        let current = queue.current().id;
        queue.toggle_shuffle();
        assert_eq!(queue.current().id, current);
        assert_eq!((0..20).map(|i| queue.row_at(i).unwrap().id).collect::<Vec<_>>(), rows.iter().map(|row| row.id).collect::<Vec<_>>());
    }

    #[test]
    fn repeating_the_current_track_does_not_consume_a_duplicate_occurrence() {
        let mut queue = Queue::new(vec![song(11, 0), song(11, 1), song(8, 2)], 0, 0).unwrap();
        queue.cycle_repeat();
        queue.cycle_repeat();
        assert_eq!(queue.repeat(), Repeat::One);
        assert_eq!(queue.next(Advance::Ended).unwrap().position, 0);
        assert_eq!(queue.next(Advance::Manual).unwrap().position, 1);
        assert_eq!(queue.previous().unwrap().position, 0);
        queue.cycle_repeat();
        queue.cycle_repeat();
        assert_eq!(queue.repeat(), Repeat::All);
        assert_eq!(queue.previous().unwrap().position, 2);
        assert_eq!(queue.next(Advance::Ended).unwrap().position, 0);
    }

    #[test]
    fn shuffle_preserves_the_current_track_and_visits_all_remaining_occurrences() {
        let mut queue = Queue::new((0..10).map(|pos| song(7, pos)).collect(), 2, 1).unwrap();
        queue.toggle_shuffle();
        assert!(queue.shuffle_enabled());
        assert_eq!(queue.current().position, 2);
        assert_eq!(queue.place(), 3);
        queue.append(vec![song(7, 10), song(7, 11)]);
        assert_eq!(queue.len(), 12);
        let mut played = Vec::new();
        while let Some(row) = queue.next(Advance::Ended) { played.push(row.position); }
        assert_ne!(played, (3..12).collect::<Vec<_>>());
        played.sort_unstable();
        assert_eq!(played, (3..12).collect::<Vec<_>>());
        let mut queue = Queue::new((0..10).map(|pos| song(7, pos)).collect(), 2, 1).unwrap();
        queue.toggle_shuffle();
        let selected = queue.next(Advance::Manual).unwrap().position;
        queue.toggle_shuffle();
        assert_eq!(queue.current().position, selected);
        assert_eq!(queue.place(), selected + 1);
    }
}
