//! Subtitle Settings samples use the same renderer as playback, with a separate bounded worker.
//! No preview request changes the playback mailbox, source generation or active decoder.
use super::{Content, Engine, Fault, Frame, Job, Key, Kind, Origin, Source};
use crate::player::{text_ass, text_style::TextStyle};
use std::sync::{mpsc, Arc, OnceLock};

pub(crate) struct Rasters {
    pub inline: Arc<Frame>,
    pub full: Arc<Frame>,
}

struct Request {
    style: TextStyle,
    title: String,
    body: String,
    reply: mpsc::Sender<Rasters>,
}

fn rasterize(style: TextStyle, title: &str, body: &str) -> Rasters {
    let inline = text_ass::script_from_srt(&format!("00:00:00,000 --> 00:00:02,000\n{body}\n"));
    let full = text_ass::script_from_srt(&format!("00:00:02,000 --> 00:00:04,000\n{title}\n{body}\n"));
    let mut script = text_ass::preview_header(&style);
    script.push_str(&inline.events.replace(",Default,", ",PreviewInline,"));
    script.push_str(&full.events.replace(",Default,", ",PreviewFull,"));
    let source = Arc::new(Source {
        id: super::next_source_id(), revision: 1, origin: Origin::Text(style),
        content: Content::Script {
            bytes: script.into_bytes().into(),
            fonts: Arc::from([]),
        },
    });
    let mut engine = Engine::default();
    let key = Key {
        epoch: 1, source_id: source.id, revision: source.revision,
        width: 1920, height: 1080, storage_width: 1920, storage_height: 1080,
    };
    let mut render = |now_ms| engine.render_frame(&Job {
        kind: Kind::Normal, key, now_ms, seq: 1, source: source.clone(), queued: None,
    });
    Rasters { inline: render(1000), full: render(3000) }
}

/// One worker and at most one waiting request across all Settings screen instances. A busy
/// caller retries on its next tick. A dropped receiver never publishes into another screen.
pub(crate) fn request(style: TextStyle, title: String, body: String) -> Result<Option<mpsc::Receiver<Rasters>>, Fault> {
    static WORKER: OnceLock<Option<mpsc::SyncSender<Request>>> = OnceLock::new();
    let sender = WORKER.get_or_init(|| {
        let (sender, receiver) = mpsc::sync_channel::<Request>(1);
        nj_base::task::spawn("subtitle preview", move || {
            while let Ok(request) = receiver.recv() {
                let images = rasterize(request.style, &request.title, &request.body);
                let _ = request.reply.send(images);
            }
        }).map(|_| sender)
    }).as_ref().ok_or(Fault::StartFailed)?;
    let (reply, result) = mpsc::channel();
    match sender.try_send(Request { style, title, body, reply }) {
        Ok(()) => Ok(Some(result)),
        Err(mpsc::TrySendError::Full(_)) => Ok(None),
        Err(mpsc::TrySendError::Disconnected(_)) => Err(Fault::StartFailed),
    }
}
