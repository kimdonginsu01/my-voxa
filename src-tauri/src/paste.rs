//! Paste at the cursor: put text on the clipboard, then post Cmd+V (macOS).
//! No shell and no AppleScript: the text only ever travels through the clipboard.
use std::thread::sleep;
use std::time::Duration;

#[cfg(target_os = "macos")]
fn tap(keycode: u16, cmd: bool) -> Result<(), String> {
    use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    let src = || CGEventSource::new(CGEventSourceStateID::HIDSystemState).map_err(|_| "cannot create key event".to_string());
    let flags = if cmd { CGEventFlags::CGEventFlagCommand } else { CGEventFlags::CGEventFlagNull };
    for down in [true, false] {
        let ev = CGEvent::new_keyboard_event(src()?, keycode, down).map_err(|_| "cannot create key event".to_string())?;
        ev.set_flags(flags);
        ev.post(CGEventTapLocation::HID);
        sleep(Duration::from_millis(8));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn tap(_keycode: u16, _cmd: bool) -> Result<(), String> {
    Err("Pasting is only built for macOS in this version".into())
}

const KEY_V: u16 = 9;
const KEY_C: u16 = 8;
const KEY_RETURN: u16 = 36;

pub fn paste(text: &str, enter: bool) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    cb.set_text(text.to_string()).map_err(|e| e.to_string())?;
    sleep(Duration::from_millis(40));
    tap(KEY_V, true)?;
    if enter {
        sleep(Duration::from_millis(120));
        tap(KEY_RETURN, false)?;
    }
    Ok(())
}

/// Copies the selection in the front app (Cmd+C), reads it, then restores the clipboard.
pub fn selection() -> String {
    let Ok(mut cb) = arboard::Clipboard::new() else { return String::new() };
    let prev = cb.get_text().unwrap_or_default();
    let _ = cb.set_text(String::new());
    if tap(KEY_C, true).is_err() {
        return String::new();
    }
    sleep(Duration::from_millis(200));
    let sel = cb.get_text().unwrap_or_default();
    let _ = cb.set_text(prev);
    sel.trim().to_string()
}
