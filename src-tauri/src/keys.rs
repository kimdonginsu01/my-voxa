//! Global talk key (macOS): a pass-through CGEventTap that only watches the chosen keys.
//! It never changes or swallows events, so it needs Accessibility and nothing else.

/// KeyboardEvent.code (what the Settings page records) -> macOS virtual key code.
pub fn mac_keycode(code: &str) -> Option<u16> {
    let k = match code {
        "ControlLeft" => 59, "ControlRight" => 62, "AltLeft" => 58, "AltRight" => 61,
        "ShiftLeft" => 56, "ShiftRight" => 60, "MetaLeft" => 55, "MetaRight" => 54,
        "Space" => 49, "Tab" => 48, "Backquote" => 50, "Minus" => 27, "Equal" => 24,
        "BracketLeft" => 33, "BracketRight" => 30, "Backslash" => 42, "Semicolon" => 41, "Quote" => 39,
        "Comma" => 43, "Period" => 47, "Slash" => 44, "Insert" => 114, "Delete" => 117, "Home" => 115,
        "End" => 119, "PageUp" => 116, "PageDown" => 121, "ArrowLeft" => 123, "ArrowRight" => 124,
        "ArrowDown" => 125, "ArrowUp" => 126,
        "KeyA" => 0, "KeyS" => 1, "KeyD" => 2, "KeyF" => 3, "KeyH" => 4, "KeyG" => 5, "KeyZ" => 6,
        "KeyX" => 7, "KeyC" => 8, "KeyV" => 9, "KeyB" => 11, "KeyQ" => 12, "KeyW" => 13, "KeyE" => 14,
        "KeyR" => 15, "KeyY" => 16, "KeyT" => 17, "KeyO" => 31, "KeyU" => 32, "KeyI" => 34, "KeyP" => 35,
        "KeyL" => 37, "KeyJ" => 38, "KeyK" => 40, "KeyN" => 45, "KeyM" => 46,
        "Digit1" => 18, "Digit2" => 19, "Digit3" => 20, "Digit4" => 21, "Digit5" => 23, "Digit6" => 22,
        "Digit7" => 26, "Digit8" => 28, "Digit9" => 25, "Digit0" => 29,
        "F1" => 122, "F2" => 120, "F3" => 99, "F4" => 118, "F5" => 96, "F6" => 97, "F7" => 98, "F8" => 100,
        "F9" => 101, "F10" => 109, "F11" => 103, "F12" => 111, "F13" => 105, "F14" => 107, "F15" => 113,
        "F16" => 106, "F17" => 64, "F18" => 79, "F19" => 80, "F20" => 90,
        "Numpad0" => 82, "Numpad1" => 83, "Numpad2" => 84, "Numpad3" => 85, "Numpad4" => 86,
        "Numpad5" => 87, "Numpad6" => 88, "Numpad7" => 89, "Numpad8" => 91, "Numpad9" => 92,
        "NumpadDecimal" => 65, "NumpadMultiply" => 67, "NumpadAdd" => 69, "NumpadSubtract" => 78,
        "NumpadDivide" => 75,
        _ => return None,
    };
    Some(k)
}

/// Maps a whole talk-key combo, or nothing: a combo with an unknown key must not shrink to its known part.
pub fn map_combo(codes: &[String]) -> Option<Vec<u16>> {
    if codes.is_empty() || codes.len() > 3 {
        return None;
    }
    codes.iter().map(|c| mac_keycode(c)).collect()
}

/// Device-dependent flag bit for each modifier key code (left/right distinguished).
pub fn modifier_bit(keycode: u16) -> Option<u64> {
    Some(match keycode {
        59 => 0x0001, 62 => 0x2000, // control L/R
        56 => 0x0002, 60 => 0x0004, // shift L/R
        55 => 0x0008, 54 => 0x0010, // command L/R
        58 => 0x0020, 61 => 0x0040, // option L/R
        _ => return None,
    })
}

/// Which talk keys are held. Pure state machine, driven by the event tap.
#[derive(Default)]
pub struct Hold {
    pub codes: Vec<u16>,
    down: std::collections::HashSet<u16>,
    active: bool,
}

impl Hold {
    pub fn set(&mut self, codes: Vec<u16>) {
        self.codes = codes;
        self.down.clear();
        self.active = false;
    }

    /// Forget every held key (the event tap was disabled and may have missed key-ups).
    /// Returns Some(false) if the combo was active.
    pub fn reset(&mut self) -> Option<bool> {
        self.down.clear();
        self.update()
    }

    /// Key down/up for a non-modifier key. Returns Some(new_active) when the combo changes.
    pub fn key(&mut self, keycode: u16, is_down: bool) -> Option<bool> {
        if !self.codes.contains(&keycode) {
            return None;
        }
        if is_down { self.down.insert(keycode); } else { self.down.remove(&keycode); }
        self.update()
    }

    /// A modifier changed: resync every modifier from the flags, so a missed key-up cannot stick.
    pub fn flags(&mut self, flags: u64) -> Option<bool> {
        for &k in &self.codes {
            if let Some(bit) = modifier_bit(k) {
                if flags & bit != 0 { self.down.insert(k); } else { self.down.remove(&k); }
            }
        }
        self.update()
    }

    fn update(&mut self) -> Option<bool> {
        let all = !self.codes.is_empty() && self.codes.iter().all(|k| self.down.contains(k));
        if all != self.active {
            self.active = all;
            Some(all)
        } else {
            None
        }
    }
}

#[cfg(target_os = "macos")]
pub mod mac {
    use super::Hold;
    use core_foundation::base::TCFType;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop};
    use core_foundation::string::{CFString, CFStringRef};
    use core_graphics::event::{CGEventField, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType, EventField};
    use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
    use std::sync::Mutex;

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
        fn AXIsProcessTrustedWithOptions(options: core_foundation::dictionary::CFDictionaryRef) -> bool;
        static kAXTrustedCheckOptionPrompt: CFStringRef;
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventTapEnable(tap: *mut std::ffi::c_void, enable: bool);
    }

    pub static HOLD: Mutex<Option<Hold>> = Mutex::new(None);
    static RUNNING: AtomicBool = AtomicBool::new(false);
    static TAP: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());

    pub fn trusted() -> bool {
        unsafe { AXIsProcessTrusted() }
    }

    /// Shows the system prompt that sends the user to Accessibility settings.
    pub fn prompt() -> bool {
        unsafe {
            let key = CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt);
            let opts = CFDictionary::from_CFType_pairs(&[(key, CFBoolean::true_value())]);
            AXIsProcessTrustedWithOptions(opts.as_concrete_TypeRef())
        }
    }

    pub fn running() -> bool {
        RUNNING.load(Ordering::SeqCst)
    }

    /// Starts the tap thread once Accessibility is granted. `emit(true)` on combo down, `emit(false)` on up.
    pub fn start(emit: impl Fn(bool) + Send + Sync + 'static) -> bool {
        if running() || !trusted() {
            return running();
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let tap = CGEventTap::new(
                CGEventTapLocation::Session,
                CGEventTapPlacement::HeadInsertEventTap,
                CGEventTapOptions::Default,
                vec![CGEventType::KeyDown, CGEventType::KeyUp, CGEventType::FlagsChanged],
                move |_proxy, ty, ev| {
                    match ty {
                        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput => {
                            let p = TAP.load(Ordering::SeqCst);
                            if !p.is_null() {
                                unsafe { CGEventTapEnable(p, true) };
                            }
                            if let Some(active) = HOLD.lock().ok().and_then(|mut g| g.as_mut()?.reset()) {
                                emit(active);
                            }
                        }
                        CGEventType::KeyDown | CGEventType::KeyUp | CGEventType::FlagsChanged => {
                            let kc = ev.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE as CGEventField) as u16;
                            let changed = HOLD.lock().ok().and_then(|mut g| {
                                let h = g.as_mut()?;
                                match ty {
                                    CGEventType::FlagsChanged => h.flags(ev.get_flags().bits()),
                                    CGEventType::KeyDown => h.key(kc, true),
                                    _ => h.key(kc, false),
                                }
                            });
                            if let Some(active) = changed {
                                emit(active);
                            }
                        }
                        _ => {}
                    }
                    None // pass every event through untouched
                },
            );
            match tap {
                Ok(tap) => {
                    let Ok(src) = tap.mach_port.create_runloop_source(0) else {
                        let _ = tx.send(false);
                        return;
                    };
                    TAP.store(tap.mach_port.as_concrete_TypeRef() as *mut _, Ordering::SeqCst);
                    unsafe { CFRunLoop::get_current().add_source(&src, kCFRunLoopCommonModes) };
                    tap.enable();
                    RUNNING.store(true, Ordering::SeqCst);
                    let _ = tx.send(true);
                    CFRunLoop::run_current();
                    RUNNING.store(false, Ordering::SeqCst);
                }
                Err(()) => {
                    let _ = tx.send(false);
                }
            }
        });
        rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_common_codes() {
        assert_eq!(mac_keycode("ControlLeft"), Some(59));
        assert_eq!(mac_keycode("AltRight"), Some(61));
        assert_eq!(mac_keycode("KeyV"), Some(9));
        assert_eq!(mac_keycode("F9"), Some(101));
        assert_eq!(mac_keycode("Nope"), None);
    }

    #[test]
    fn combo_is_all_or_nothing() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(map_combo(&s(&["ControlLeft", "AltLeft"])), Some(vec![59, 58]));
        assert_eq!(map_combo(&s(&["ControlLeft", "CapsLock"])), None);
        assert_eq!(map_combo(&s(&["F24"])), None);
        assert_eq!(map_combo(&[]), None);
        assert_eq!(map_combo(&s(&["KeyA", "KeyB", "KeyC", "KeyD"])), None);
    }

    #[test]
    fn reset_releases_an_active_combo() {
        let mut h = Hold::default();
        h.set(vec![101]);
        assert_eq!(h.key(101, true), Some(true));
        assert_eq!(h.reset(), Some(false));
        assert_eq!(h.reset(), None);
    }

    #[test]
    fn combo_of_two_modifiers() {
        let mut h = Hold::default();
        h.set(vec![59, 58]); // Ctrl-L + Option-L
        assert_eq!(h.flags(0x0001), None); // only ctrl
        assert_eq!(h.flags(0x0001 | 0x0020), Some(true)); // both down
        assert_eq!(h.flags(0x0001 | 0x0020), None); // no change
        assert_eq!(h.flags(0x0020), Some(false)); // ctrl released
    }

    #[test]
    fn right_option_alone_ignores_left_option() {
        let mut h = Hold::default();
        h.set(vec![61]);
        assert_eq!(h.flags(0x0020), None); // left option
        assert_eq!(h.flags(0x0040), Some(true));
        assert_eq!(h.flags(0), Some(false));
    }

    #[test]
    fn modifier_plus_normal_key_and_unrelated_keys() {
        let mut h = Hold::default();
        h.set(vec![59, 101]); // Ctrl + F9
        assert_eq!(h.key(0, true), None); // 'a' is not a talk key
        assert_eq!(h.key(101, true), None);
        assert_eq!(h.flags(0x0001), Some(true));
        assert_eq!(h.key(101, false), Some(false));
    }

    #[test]
    fn empty_combo_never_fires_and_set_resets() {
        let mut h = Hold::default();
        assert_eq!(h.flags(0xffff), None);
        h.set(vec![61]);
        assert_eq!(h.flags(0x0040), Some(true));
        h.set(vec![61]);
        assert_eq!(h.flags(0x0040), Some(true)); // reset forgot the previous state
    }
}
