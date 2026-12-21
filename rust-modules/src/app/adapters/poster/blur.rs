//! A small independent worker decodes stock BlurHash placeholders ahead of the actual artwork.
//! Both its decoded result cache and its queue are bounded, and the renderer owns every GL texture.
use crate::ui::tex::BlurPlaceholder;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;

const CAPACITY: usize = 128;

enum Status { Queued, Decoding, Ready(Arc<[u8]>), Failed }
struct Entry { key: u64, used: u64, status: Status }
#[derive(Default)]
struct Store {
    entries: HashMap<String, Entry>,
    queue: VecDeque<String>,
    serial: u64,
    clock: u64,
    quit: bool,
    worker: Option<JoinHandle<()>>,
}
static WAKE: Condvar = Condvar::new();
fn store() -> &'static Mutex<Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Store::default()))
}

pub(super) fn request(hash: String) -> Option<BlurPlaceholder> {
    let mut state = store().lock().unwrap_or_else(|error| error.into_inner());
    if state.quit || state.worker.is_none() { return None; }
    state.clock += 1;
    let used = state.clock;
    if let Some(entry) = state.entries.get_mut(&hash) {
        entry.used = used;
        return match &entry.status {
            Status::Ready(pixels) => Some(BlurPlaceholder { key: entry.key, rgba: Arc::clone(pixels) }),
            _ => None,
        };
    }
    if state.entries.len() >= CAPACITY {
        let victim = state.entries.iter().filter(|(_, entry)| matches!(entry.status,Status::Ready(_) | Status::Failed))
            .min_by_key(|(_, entry)| entry.used).map(|(key,_)|key.clone());
        let victim = victim?;
        state.entries.remove(&victim);
    }
    state.serial += 1;
    let key = state.serial;
    state.queue.push_back(hash.clone());
    state.entries.insert(hash,Entry { key,used,status:Status::Queued });
    WAKE.notify_one();
    None
}

fn worker() {
    loop {
        let hash = {
            let mut state = store().lock().unwrap_or_else(|error| error.into_inner());
            while state.queue.is_empty() && !state.quit {
                state = WAKE.wait(state).unwrap_or_else(|error| error.into_inner());
            }
            if state.quit { return; }
            let Some(hash) = state.queue.pop_back() else { continue; };
            if let Some(entry) = state.entries.get_mut(&hash) { entry.status = Status::Decoding; }
            hash
        };
        let pixels = crate::jf::blurhash::decode_placeholder(&hash);
        let mut state = store().lock().unwrap_or_else(|error| error.into_inner());
        if state.quit { return; }
        if let Some(entry) = state.entries.get_mut(&hash) {
            entry.status = pixels.map_or(Status::Failed, |pixels| Status::Ready(Arc::from(pixels)));
        }
        drop(state);
        nj_machine::idle::invalidate();
    }
}

pub(super) fn idle() -> bool {
    let state = store().lock().unwrap_or_else(|error| error.into_inner());
    state.queue.is_empty() && !state.entries.values().any(|entry| matches!(entry.status,Status::Decoding))
}

pub(super) fn init() {
    let mut state = store().lock().unwrap_or_else(|error| error.into_inner());
    state.entries.clear();
    state.queue.clear();
    state.quit = false;
    state.worker = nj_base::task::spawn_small_keeping("blurhash", worker);
}

pub(super) fn shutdown() {
    let handle = {
        let mut state = store().lock().unwrap_or_else(|error| error.into_inner());
        state.quit = true;
        state.entries.clear();
        state.queue.clear();
        WAKE.notify_one();
        state.worker.take()
    };
    if let Some(handle) = handle { nj_base::task::join("blurhash",handle); }
}
