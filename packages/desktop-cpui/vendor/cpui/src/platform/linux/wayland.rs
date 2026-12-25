//! A Wayland window exported through the xdg-foreign protocol, so that a dialog of the desktop
//! portal, another application, stands over it as over its parent; and raised through the
//! xdg-activation protocol, on the token of the user's own action.

// Scope: this module. Every `unsafe` block has a `// SAFETY:` comment.
#![allow(unsafe_code)] // winit's display and surface, shared through their raw pointers

use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use winit::window::Window;

use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;
use wayland_protocols::xdg::foreign::zv2::client::zxdg_exported_v2::{self, ZxdgExportedV2};
use wayland_protocols::xdg::foreign::zv2::client::zxdg_exporter_v2::ZxdgExporterV2;

/// An exported window, exported until dropped. Drop it before the window.
pub(crate) struct Exported {
    exported: ZxdgExportedV2,
    /// The portal's form of the handle: `wayland:` and the handle.
    pub(super) handle: String,
    _queue: EventQueue<Handle>,
    connection: Connection,
}

impl Drop for Exported {
    fn drop(&mut self) {
        self.exported.destroy();
        let _ = self.connection.flush();
    }
}

/// A connection to the display of the Wayland `window`, and its `wl_surface`; `None` if it is not
/// a Wayland window.
fn attach(window: &Window) -> Option<(Connection, WlSurface)> {
    let (Ok(RawWindowHandle::Wayland(surface)), Ok(RawDisplayHandle::Wayland(display))) = (
        window.window_handle().map(|handle| handle.as_raw()),
        window.display_handle().map(|handle| handle.as_raw()),
    ) else {
        return None;
    };
    let (display, surface) = (display.display.as_ptr(), surface.surface.as_ptr());
    // SAFETY: the live window's display, which stays open while it does, longer than the result
    // that its owner drops first. This connection shares it on a queue of its own and does not
    // close it.
    let connection =
        Connection::from_backend(unsafe { Backend::from_foreign_display(display.cast()) });
    // SAFETY: the live window's `wl_surface`, used only for the requests made on it.
    let surface = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) };
    let surface = WlSurface::from_id(&connection, surface.ok()?).ok()?;
    Some((connection, surface))
}

/// Exports `window` if it is a Wayland window; `None` otherwise or if the compositor cannot.
pub(super) fn export(window: &Window) -> Option<Exported> {
    let (connection, surface) = attach(window)?;
    let (globals, mut queue) = registry_queue_init::<Handle>(&connection).ok()?;
    let exporter: ZxdgExporterV2 = globals.bind(&queue.handle(), 1..=1, ()).ok()?;
    let exported = exporter.export_toplevel(&surface, &queue.handle(), ());
    exporter.destroy();
    let mut handle = Handle(None);
    while handle.0.is_none() {
        if queue.blocking_dispatch(&mut handle).is_err() {
            exported.destroy();
            return None;
        }
    }
    Some(Exported {
        exported,
        handle: format!("wayland:{}", handle.0?),
        _queue: queue,
        connection,
    })
}

/// Asks the compositor to give the Wayland `window` the focus and bring it forward, as the user's
/// own action `token` says to. `None` if the compositor has no xdg-activation or the request could
/// not be made; it may still refuse the token.
pub(super) fn activate(window: &Window, token: &str) -> Option<()> {
    let (connection, surface) = attach(window)?;
    let (globals, queue) = registry_queue_init::<Handle>(&connection).ok()?;
    let activation: XdgActivationV1 = globals.bind(&queue.handle(), 1..=1, ()).ok()?;
    activation.activate(token.to_owned(), &surface);
    activation.destroy();
    connection.flush().ok()
}

/// Makes the Wayland `window` stay over `parent`: the compositor keeps its toplevel above
/// `parent`'s and treats it as belonging to it.
pub(super) fn set_parent(window: &Window, parent: &Window) -> Option<()> {
    use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
    use winit::platform::wayland::WindowExtWayland;
    let (child, parent) = (window.xdg_toplevel()?, parent.xdg_toplevel()?);
    let Ok(RawDisplayHandle::Wayland(display)) = window.display_handle().map(|h| h.as_raw()) else {
        return None;
    };
    // SAFETY: the live windows' display, which stays open while they do; this connection shares
    // it for the request below and does not close it.
    let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
    let connection = Connection::from_backend(backend);
    let toplevel = |toplevel: std::ptr::NonNull<std::ffi::c_void>| {
        // SAFETY: a live window's `xdg_toplevel`, used only for the request below.
        let id = unsafe { ObjectId::from_ptr(XdgToplevel::interface(), toplevel.as_ptr().cast()) };
        XdgToplevel::from_id(&connection, id.ok()?).ok()
    };
    toplevel(child)?.set_parent(Some(&toplevel(parent)?));
    connection.flush().ok()
}

/// The handle the compositor gives the export.
struct Handle(Option<String>);

impl Dispatch<WlRegistry, GlobalListContents> for Handle {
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

impl Dispatch<ZxdgExporterV2, ()> for Handle {
    fn event(
        _: &mut Self,
        _: &ZxdgExporterV2,
        _: <ZxdgExporterV2 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<XdgActivationV1, ()> for Handle {
    fn event(
        _: &mut Self,
        _: &XdgActivationV1,
        _: <XdgActivationV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZxdgExportedV2, ()> for Handle {
    fn event(
        handle: &mut Self,
        _: &ZxdgExportedV2,
        event: zxdg_exported_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_exported_v2::Event::Handle { handle: exported } = event {
            handle.0 = Some(exported);
        }
    }
}
