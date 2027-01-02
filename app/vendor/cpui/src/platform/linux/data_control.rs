//! The clipboard of a Wayland compositor that has the `ext-data-control` protocol. It takes neither
//! the keyboard focus nor an input event, while the X11 selection reaches such a compositor's
//! clipboard only from a focused X11 window.
//!
//! A background thread follows the clipboard on a connection of its own.

use std::fs::File;
use std::io::{ErrorKind, Read as _, Write as _};
use std::os::fd::{AsFd as _, OwnedFd};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop, event_created_child,
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self as device, ExtDataControlDeviceV1 as Device},
    ext_data_control_manager_v1::ExtDataControlManagerV1 as Manager,
    ext_data_control_offer_v1::{self as offer, ExtDataControlOfferV1 as Offer},
    ext_data_control_source_v1::{self as source, ExtDataControlSourceV1 as Source},
};

use super::{MAX_BYTES, Owned, TIMEOUT};

/// The types of text, the preferred first. All are read as UTF-8.
pub(super) const TEXT: &[&str] = &[
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
    "TEXT",
];
/// The type of an image.
pub(super) const IMAGE: &[&str] = &["image/png"];

/// What is on the clipboard.
struct Selection {
    /// What the compositor offers, also of what we copied.
    offer: Option<Offer>,
    /// What we own the clipboard with, while we do.
    owned: Option<(Source, Owned)>,
}

static SELECTION: Mutex<Selection> = Mutex::new(Selection {
    offer: None,
    owned: None,
});

fn selection() -> MutexGuard<'static, Selection> {
    SELECTION.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) struct Clipboard {
    connection: Connection,
    queue: QueueHandle<Events>,
    manager: Manager,
    device: Device,
}

/// The compositor's clipboard, connected to on first use. `None` on X11 and where the compositor
/// lacks the protocol.
pub(super) fn clipboard() -> Option<&'static Clipboard> {
    static CLIPBOARD: OnceLock<Option<Clipboard>> = OnceLock::new();
    CLIPBOARD.get_or_init(connect).as_ref()
}

fn connect() -> Option<Clipboard> {
    let connection = Connection::connect_to_env().ok()?;
    let (globals, mut events) = registry_queue_init::<Events>(&connection).ok()?;
    let queue = events.handle();
    let manager: Manager = globals.bind(&queue, 1..=1, ()).ok()?;
    let seat: WlSeat = globals.bind(&queue, 1..=1, ()).ok()?;
    let device = manager.get_data_device(&seat, &queue, ());
    // The compositor answers with what is on the clipboard now.
    events.roundtrip(&mut Events).ok()?;
    let follow = move || while events.blocking_dispatch(&mut Events).is_ok() {};
    std::thread::Builder::new().name("cpui-clipboard".into()).spawn(follow).ok()?;
    Some(Clipboard {
        connection,
        queue,
        manager,
        device,
    })
}

impl Clipboard {
    /// The clipboard's data in the first of `types` ([`TEXT`] or [`IMAGE`]) that it has, ours from
    /// memory. `None` without one, or if the owner does not answer or sends too much.
    pub(super) fn read(&self, types: &[&str]) -> Option<Vec<u8>> {
        let mut reader = {
            let selection = selection();
            if let Some((_, owned)) = &selection.owned {
                let (ours, data) = parts(owned);
                return (ours == types).then(|| data.to_vec());
            }
            let offer = selection.offer.as_ref()?;
            let offered = offer.data::<Types>()?.lock().unwrap_or_else(PoisonError::into_inner);
            let kind = types
                .iter()
                .find_map(|kind| offered.iter().find(|offered| offered.eq_ignore_ascii_case(kind)));
            let (reader, writer) = std::io::pipe().ok()?;
            offer.receive(kind?.clone(), writer.as_fd());
            let _ = self.connection.flush();
            reader
        };
        // Read on a thread of its own, as reading from a pipe has no timeout. It ends as the owner
        // closes the pipe.
        let (send, arrived) = channel();
        let receive = move || {
            let mut buffer = vec![0; 64 * 1024];
            loop {
                match reader.read(&mut buffer) {
                    Err(error) if error.kind() == ErrorKind::Interrupted => {}
                    Ok(0) | Err(_) => return,
                    Ok(len) if send.send(buffer[..len].to_vec()).is_err() => return,
                    Ok(_) => {}
                }
            }
        };
        std::thread::Builder::new().name("cpui-paste".into()).spawn(receive).ok()?;
        let mut data = Vec::new();
        // Each part gives the owner another `TIMEOUT`.
        loop {
            match arrived.recv_timeout(TIMEOUT) {
                Ok(part) if data.len() + part.len() <= MAX_BYTES => data.extend(part),
                Err(RecvTimeoutError::Disconnected) => return Some(data),
                Ok(_) | Err(RecvTimeoutError::Timeout) => return None,
            }
        }
    }

    /// Owns the clipboard with `data`.
    pub(super) fn own(&self, data: Owned) {
        // Held until the request is made, so that the notice of a loss finds the right source.
        let mut selection = selection();
        let source = self.manager.create_data_source(&self.queue, data.clone());
        for kind in parts(&data).0 {
            source.offer((*kind).to_owned());
        }
        self.device.set_selection(Some(&source));
        let _ = self.connection.flush();
        selection.owned = Some((source, data));
    }
}

/// The types `owned` is offered in, and its bytes, the same for each.
fn parts(owned: &Owned) -> (&'static [&'static str], &Arc<[u8]>) {
    match owned {
        Owned::Text(text) => (TEXT, text),
        Owned::Png(png) => (IMAGE, png),
    }
}

/// Writes `data` for another program, which may have opened `file` so that writing never waits.
fn send(file: OwnedFd, data: &[u8]) {
    let (mut file, mut rest) = (File::from(file), data);
    let mut progress = Instant::now();
    while !rest.is_empty() {
        match file.write(rest) {
            Ok(0) => return,
            Ok(len) => (rest, progress) = (&rest[len..], Instant::now()),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) if error.kind() == ErrorKind::WouldBlock && progress.elapsed() < TIMEOUT => {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(_) => return,
        }
    }
}

/// The types of an offer, as they are announced.
type Types = Mutex<Vec<String>>;

/// Handles the events of the clipboard.
struct Events;

impl Dispatch<Device, ()> for Events {
    fn event(
        _: &mut Self,
        device: &Device,
        event: device::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            device::Event::Selection { id } => {
                let before = std::mem::replace(&mut selection().offer, id);
                if let Some(before) = before {
                    before.destroy();
                }
            }
            device::Event::PrimarySelection { id: Some(id) } => id.destroy(),
            device::Event::Finished => {
                device.destroy();
                let mut selection = selection();
                (selection.offer, selection.owned) = (None, None);
            }
            _ => {}
        }
    }

    event_created_child!(Events, Device, [
        device::EVT_DATA_OFFER_OPCODE => (Offer, Types::default()),
    ]);
}

impl Dispatch<Offer, Types> for Events {
    fn event(
        _: &mut Self,
        _: &Offer,
        event: offer::Event,
        types: &Types,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let offer::Event::Offer { mime_type } = event {
            types.lock().unwrap_or_else(PoisonError::into_inner).push(mime_type);
        }
    }
}

impl Dispatch<Source, Owned> for Events {
    fn event(
        _: &mut Self,
        source: &Source,
        event: source::Event,
        owned: &Owned,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            source::Event::Send { fd, .. } => {
                let data = Arc::clone(parts(owned).1);
                // On a thread of its own, as the other program may take its time.
                let thread = std::thread::Builder::new().name("cpui-copy".into());
                let _ = thread.spawn(move || send(fd, &data));
            }
            source::Event::Cancelled => {
                selection().owned.take_if(|(current, _)| current == source);
                source.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Events {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Events: ignore Manager);
delegate_noop!(Events: ignore WlSeat);
