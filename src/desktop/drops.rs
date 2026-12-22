use std::io::Read;
use std::os::fd::AsFd;

use wayland_client::backend::Backend;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::{self, WlSeat};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, event_created_child};
use winit::event_loop::EventLoopProxy;
use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use winit::window::Window;

use super::UserEvent;

const MIME: &str = "text/uri-list";
const MAX_LIST: u64 = 256 * 1024;

pub struct Drops {
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
}

struct State {
    proxy: EventLoopProxy<UserEvent>,
    offers: Vec<(WlDataOffer, bool)>,
    over: Option<WlDataOffer>,
    reading: Vec<WlDataOffer>,
}

impl Drops {
    pub fn new(window: &Window, proxy: EventLoopProxy<UserEvent>) -> Option<Self> {
        let RawDisplayHandle::Wayland(handle) = window.display_handle().ok()?.as_raw() else { return None };
        let backend = unsafe { Backend::from_foreign_display(handle.display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, mut queue) = registry_queue_init::<State>(&conn).ok()?;
        let qh = queue.handle();
        let manager: WlDataDeviceManager = globals.bind(&qh, 1..=3, ()).ok()?;
        let seat: WlSeat = globals.bind(&qh, 1..=5, ()).ok()?;
        manager.get_data_device(&seat, &qh, ());
        let mut state = State {
            proxy,
            offers: Vec::new(),
            over: None,
            reading: Vec::new(),
        };
        queue.dispatch_pending(&mut state).ok()?;
        conn.flush().ok()?;
        Some(Self { conn, queue, state })
    }

    pub fn poll(&mut self) -> bool {
        let _ = self.queue.dispatch_pending(&mut self.state);
        let _ = self.conn.flush();
        self.state.over.is_some()
    }

    pub fn finish(&mut self) {
        for offer in self.state.reading.drain(..) {
            if offer.version() >= 3 {
                offer.finish();
            }
            offer.destroy();
        }
        let _ = self.conn.flush();
    }
}

impl State {
    fn take(&mut self, offer: &WlDataOffer) -> bool {
        match self.offers.iter().position(|(o, _)| o == offer) {
            Some(at) => self.offers.swap_remove(at).1,
            None => false,
        }
    }

    fn receive(&mut self) {
        let Some(offer) = self.over.take() else { return };
        let Ok((mut reader, writer)) = std::io::pipe() else { return offer.destroy() };
        offer.receive(MIME.to_string(), writer.as_fd());
        self.reading.push(offer);
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = reader.by_ref().take(MAX_LIST).read_to_end(&mut text);
            let _ = proxy.send_event(UserEvent::Dropped(uris(&String::from_utf8_lossy(&text))));
        });
    }
}

fn uris(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.trim().trim_end_matches('\0'))
        .filter(|l| l.starts_with("file://") || l.starts_with("http://") || l.starts_with("https://"))
        .map(str::to_string)
        .collect()
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(state: &mut Self, _: &WlDataDevice, event: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_data_device::Event::DataOffer { id } => state.offers.push((id, false)),
            wl_data_device::Event::Enter { serial, id: Some(offer), .. } => {
                if !state.take(&offer) {
                    offer.accept(serial, None);
                    offer.destroy();
                    return;
                }
                offer.accept(serial, Some(MIME.to_string()));
                if offer.version() >= 3 {
                    offer.set_actions(DndAction::Copy, DndAction::Copy);
                }
                state.over = Some(offer);
            }
            wl_data_device::Event::Leave => {
                if let Some(offer) = state.over.take() {
                    offer.destroy();
                }
            }
            wl_data_device::Event::Drop => state.receive(),
            wl_data_device::Event::Selection { id: Some(offer) } => {
                state.take(&offer);
                offer.destroy();
            }
            _ => {}
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

impl Dispatch<WlDataOffer, ()> for State {
    fn event(state: &mut Self, offer: &WlDataOffer, event: wl_data_offer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_data_offer::Event::Offer { mime_type } = event
            && mime_type == MIME
            && let Some(entry) = state.offers.iter_mut().find(|(o, _)| o == offer)
        {
            entry.1 = true;
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlDataDeviceManager, ()> for State {
    fn event(_: &mut Self, _: &WlDataDeviceManager, _: <WlDataDeviceManager as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlSeat, ()> for State {
    fn event(_: &mut Self, _: &WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

#[cfg(test)]
mod tests {
    use super::uris;

    #[test]
    fn reads_uri_lists() {
        let list = "# comment\r\nfile:///tmp/a%20b.mp4\r\nhttps://x.example/c.gif\r\nmailto:x\r\n\0";
        assert_eq!(uris(list), ["file:///tmp/a%20b.mp4", "https://x.example/c.gif"]);
        assert!(uris("").is_empty());
    }
}
