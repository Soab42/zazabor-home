//! Whether a text field has the keyboard focus on this PC, so the phone can bring up its keyboard
//! when one is clicked (docs/plans/remote.md). It listens to the accessibility bus (AT-SPI) for
//! focus changes, the way screen readers do, and asks the newly focused object whether it is
//! editable (a text box, a text area, a terminal, an editable web page area).
//!
//! GTK and GNOME apps and terminals always report focus. Chrome, Electron apps (VS Code) and
//! Firefox only do while the desktop's accessibility is on (`toolkit-accessibility`), which is
//! their own choice; without it they stay silent and the phone's keyboard button is the way.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gio::glib;
use gio::prelude::*;

type Result<T> = std::result::Result<T, String>;

/// AT-SPI's state bit for "editable" (`ATSPI_STATE_EDITABLE`) and the terminal role.
const STATE_EDITABLE: u32 = 7;
const ROLE_TERMINAL: u32 = 60;
const EVENT: &str = "object:state-changed:focused";

/// Whether a focused object with these states and role takes typing.
pub fn takes_text(states: &[u32], role: u32) -> bool {
    let editable = states.first().is_some_and(|w| w & (1 << STATE_EDITABLE) != 0);
    editable || role == ROLE_TERMINAL
}

/// Watches until dropped.
pub struct Watch {
    stop: Arc<AtomicBool>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// The accessibility bus's address: the variable, else the session bus's `org.a11y.Bus`.
fn bus_address() -> Result<String> {
    if let Ok(a) = std::env::var("AT_SPI_BUS_ADDRESS") {
        if !a.is_empty() {
            return Ok(a);
        }
    }
    let session = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).map_err(|e| e.to_string())?;
    let reply = session
        .call_sync(Some("org.a11y.Bus"), "/org/a11y/bus", "org.a11y.Bus", "GetAddress", None, Some(glib::VariantTy::new("(s)").unwrap()), gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE)
        .map_err(|e| e.to_string())?;
    reply.child_value(0).get::<String>().ok_or_else(|| "The accessibility bus has no address.".to_string())
}

/// Calls `on_change(true)` when a text field gets the focus and `on_change(false)` when something
/// else does, on a thread of its own, until the watch is dropped.
pub fn watch(on_change: impl Fn(bool) + Send + 'static) -> Result<Watch> {
    let stop = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<()>>();
    let stopped = stop.clone();
    std::thread::Builder::new()
        .name("remote-textfocus".into())
        .spawn(move || {
            let ctx = glib::MainContext::new();
            let run = ctx.with_thread_default(|| {
                let conn = match connect() {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let last = std::cell::Cell::new(None::<bool>);
                let _id = conn.signal_subscribe(None, Some("org.a11y.atspi.Event.Object"), Some("StateChanged"), None, Some("focused"), gio::DBusSignalFlags::NONE, move |conn, sender, path, _, _, params| {
                    // Only gains: a loss is followed by the next object's gain.
                    if params.try_child_value(1).and_then(|v| v.get::<i32>()) != Some(1) {
                        return;
                    }
                    let call = |method: &str, ty: &str| conn.call_sync(Some(sender), path, "org.a11y.atspi.Accessible", method, None, Some(glib::VariantTy::new(ty).unwrap()), gio::DBusCallFlags::NONE, 500, gio::Cancellable::NONE).ok();
                    let states = call("GetState", "(au)").and_then(|v| v.child_value(0).get::<Vec<u32>>()).unwrap_or_default();
                    let role = call("GetRole", "(u)").and_then(|v| v.child_value(0).get::<u32>()).unwrap_or(0);
                    let text = takes_text(&states, role);
                    if last.get() != Some(text) {
                        last.set(Some(text));
                        on_change(text);
                    }
                });
                let _ = ready_tx.send(Ok(()));
                // Wakes now and then to notice the stop.
                let wake = glib::timeout_source_new(Duration::from_millis(250), None, glib::Priority::DEFAULT, || glib::ControlFlow::Continue);
                wake.attach(Some(&glib::MainContext::ref_thread_default()));
                while !stopped.load(Ordering::SeqCst) {
                    glib::MainContext::ref_thread_default().iteration(true);
                }
                wake.destroy();
                let _ = conn.close_sync(gio::Cancellable::NONE);
            });
            if run.is_err() {
                eprintln!("Remote: the text-focus watch couldn't take its main context");
            }
        })
        .map_err(|e| e.to_string())?;
    match ready_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => Ok(Watch { stop }),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("The accessibility bus didn't answer.".into()),
    }
}

/// Connects to the accessibility bus and asks the registry for focus events (apps only send the
/// events someone registered for; the registration ends with this connection).
fn connect() -> Result<gio::DBusConnection> {
    let address = bus_address()?;
    let conn = gio::DBusConnection::for_address_sync(&address, gio::DBusConnectionFlags::AUTHENTICATION_CLIENT | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION, None, gio::Cancellable::NONE)
        .map_err(|e| format!("No accessibility bus: {e}"))?;
    let register = |args: glib::Variant| conn.call_sync(Some("org.a11y.atspi.Registry"), "/org/a11y/atspi/registry", "org.a11y.atspi.Registry", "RegisterEvent", Some(&args), None, gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE);
    // Older registries take the event alone, newer ones also properties and an app.
    register((EVENT,).to_variant())
        .or_else(|_| register((EVENT, Vec::<String>::new(), "").to_variant()))
        .map_err(|e| format!("The accessibility registry refused: {e}"))?;
    Ok(conn)
}
