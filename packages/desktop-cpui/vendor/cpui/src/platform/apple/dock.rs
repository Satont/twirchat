//! The Dock (macOS): bringing the application forward, asking for attention, and the badge on
//! its icon.

use std::cell::Cell;
use std::ptr;

use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send, sel};

use super::clipboard::ns_string;
use crate::window::Attention;

/// `NSRequestUserAttentionType`.
const CRITICAL_REQUEST: usize = 0;
const INFORMATIONAL_REQUEST: usize = 10;

thread_local! {
    /// The pending attention request, to cancel it.
    static REQUEST: Cell<Option<isize>> = const { Cell::new(None) };
}

fn app() -> *mut AnyObject {
    // SAFETY: a class method returning the shared application, on the main thread.
    unsafe { msg_send![class!(NSApplication), sharedApplication] }
}

/// Makes the application active, so that its window can come to the front.
pub(crate) fn activate() {
    // SAFETY: public NSApplication methods on the main thread. `activate` replaces
    // `activateIgnoringOtherApps:` from macOS 14; earlier systems have only the latter.
    unsafe {
        let app = app();
        let current: Bool = msg_send![app, respondsToSelector: sel!(activate)];
        if current.as_bool() {
            let _: () = msg_send![app, activate];
        } else {
            let _: () = msg_send![app, activateIgnoringOtherApps: Bool::YES];
        }
    }
}

/// Bounces the Dock icon, or stops: a new request replaces the pending one.
pub(crate) fn request_attention(attention: Option<Attention>) {
    // SAFETY: public NSApplication methods on the main thread; the cancelled request is one this
    // application made, and AppKit ignores one already ended.
    unsafe {
        if let Some(request) = REQUEST.take() {
            let _: () = msg_send![app(), cancelUserAttentionRequest: request];
        }
        let Some(attention) = attention else {
            return;
        };
        let kind = match attention {
            Attention::Informational => INFORMATIONAL_REQUEST,
            Attention::Critical => CRITICAL_REQUEST,
        };
        let request: isize = msg_send![app(), requestUserAttention: kind];
        // Zero while the application is active: nothing to cancel.
        REQUEST.set((request != 0).then_some(request));
    }
}

/// Shows `text` on the Dock icon, or removes the badge.
pub(crate) fn set_badge(text: Option<&str>) {
    let label = text.and_then(ns_string);
    let label = label.as_deref().map_or(ptr::null(), ptr::from_ref);
    // SAFETY: public NSApplication and NSDockTile methods on the main thread; the label is nil or
    // a valid NSString, which the Dock tile copies.
    unsafe {
        let tile: *mut AnyObject = msg_send![app(), dockTile];
        let _: () = msg_send![tile, setBadgeLabel: label];
    }
}
