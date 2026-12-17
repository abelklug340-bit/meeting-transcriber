//! Windows: low-level keyboard and mouse hooks, SendInput, and the
//! microphone consent store in the registry.

use crate::combo::{Key, MOUSE_BASE};
use crate::{ListenerStatus, INJECT_MARK};
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_QWORD,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT,
    MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_KEYDOWN, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_SYSKEYDOWN, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

const VK_SHIFT: Key = 0x10;
const VK_CONTROL: Key = 0x11;
const VK_MENU: Key = 0x12;
const VK_LWIN: Key = 0x5B;
const VK_RWIN: Key = 0x5C;
const VK_LSHIFT: Key = 0xA0;
const VK_RMENU: Key = 0xA5;
const VK_LMENU: Key = 0xA4;
const VK_LCONTROL: Key = 0xA2;
const VK_RCONTROL: Key = 0xA3;
const VK_DELETE: Key = 0x2E;
const VK_L: Key = 0x4C;
const VK_V: u16 = 0x56;
/// An unassigned key code. Sending it while Win or Alt is held stops Windows
/// from opening the Start menu or focusing the menu bar on release.
const VK_MASK: u16 = 0xE8;

const MOUSE_MIDDLE: Key = MOUSE_BASE + 3;
const MOUSE_X1: Key = MOUSE_BASE + 4;
const MOUSE_X2: Key = MOUSE_BASE + 5;

const WM_RECONFIGURE: u32 = WM_APP + 1;

static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);

pub fn is_modifier(key: Key) -> bool {
    matches!(key, VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN) || (VK_LSHIFT..=VK_RMENU).contains(&key)
}

/// Position of a modifier in a combination's name: Ctrl, Alt, Shift, Windows.
pub fn name_order(key: Key) -> u8 {
    match key {
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL => 0,
        VK_MENU | VK_LMENU | VK_RMENU => 1,
        VK_LWIN | VK_RWIN => 3,
        _ => 2,
    }
}

/// Bindings offered as one-click choices. The first is the default.
pub fn key_presets() -> Vec<Vec<Key>> {
    vec![
        vec![VK_LCONTROL, VK_LWIN],
        vec![VK_RCONTROL],
        vec![VK_LCONTROL, 0x20], // Ctrl + Space
        vec![VK_RMENU],
        vec![0x78], // F9
    ]
}

fn needs_mask(key: Key) -> bool {
    matches!(key, VK_LWIN | VK_RWIN | VK_MENU | VK_LMENU | VK_RMENU)
}

pub fn is_typing_key(key: Key) -> bool {
    matches!(key, 0x08 | 0x09 | 0x0D | 0x20) // Backspace, Tab, Enter, Space
        || (0x30..=0x5A).contains(&key) // digits and letters
        || (0x60..=0x6F).contains(&key) // number pad
        || (0xBA..=0xE2).contains(&key) // punctuation
}

pub fn os_is_down(key: Key) -> bool {
    let vk = match key {
        MOUSE_MIDDLE => 0x04,
        MOUSE_X1 => 0x05,
        MOUSE_X2 => 0x06,
        k if k < MOUSE_BASE => k as i32,
        _ => return true,
    };
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

pub fn reserved_reason(keys: &[Key]) -> Option<&'static str> {
    let has = |k: Key| keys.contains(&k);
    let win = has(VK_LWIN) || has(VK_RWIN);
    let ctrl = has(VK_CONTROL) || has(VK_LCONTROL) || has(VK_RCONTROL);
    let alt = has(VK_MENU) || has(VK_LMENU) || has(VK_RMENU);
    if win && has(VK_L) && keys.len() == 2 {
        return Some("Windows + L locks the computer. Windows does not let any app take it over.");
    }
    if ctrl && alt && has(VK_DELETE) {
        return Some("Ctrl + Alt + Delete belongs to Windows. No app can take it over.");
    }
    None
}

pub fn combo_warning(keys: &[Key]) -> Option<&'static str> {
    if keys.len() == 1 && matches!(keys[0], VK_LWIN | VK_RWIN) {
        return Some("While this is set, pressing the Windows key alone will no longer open the Start menu. Shortcuts such as Windows + E still work.");
    }
    if keys.len() == 1 && matches!(keys[0], VK_MENU | VK_LMENU | VK_RMENU) {
        return Some("While this is set, pressing Alt alone will no longer jump to an app's menu bar. Shortcuts such as Alt + Tab still work.");
    }
    None
}

pub fn key_name(key: Key) -> String {
    let fixed = match key {
        MOUSE_MIDDLE => "Middle mouse button",
        MOUSE_X1 => "Mouse back button",
        MOUSE_X2 => "Mouse forward button",
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x10 | 0xA0 => "Shift",
        0xA1 => "Right Shift",
        0x11 | 0xA2 => "Ctrl",
        0xA3 => "Right Ctrl",
        0x12 | 0xA4 => "Alt",
        0xA5 => "Right Alt",
        0x13 => "Pause",
        0x14 => "Caps Lock",
        0x1B => "Esc",
        0x20 => "Space",
        0x21 => "Page Up",
        0x22 => "Page Down",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x2C => "Print Screen",
        0x2D => "Insert",
        0x2E => "Delete",
        0x5B => "Windows",
        0x5C => "Right Windows",
        0x5D => "Menu",
        0x6A => "Num *",
        0x6B => "Num +",
        0x6D => "Num -",
        0x6E => "Num .",
        0x6F => "Num /",
        0x90 => "Num Lock",
        0x91 => "Scroll Lock",
        0xBA => ";",
        0xBB => "=",
        0xBC => ",",
        0xBD => "-",
        0xBE => ".",
        0xBF => "/",
        0xC0 => "`",
        0xDB => "[",
        0xDC => "\\",
        0xDD => "]",
        0xDE => "'",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.to_string();
    }
    match key {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(key).map(|c| c.to_string()).unwrap_or_default(),
        0x60..=0x69 => format!("Num {}", key - 0x60),
        0x70..=0x87 => format!("F{}", key - 0x6F),
        k if k >= MOUSE_BASE => format!("Mouse button {}", k - MOUSE_BASE),
        k => format!("Key {k:#04X}"),
    }
}

fn key_input(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: INJECT_MARK,
            },
        },
    }
}

fn send_inputs(inputs: &[INPUT]) -> bool {
    let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}

fn send_mask() {
    send_inputs(&[key_input(VK_MASK, false), key_input(VK_MASK, true)]);
}

/// The audio library means to raise its capture thread's priority but hands
/// Windows a thread number where a handle is needed, so nothing happens.
/// Called from inside the callback, this does it properly: the thread that
/// collects microphone audio is then not held up by a busy processor.
pub fn raise_audio_thread() -> bool {
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) != 0 }
}

pub fn insert_text(text: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::KEYEVENTF_UNICODE;
    let mut events = Vec::with_capacity(text.len() * 2);
    for unit in text.encode_utf16() {
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            events.push(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT {
                wVk: 0, wScan: if unit == 10 { 13 } else { unit }, dwFlags: flags, time: 0, dwExtraInfo: INJECT_MARK,
            }}});
        }
    }
    if send_inputs(&events) { Ok(()) } else { Err("Windows could not insert the text".into()) }
}

pub fn send_paste() -> Result<(), String> {
    let ctrl = VK_CONTROL as u16;
    let ok = send_inputs(&[
        key_input(ctrl, false),
        key_input(VK_V, false),
        key_input(VK_V, true),
        key_input(ctrl, true),
    ]);
    if ok {
        Ok(())
    } else {
        Err("Windows did not accept the paste keystroke (the active window may be running as administrator)".into())
    }
}

pub fn input_permission_granted() -> bool {
    true
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = &*(lparam as *const KBDLLHOOKSTRUCT);
        if info.dwExtraInfo != INJECT_MARK {
            if let Some(engine) = crate::engine() {
                let pressed = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let key = info.vkCode as Key;
                let outcome = engine.handle_key(key, pressed);
                // A binding that includes Win or Alt must not open the Start menu
                // or the menu bar when that key is let go, whichever key completed it.
                let masked = [VK_LWIN, VK_RWIN, VK_LMENU, VK_RMENU];
                if pressed && outcome.engaged && (needs_mask(key) || masked.iter().any(|held| os_is_down(*held))) {
                    send_mask();
                }
                if outcome.swallow {
                    return 1;
                }
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let message = wparam as u32;
        let event = match message {
            WM_MBUTTONDOWN => Some((MOUSE_MIDDLE, true)),
            WM_MBUTTONUP => Some((MOUSE_MIDDLE, false)),
            WM_XBUTTONDOWN | WM_XBUTTONUP => {
                let info = &*(lparam as *const MSLLHOOKSTRUCT);
                let button = (info.mouseData >> 16) & 0xFFFF;
                let key = if button == 2 { MOUSE_X2 } else { MOUSE_X1 };
                Some((key, message == WM_XBUTTONDOWN))
            }
            _ => None,
        };
        if let Some((key, pressed)) = event {
            let info = &*(lparam as *const MSLLHOOKSTRUCT);
            if info.dwExtraInfo != INJECT_MARK {
                if let Some(engine) = crate::engine() {
                    if engine.handle_key(key, pressed).swallow {
                        return 1;
                    }
                }
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

pub fn spawn_listener() {
    std::thread::Builder::new()
        .name("spoken-input-hooks".into())
        .spawn(|| unsafe {
            let Some(engine) = crate::engine() else { return };
            let module = GetModuleHandleW(std::ptr::null());
            let keyboard: HHOOK = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0);
            if keyboard.is_null() {
                engine.set_status(ListenerStatus::Failed("Windows refused the keyboard hook".into()));
                return;
            }
            let mut mouse: HHOOK = std::ptr::null_mut();
            let sync_mouse = |mouse: &mut HHOOK| {
                let wanted = engine.uses_mouse();
                if wanted && mouse.is_null() {
                    *mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0);
                } else if !wanted && !mouse.is_null() {
                    UnhookWindowsHookEx(*mouse);
                    *mouse = std::ptr::null_mut();
                }
            };
            HOOK_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
            sync_mouse(&mut mouse);
            engine.set_status(ListenerStatus::Running);

            let mut msg: MSG = std::mem::zeroed();
            // Low-level hooks are called through this thread's message loop.
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_RECONFIGURE {
                    sync_mouse(&mut mouse);
                }
            }
            UnhookWindowsHookEx(keyboard);
            if !mouse.is_null() {
                UnhookWindowsHookEx(mouse);
            }
            engine.set_status(ListenerStatus::NotStarted);
        })
        .ok();
}

/// The mouse hook is only installed while a binding or a capture needs it.
pub fn bindings_changed() {
    let thread = HOOK_THREAD.load(Ordering::SeqCst);
    if thread != 0 {
        unsafe {
            PostThreadMessageW(thread, WM_RECONFIGURE, 0, 0);
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

struct RegKey(HKEY);

impl RegKey {
    fn open(parent: HKEY, path: &str) -> Option<RegKey> {
        let mut key: HKEY = std::ptr::null_mut();
        let status = unsafe { RegOpenKeyExW(parent, wide(path).as_ptr(), 0, KEY_READ, &mut key) };
        (status == 0).then_some(RegKey(key))
    }

    fn subkeys(&self) -> Vec<String> {
        let mut names = Vec::new();
        for index in 0..4096u32 {
            let mut buffer = [0u16; 512];
            let mut len = buffer.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    buffer.as_mut_ptr(),
                    &mut len,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if status != 0 {
                break;
            }
            names.push(String::from_utf16_lossy(&buffer[..len as usize]));
        }
        names
    }

    fn qword(&self, subkey: &str, value: &str) -> Option<u64> {
        let mut data: u64 = 0;
        let mut size = std::mem::size_of::<u64>() as u32;
        let status = unsafe {
            RegGetValueW(
                self.0,
                wide(subkey).as_ptr(),
                wide(value).as_ptr(),
                RRF_RT_REG_QWORD,
                std::ptr::null_mut(),
                &mut data as *mut u64 as *mut core::ffi::c_void,
                &mut size,
            )
        };
        (status == 0).then_some(data)
    }
}

impl Drop for RegKey {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

/// Windows records, per application, when it last started and stopped using
/// the microphone. A start time with a stop time of zero means "in use now".
fn in_use(key: &RegKey, app: &str) -> bool {
    key.qword(app, "LastUsedTimeStop") == Some(0) && key.qword(app, "LastUsedTimeStart").unwrap_or(0) != 0
}

pub fn mic_users() -> Option<Vec<String>> {
    const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    let store = RegKey::open(HKEY_CURRENT_USER, STORE)?;
    let own = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    let mut users = Vec::new();

    for app in store.subkeys() {
        if app.eq_ignore_ascii_case("NonPackaged") {
            continue;
        }
        if in_use(&store, &app) {
            // Store apps are named like "Publisher.App_hash"; keep the readable part.
            let name = app.split('_').next().unwrap_or(&app);
            users.push(name.rsplit('.').next().unwrap_or(name).to_string());
        }
    }
    if let Some(desktop) = RegKey::open(store.0, "NonPackaged") {
        for app in desktop.subkeys() {
            if !in_use(&desktop, &app) {
                continue;
            }
            // Desktop apps are stored as their full path with '#' for '\'.
            let file = app.rsplit('#').next().unwrap_or(&app).to_string();
            if own.as_deref() == Some(file.to_lowercase().as_str()) {
                continue;
            }
            users.push(file.trim_end_matches(".exe").trim_end_matches(".EXE").to_string());
        }
    }
    users.sort();
    users.dedup();
    Some(users)
}
