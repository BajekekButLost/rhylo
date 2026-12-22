use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use winit::event_loop::EventLoopProxy;

use super::UserEvent;
use crate::config::CoverCache;
use crate::covers::own::{self, Clip};
use crate::covers::player::{self, Frame, Player, Spec};
use crate::covers::store::Store;

pub const FIRST_SLOT: u32 = 4;
const SETTLE: Duration = Duration::from_millis(140);
const SHORT_SIDE: u32 = 486;

pub enum PreviewEvent {
    Prepared { slot: usize, ticket: u64, result: Result<Spec, String> },
    Frame,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reel {
    Master(String),
    Draft(PathBuf, Clip),
}

#[derive(Default)]
struct Slot {
    want: Option<(Reel, Instant)>,
    asked: bool,
    ticket: u64,
    player: Option<(Player, f32)>,
    live: bool,
}

pub struct Previews {
    proxy: EventLoopProxy<UserEvent>,
    client: reqwest::Client,
    slots: [Slot; 2],
    pending: Arc<AtomicBool>,
}

impl Previews {
    pub fn new(proxy: EventLoopProxy<UserEvent>, client: reqwest::Client) -> Self {
        Self {
            proxy,
            client,
            slots: Default::default(),
            pending: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn sync(&mut self, wants: &[Option<Reel>; 2], paused: bool, now: Instant) -> bool {
        let mut waiting = false;
        for (i, want) in wants.iter().enumerate() {
            if self.slots[i].want.as_ref().map(|(r, _)| r) != want.as_ref() {
                let ticket = self.slots[i].ticket + 1;
                self.slots[i] = Slot {
                    want: want.clone().map(|r| (r, now)),
                    ticket,
                    ..Default::default()
                };
            }
            if let Some((p, _)) = &self.slots[i].player {
                p.set_paused(paused);
            }
            let Some((reel, since)) = self.slots[i].want.clone() else { continue };
            if self.slots[i].asked {
                continue;
            }
            if now.saturating_duration_since(since) < SETTLE {
                waiting = true;
                continue;
            }
            self.slots[i].asked = true;
            match reel {
                Reel::Draft(path, clip) => self.start(i, own::spec(&path, &clip, SHORT_SIDE)),
                Reel::Master(master) => {
                    let ticket = self.slots[i].ticket;
                    let client = self.client.clone();
                    let proxy = self.proxy.clone();
                    tokio::spawn(async move {
                        let result = player::prepare(&client, &Store::default(), &master, SHORT_SIDE, CoverCache::Stream).await.map_err(|e| e.to_string());
                        let _ = proxy.send_event(UserEvent::Preview(PreviewEvent::Prepared { slot: i, ticket, result }));
                    });
                }
            }
        }
        waiting
    }

    fn start(&mut self, slot: usize, spec: Spec) {
        let aspect = spec.meta.width as f32 / spec.meta.height.max(1) as f32;
        let proxy = self.proxy.clone();
        let pending = self.pending.clone();
        let player = Player::start(spec, move || {
            if !pending.swap(true, Ordering::Relaxed) {
                let _ = proxy.send_event(UserEvent::Preview(PreviewEvent::Frame));
            }
        });
        self.slots[slot].player = Some((player, aspect));
    }

    pub fn on_event(&mut self, ev: PreviewEvent) {
        match ev {
            PreviewEvent::Frame => self.pending.store(false, Ordering::Relaxed),
            PreviewEvent::Prepared { slot, ticket, result } => {
                if self.slots[slot].ticket == ticket
                    && let Ok(spec) = result
                {
                    self.start(slot, spec);
                }
            }
        }
    }

    pub fn frames(&mut self, mut show: impl FnMut(u32, &Frame)) {
        for (i, s) in self.slots.iter_mut().enumerate() {
            let Some((player, _)) = &s.player else { continue };
            if let Some(frame) = player.take() {
                show(FIRST_SLOT + i as u32, &frame);
                s.live = true;
                player.recycle(frame.data);
            }
        }
    }

    pub fn live(&self) -> [Option<(Reel, f32)>; 2] {
        std::array::from_fn(|i| {
            let s = &self.slots[i];
            let (reel, _) = s.want.as_ref()?;
            let (_, aspect) = s.player.as_ref().filter(|_| s.live)?;
            Some((reel.clone(), *aspect))
        })
    }
}
