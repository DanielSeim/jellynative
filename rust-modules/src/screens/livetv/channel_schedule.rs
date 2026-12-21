//! Channel detail owns the full signed schedule independently of the visible Guide date.
use crate::catalog::ServerId;
use crate::jf::{
    ids,
    livetv::{channel_schedule::Schedule, Error, Programme},
};
use crate::screens::registry::{AppFx, AppLike};
use nj_machine::machine::{Canon, Effects, Fx};
use nj_machine::present::Provenance;
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Default)]
pub(super) struct State {
    wanted: Option<String>,
    requested: Option<String>,
    receipt: Option<Receiver<Result<Schedule, Error>>>,
    data: Option<Schedule>,
    failed: bool,
}
impl State {
    pub(super) fn open<H: AppLike>(
        &mut self,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        id: &str,
        fx: &mut Effects<'_, H>,
    ) {
        let id = ids::normalize(id);
        if self.wanted.as_deref() != Some(&id) {
            self.wanted = Some(id.clone());
            self.data = None;
            self.failed = false;
        }
        if self.data.is_none() {
            self.request(sid, binding, fx);
        }
    }
    fn request<H: AppLike>(
        &mut self,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        fx: &mut Effects<'_, H>,
    ) {
        if self.receipt.is_some() {
            return;
        }
        let Some(channel) = self.wanted.clone() else {
            return;
        };
        let Some(binding) = binding else {
            self.failed = true;
            return;
        };
        let (reply, receipt) = mpsc::channel();
        self.receipt = Some(receipt);
        self.requested = Some(channel.clone());
        self.failed = false;
        fx.push(Fx::App(AppFx::LiveChannelSchedule {
            sid,
            binding,
            channel,
            reply,
        }));
        fx.invalidate(Provenance::Input);
    }
    pub(super) fn close(&mut self) {
        self.wanted = None;
        self.data = None;
        self.failed = false;
    }
    pub(super) fn poll<H: AppLike>(
        &mut self,
        sid: ServerId,
        binding: Option<(u32, u32)>,
        fx: &mut Effects<'_, H>,
    ) -> bool {
        let Some(receipt) = &self.receipt else {
            return false;
        };
        let result = match receipt.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(Error::Failed),
            Err(TryRecvError::Empty) => return false,
        };
        self.receipt = None;
        let requested = self.requested.take();
        if requested != self.wanted {
            self.request(sid, binding, fx);
            return false;
        }
        match result {
            Ok(data) if self.wanted.as_deref() == Some(data.channel.as_str()) => {
                self.data = Some(data);
                self.failed = false;
            }
            _ => self.failed = true,
        }
        fx.invalidate(Provenance::Input);
        true
    }
    pub(super) fn programmes(&self, channel: &str) -> Option<&[Programme]> {
        self.data
            .as_ref()
            .filter(|data| {
                data.channel.eq_ignore_ascii_case(channel)
                    || data.channel == ids::normalize(channel)
            })
            .map(|data| data.programmes.as_slice())
    }
    pub(super) fn clock(&self, channel: &str) -> Option<i64> {
        self.data
            .as_ref()
            .filter(|data| {
                data.channel.eq_ignore_ascii_case(channel)
                    || data.channel == ids::normalize(channel)
            })
            .map(|data| data.read_unix_s)
    }
    pub(super) fn busy(&self) -> bool {
        self.receipt.is_some()
    }
    pub(super) fn failed(&self) -> bool {
        self.failed
    }
    pub(super) fn write(&self, c: &mut Canon) {
        c.option(self.wanted.as_deref(), |c, id| {
            c.str(id);
        })
        .option(self.requested.as_deref(), |c, id| {
            c.str(id);
        })
        .bool(self.busy())
        .bool(self.failed);
        c.option(self.data.as_ref(), |c, data| {
            c.str(&data.channel)
                .u64(data.read_unix_s as u64)
                .u32(data.programmes.len() as u32);
            for p in &data.programmes {
                c.str(&p.id)
                    .str(&p.name)
                    .str(&p.overview)
                    .str(&p.thumb)
                    .str(&p.episode_caption)
                    .u64(p.start_ms as u64)
                    .u64(p.end_ms as u64)
                    .u32(p.genres.len() as u32);
                for genre in &p.genres {
                    c.str(genre);
                }
                super::guide_settings::write_flags(c, p.flags);
            }
        });
    }
}
