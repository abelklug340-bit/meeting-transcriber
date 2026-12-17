//! macOS: a session event tap, synthetic key events, and Core Audio's
//! "device is running somewhere" flag. Declared by hand so the crate has no
//! dependencies on a Mac.

use crate::combo::{Key, MOUSE_BASE};
use crate::{ListenerStatus, INJECT_MARK};
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

type CFTypeRef = *const c_void;
type CGEventRef = *mut c_void;

#[repr(C)]
struct AudioObjectPropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: unsafe extern "C" fn(*mut c_void, u32, CGEventRef, *mut c_void) -> CGEventRef,
        user_info: *mut c_void,
    ) -> CFTypeRef;
    fn CGEventTapEnable(tap: CFTypeRef, enable: bool);
    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
    fn CGEventGetFlags(event: CGEventRef) -> u64;
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventKeyboardSetUnicodeString(event: CGEventRef, length: usize, text: *const u16);
    fn CGEventCreateKeyboardEvent(source: CFTypeRef, keycode: u16, key_down: bool) -> CGEventRef;
    fn CGEventPost(tap: u32, event: CGEventRef);
    fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: CFTypeRef;
    fn CFMachPortCreateRunLoopSource(allocator: CFTypeRef, port: CFTypeRef, order: isize) -> CFTypeRef;
    fn CFRunLoopGetCurrent() -> CFTypeRef;
    fn CFRunLoopAddSource(run_loop: CFTypeRef, source: CFTypeRef, mode: CFTypeRef);
    fn CFRunLoopRun();
    fn CFRelease(object: CFTypeRef);
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
}

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyData(
        object: u32,
        address: *const AudioObjectPropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

const EVENT_KEY_DOWN: u32 = 10;
const EVENT_KEY_UP: u32 = 11;
const EVENT_FLAGS_CHANGED: u32 = 12;
const EVENT_OTHER_MOUSE_DOWN: u32 = 25;
const EVENT_OTHER_MOUSE_UP: u32 = 26;
const EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const EVENT_TAP_DISABLED_BY_USER: u32 = 0xFFFF_FFFF;

const FIELD_MOUSE_BUTTON: u32 = 3;
const FIELD_KEYCODE: u32 = 9;
const FIELD_SOURCE_USER_DATA: u32 = 42;

const FLAG_CAPS: u64 = 0x1_0000;
const FLAG_SHIFT: u64 = 0x2_0000;
const FLAG_CONTROL: u64 = 0x4_0000;
const FLAG_OPTION: u64 = 0x8_0000;
const FLAG_COMMAND: u64 = 0x10_0000;
const FLAG_FN: u64 = 0x80_0000;

const KEY_V: u16 = 9;
const KEY_CAPS: Key = 57;

static TAP: AtomicUsize = AtomicUsize::new(0);

fn modifier_flag(key: Key) -> Option<u64> {
    match key {
        54 | 55 => Some(FLAG_COMMAND),
        56 | 60 => Some(FLAG_SHIFT),
        58 | 61 => Some(FLAG_OPTION),
        59 | 62 => Some(FLAG_CONTROL),
        63 => Some(FLAG_FN),
        KEY_CAPS => Some(FLAG_CAPS),
        _ => None,
    }
}

pub fn is_modifier(key: Key) -> bool {
    key != KEY_CAPS && modifier_flag(key).is_some()
}

/// Position of a modifier in a combination's name: Control, Option, Shift, Command.
pub fn name_order(key: Key) -> u8 {
    match key {
        59 | 62 => 0,
        58 | 61 => 1,
        54 | 55 => 3,
        _ => 2,
    }
}

/// Bindings offered as one-click choices. The first is the default.
pub fn key_presets() -> Vec<Vec<Key>> {
    vec![vec![61], vec![54], vec![59, 58]] // Right Option, Right Command, Control + Option
}

pub fn is_typing_key(key: Key) -> bool {
    matches!(key, 0..=50 | 51 | 65..=92) && key != 10
}

pub fn os_is_down(key: Key) -> bool {
    unsafe {
        if key >= MOUSE_BASE {
            CGEventSourceButtonState(0, key - MOUSE_BASE)
        } else {
            CGEventSourceKeyState(0, key as u16)
        }
    }
}

pub fn reserved_reason(_keys: &[Key]) -> Option<&'static str> {
    None
}

pub fn combo_warning(keys: &[Key]) -> Option<&'static str> {
    let has = |k: Key| keys.contains(&k);
    if keys.len() == 2 && (has(55) || has(54)) && has(49) {
        return Some("Command + Space normally opens Spotlight. Both will happen unless you change one of them.");
    }
    if keys.len() == 1 && has(63) {
        return Some("macOS may also use the Fn (Globe) key for its own dictation or the emoji picker. Turn that off in System Settings, Keyboard, if both appear.");
    }
    None
}

pub fn key_name(key: Key) -> String {
    const LETTERS: [(Key, &str); 50] = [
        (0, "A"), (1, "S"), (2, "D"), (3, "F"), (4, "H"), (5, "G"), (6, "Z"), (7, "X"), (8, "C"), (9, "V"),
        (11, "B"), (12, "Q"), (13, "W"), (14, "E"), (15, "R"), (16, "Y"), (17, "T"), (18, "1"), (19, "2"),
        (20, "3"), (21, "4"), (22, "6"), (23, "5"), (24, "="), (25, "9"), (26, "7"), (27, "-"), (28, "8"),
        (29, "0"), (30, "]"), (31, "O"), (32, "U"), (33, "["), (34, "I"), (35, "P"), (37, "L"), (38, "J"),
        (39, "'"), (40, "K"), (41, ";"), (42, "\\"), (43, ","), (44, "/"), (45, "N"), (46, "M"), (47, "."),
        (50, "`"), (10, "§"), (65, "Num ."), (67, "Num *"),
    ];
    if let Some((_, name)) = LETTERS.iter().find(|(k, _)| *k == key) {
        return name.to_string();
    }
    let fixed = match key {
        36 => "Return",
        48 => "Tab",
        49 => "Space",
        51 => "Delete",
        53 => "Esc",
        54 => "Right Command",
        55 => "Command",
        56 => "Shift",
        57 => "Caps Lock",
        58 => "Option",
        59 => "Control",
        60 => "Right Shift",
        61 => "Right Option",
        62 => "Right Control",
        63 => "Fn",
        69 => "Num +",
        75 => "Num /",
        76 => "Num Enter",
        78 => "Num -",
        115 => "Home",
        116 => "Page Up",
        117 => "Forward Delete",
        119 => "End",
        121 => "Page Down",
        123 => "Left",
        124 => "Right",
        125 => "Down",
        126 => "Up",
        122 => "F1",
        120 => "F2",
        99 => "F3",
        118 => "F4",
        96 => "F5",
        97 => "F6",
        98 => "F7",
        100 => "F8",
        101 => "F9",
        109 => "F10",
        103 => "F11",
        111 => "F12",
        105 => "F13",
        107 => "F14",
        113 => "F15",
        106 => "F16",
        64 => "F17",
        79 => "F18",
        80 => "F19",
        90 => "F20",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.to_string();
    }
    match key {
        82..=89 => format!("Num {}", key - 82),
        91 | 92 => format!("Num {}", key - 83),
        k if k == MOUSE_BASE + 2 => "Middle mouse button".to_string(),
        k if k == MOUSE_BASE + 3 => "Mouse back button".to_string(),
        k if k == MOUSE_BASE + 4 => "Mouse forward button".to_string(),
        k if k >= MOUSE_BASE => format!("Mouse button {}", k - MOUSE_BASE + 1),
        k => format!("Key {k}"),
    }
}

/// macOS already runs audio callbacks on a real-time thread.
pub fn raise_audio_thread() -> bool {
    false
}

pub fn input_permission_granted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

pub fn insert_text(text: &str) -> Result<(), String> {
    if !input_permission_granted() { return Err("SpOken needs Accessibility permission to insert text".into()); }
    let mut chars = text.chars().peekable();
    while chars.peek().is_some() {
        // Quartz accepts short Unicode strings per keyboard event. Never split a surrogate pair.
        let mut packet = Vec::with_capacity(20);
        while let Some(&ch) = chars.peek() {
            if packet.len() + ch.len_utf16() > 20 { break; }
            packet.extend_from_slice(ch.encode_utf16(&mut [0; 2]));
            chars.next();
        }
        unsafe {
            for down in [true, false] {
                let event = CGEventCreateKeyboardEvent(std::ptr::null(), 0, down);
                if event.is_null() { return Err("macOS could not create a text event".into()); }
                CGEventSetFlags(event, 0);
                CGEventKeyboardSetUnicodeString(event, packet.len(), packet.as_ptr());
                CGEventSetIntegerValueField(event, FIELD_SOURCE_USER_DATA, INJECT_MARK as i64);
                CGEventPost(0, event);
                CFRelease(event as CFTypeRef);
            }
        }
    }
    Ok(())
}

pub fn send_paste() -> Result<(), String> {
    if !input_permission_granted() {
        return Err("SpOken needs Accessibility permission to paste into other apps".into());
    }
    unsafe {
        for down in [true, false] {
            let event = CGEventCreateKeyboardEvent(std::ptr::null(), KEY_V, down);
            if event.is_null() {
                return Err("macOS did not create the paste keystroke".into());
            }
            CGEventSetFlags(event, FLAG_COMMAND);
            CGEventSetIntegerValueField(event, FIELD_SOURCE_USER_DATA, INJECT_MARK as i64);
            CGEventPost(0, event);
            CFRelease(event as CFTypeRef);
            std::thread::sleep(Duration::from_millis(12));
        }
    }
    Ok(())
}

unsafe extern "C" fn tap_callback(_proxy: *mut c_void, kind: u32, event: CGEventRef, _info: *mut c_void) -> CGEventRef {
    if kind == EVENT_TAP_DISABLED_BY_TIMEOUT || kind == EVENT_TAP_DISABLED_BY_USER {
        // macOS switches a tap off if it is slow or after some system events.
        let tap = TAP.load(Ordering::SeqCst);
        if tap != 0 {
            CGEventTapEnable(tap as CFTypeRef, true);
        }
        return event;
    }
    let Some(engine) = crate::engine() else { return event };
    if CGEventGetIntegerValueField(event, FIELD_SOURCE_USER_DATA) == INJECT_MARK as i64 {
        return event;
    }
    match kind {
        EVENT_KEY_DOWN | EVENT_KEY_UP => {
            let key = CGEventGetIntegerValueField(event, FIELD_KEYCODE) as Key;
            if engine.handle_key(key, kind == EVENT_KEY_DOWN).swallow {
                return std::ptr::null_mut();
            }
        }
        EVENT_FLAGS_CHANGED => {
            let key = CGEventGetIntegerValueField(event, FIELD_KEYCODE) as Key;
            if is_modifier(key) {
                let flag_set = modifier_flag(key).map_or(false, |f| CGEventGetFlags(event) & f != 0);
                // With both the left and right key of a pair held, the flag
                // stays set when one is released, so track each key ourselves.
                let pressed = flag_set && !key_is_tracked(key);
                if pressed || key_is_tracked(key) {
                    set_tracked(key, pressed);
                    // Modifier events are never hidden: the system needs them.
                    engine.handle_key(key, pressed);
                }
            }
        }
        EVENT_OTHER_MOUSE_DOWN | EVENT_OTHER_MOUSE_UP => {
            let button = CGEventGetIntegerValueField(event, FIELD_MOUSE_BUTTON) as Key;
            if engine.handle_key(MOUSE_BASE + button, kind == EVENT_OTHER_MOUSE_DOWN).swallow {
                return std::ptr::null_mut();
            }
        }
        _ => {}
    }
    event
}

static MODIFIERS_DOWN: AtomicUsize = AtomicUsize::new(0);

fn modifier_bit(key: Key) -> usize {
    1usize << (key.saturating_sub(54).min(15))
}

fn key_is_tracked(key: Key) -> bool {
    MODIFIERS_DOWN.load(Ordering::SeqCst) & modifier_bit(key) != 0
}

fn set_tracked(key: Key, down: bool) {
    if down {
        MODIFIERS_DOWN.fetch_or(modifier_bit(key), Ordering::SeqCst);
    } else {
        MODIFIERS_DOWN.fetch_and(!modifier_bit(key), Ordering::SeqCst);
    }
}

pub fn spawn_listener() {
    std::thread::Builder::new()
        .name("spoken-input-tap".into())
        .spawn(|| unsafe {
            let Some(engine) = crate::engine() else { return };
            let mask: u64 = (1 << EVENT_KEY_DOWN)
                | (1 << EVENT_KEY_UP)
                | (1 << EVENT_FLAGS_CHANGED)
                | (1 << EVENT_OTHER_MOUSE_DOWN)
                | (1 << EVENT_OTHER_MOUSE_UP);
            // The tap can only be created once Accessibility permission has
            // been granted, so keep trying until the user grants it.
            let tap = loop {
                let tap = CGEventTapCreate(1, 0, 0, mask, tap_callback, std::ptr::null_mut());
                if !tap.is_null() {
                    break tap;
                }
                engine.set_status(ListenerStatus::NeedsPermission);
                std::thread::sleep(Duration::from_secs(2));
            };
            TAP.store(tap as usize, Ordering::SeqCst);
            let source = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
            if source.is_null() {
                engine.set_status(ListenerStatus::Failed("macOS did not attach the key listener".into()));
                return;
            }
            CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopCommonModes);
            CGEventTapEnable(tap, true);
            engine.set_status(ListenerStatus::Running);
            CFRunLoopRun();
            engine.set_status(ListenerStatus::NotStarted);
        })
        .ok();
}

pub fn bindings_changed() {}

pub fn mic_users() -> Option<Vec<String>> {
    const SYSTEM_OBJECT: u32 = 1;
    const DEFAULT_INPUT_DEVICE: u32 = u32::from_be_bytes(*b"dIn ");
    const RUNNING_SOMEWHERE: u32 = u32::from_be_bytes(*b"gone");
    const SCOPE_GLOBAL: u32 = u32::from_be_bytes(*b"glob");

    unsafe {
        let mut device: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let address = AudioObjectPropertyAddress { selector: DEFAULT_INPUT_DEVICE, scope: SCOPE_GLOBAL, element: 0 };
        let status = AudioObjectGetPropertyData(
            SYSTEM_OBJECT,
            &address,
            0,
            std::ptr::null(),
            &mut size,
            &mut device as *mut u32 as *mut c_void,
        );
        if status != 0 || device == 0 {
            return None;
        }
        let mut running: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let address = AudioObjectPropertyAddress { selector: RUNNING_SOMEWHERE, scope: SCOPE_GLOBAL, element: 0 };
        let status = AudioObjectGetPropertyData(
            device,
            &address,
            0,
            std::ptr::null(),
            &mut size,
            &mut running as *mut u32 as *mut c_void,
        );
        if status != 0 {
            return None;
        }
        Some(if running != 0 { vec!["Another app".to_string()] } else { Vec::new() })
    }
}
