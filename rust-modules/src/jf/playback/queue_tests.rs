//! Real HTTP queue contract, using invented series GUIDs and no household data.
use super::*;
use std::io::{BufRead, BufReader, Write};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

fn guid(index: usize) -> String { format!("9aab{index:09x}0000000000000000000") }
fn episode(index: usize) -> serde_json::Value {
    serde_json::json!({"Id": guid(index), "Type": "Episode", "Name": "Synthetic episode",
        "SeriesId": guid(100), "SeriesName": "Synthetic series", "IndexNumber": index,
        "ParentIndexNumber": 1, "MediaSources": [{"Id":guid(index),"Container":"mkv"}]})
}
struct Server { port: i32, invalid: Arc<AtomicBool>, stop: Arc<AtomicBool>, join: Option<std::thread::JoinHandle<()>> }
impl Server {
    fn new() -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port() as i32;
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let invalid = Arc::new(AtomicBool::new(false));
        let bad = invalid.clone();
        let join = std::thread::spawn(move || while !stopped.load(Ordering::Relaxed) {
            match nj_base::testnet::accept(&listener) {
                Ok((mut socket, _)) => {
                    socket.set_nonblocking(false).unwrap();
                    socket.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
                    let mut reader = BufReader::new(socket.try_clone().unwrap());
                    let mut request = String::new();
                    reader.read_line(&mut request).unwrap();
                    loop { let mut header = String::new(); reader.read_line(&mut header).unwrap();
                        if header == "\r\n" || header.is_empty() { break; } }
                    let path = request.split_whitespace().nth(1).unwrap();
                    let body = if path.starts_with("/Items/") {
                        let id = path.split('/').nth(2).unwrap().split('?').next().unwrap();
                        episode((1..=4).find(|&i| guid(i) == id).unwrap())
                    } else if path.contains("StartItemId=") {
                        assert!(path.contains("Limit=200") && path.contains("IsMissing=false"));
                        let i = (1..=4).find(|&i| path.contains(&format!("StartItemId={}", guid(i)))).unwrap();
                        let start = path.split("StartIndex=").nth(1).unwrap().split('&').next().unwrap().parse::<usize>().unwrap();
                        // The fixture returns at most two rows per page to exercise the exact complete suffix.
                        serde_json::json!({"StartIndex":start, "TotalRecordCount":5-i,
                            "Items": if bad.load(Ordering::Relaxed) { vec![episode(100)] }
                                else { (i..=4).skip(start).take(2).map(episode).collect::<Vec<_>>() }})
                    } else {
                        assert!(path.contains("AdjacentTo="), "bounded fallback neighbour query");
                        assert!(path.contains("Limit=3") && path.contains("IsMissing=false"));
                        let i = (1..=4).find(|&i| path.contains(&format!("AdjacentTo={}", guid(i)))).unwrap();
                        serde_json::json!({"Items": if bad.load(Ordering::Relaxed) { vec![episode(100)] }
                            else { ((i.saturating_sub(1).max(1))..=(i+1).min(4)).map(episode).collect::<Vec<_>>() }})
                    }.to_string();
                    write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(std::time::Duration::from_millis(2)),
                Err(e) => panic!("accept: {e}"),
            }
        });
        Self { port, invalid, stop, join: Some(join) }
    }
}
impl Drop for Server { fn drop(&mut self) {
    self.stop.store(true, Ordering::Relaxed);
    self.join.take().unwrap().join().unwrap();
} }

#[test]
fn signed_episode_suffix_is_complete_from_the_selected_episode_with_bounded_fallback() {
    let _g = nj_base::testlock::serial();
    let server = Server::new();
    let previous = crate::catalog::current_server();
    let sid = crate::catalog::register_for_test("navigation-fixture", "127.0.0.1", server.port, "synthetic-token", "fixture");
    let client = crate::catalog::client_for(sid).unwrap();
    assert!(crate::catalog::set_current(sid));
    let _viewer = super::super::preferences::LiveSignInForTest::new(&client.origin().server_url(), &guid(99));
    super::super::seat::register_with(client.origin(), super::super::seat::Seat { user_id: guid(99), ..Default::default() });
    let rk2 = ids::intern(&guid(2)).to_string();
    let q = client.create_play_queue(&rk2, true).unwrap();
    let binding = super::super::favorites::binding(sid).unwrap();
    assert_eq!(q.complete_episode_binding, Some(binding));
    assert_eq!(q.items.iter().map(|row| row.index).collect::<Vec<_>>(), [2,3,4]);
    let at = crate::catalog::queue_index_of(&q.items, q.selected_item_id, sid, &rk2).unwrap();
    assert_eq!(at, 0, "the selected episode begins the stock queue");
    let next = q.next.unwrap();
    assert_eq!(next.index, 3);
    let q3 = client.create_play_queue(&next.rk, true).unwrap();
    assert_eq!(q3.items.iter().map(|row| row.index).collect::<Vec<_>>(), [3,4]);
    let lone = client.create_play_queue(&rk2, false).unwrap();
    assert_eq!(lone.items.len(), 1, "extras do not acquire a suffix");
    assert_eq!(lone.complete_episode_binding, None);
    let first = client.create_play_queue(&ids::intern(&guid(1)).to_string(), true).unwrap();
    assert_eq!(first.items.len(), 4);
    assert_eq!(first.items[0].item_id, first.selected_item_id);
    let last = client.create_play_queue(&ids::intern(&guid(4)).to_string(), true).unwrap();
    assert!(last.next.is_none());
    assert_eq!(last.items[0].item_id, last.selected_item_id);
    server.invalid.store(true, Ordering::Relaxed);
    let missing = client.create_play_queue(&rk2, true).unwrap();
    assert_eq!(missing.items.len(), 1, "a missing selection cannot become a different episode");
    assert_eq!(missing.items[0].rk, rk2);
    assert!(missing.next.is_none());
    assert_eq!(missing.complete_episode_binding, None);
    super::super::seat::forget(client.origin());
    if previous.is_set() { assert!(crate::catalog::set_current(previous)); }
}
