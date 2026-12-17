//! Systems without a listener (Linux builds are for development only).

use crate::combo::Key;
use crate::ListenerStatus;

pub fn spawn_listener() {
    if let Some(e) = crate::engine() {
        e.set_status(ListenerStatus::Unsupported);
    }
}
pub fn bindings_changed() {}
pub fn is_modifier(_key: Key) -> bool {
    false
}
pub fn name_order(_key: Key) -> u8 {
    0
}
pub fn key_presets() -> Vec<Vec<Key>> {
    Vec::new()
}
pub fn is_typing_key(_key: Key) -> bool {
    false
}
pub fn os_is_down(_key: Key) -> bool {
    true
}
pub fn key_name(key: Key) -> String {
    format!("Key {key}")
}
pub fn reserved_reason(_keys: &[Key]) -> Option<&'static str> {
    None
}
pub fn combo_warning(_keys: &[Key]) -> Option<&'static str> {
    None
}
pub fn raise_audio_thread() -> bool {
    false
}
pub fn insert_text(_: &str) -> Result<(), String> { Err("Text insertion requires Windows or macOS".into()) }

pub fn send_paste() -> Result<(), String> {
    Err("Pasting is not supported on this system".into())
}
pub fn input_permission_granted() -> bool {
    true
}
pub fn mic_users() -> Option<Vec<String>> {
    None
}
