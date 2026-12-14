use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{Runtime, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogResult};
use tauri_plugin_store::StoreExt;

const NOTICE: &str = "Quick heads-up: I'm recording this call so I can take accurate notes. Let me know if you'd rather I didn't.";
const APPROVE: &str = "Everyone agrees, start recording";
const COPY: &str = "Copy notice";
const DECLINED: &str = "RECORDING_CONSENT_DECLINED";
const TTL: Duration = Duration::from_secs(60);
static DIALOG: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static APPROVAL: Mutex<Option<Approval>> = Mutex::new(None);

struct Approval {
    token: String,
    name: String,
    at: Instant,
}

fn take(
    pending: &mut Option<Approval>,
    token: &str,
    name: &str,
    now: Instant,
) -> Result<(), String> {
    if !pending
        .as_ref()
        .is_some_and(|p| p.token == token && p.name == name && now.duration_since(p.at) <= TTL)
    {
        return Err(DECLINED.into());
    }
    *pending = None;
    Ok(())
}

pub fn consume(window: &str, token: &str, name: Option<&str>) -> Result<(), String> {
    if window != "main" {
        return Err(DECLINED.into());
    }
    take(
        &mut *APPROVAL.lock().map_err(|_| DECLINED)?,
        token,
        name.unwrap_or("Untitled recording"),
        Instant::now(),
    )
}

/// Only the native confirmation button can issue an approval. Other app windows
/// cannot issue or consume one. The webview never attests on the user's behalf.
#[tauri::command]
pub async fn confirm_recording_consent<R: Runtime>(
    window: WebviewWindow<R>,
    meeting_name: String,
) -> Result<String, String> {
    if window.label() != "main" {
        return Err(DECLINED.into());
    }
    let _dialog = DIALOG.try_lock().map_err(|_| DECLINED)?;
    *APPROVAL.lock().map_err(|_| DECLINED)? = None;
    let mut message = format!(
        "Has everyone on the call agreed to be recorded? Tell them first and confirm only after they agree.\n\n{NOTICE}"
    );
    loop {
        let (tx, rx) = tokio::sync::oneshot::channel();
        window
            .dialog()
            .message(&message)
            .title("Before you record")
            .parent(&window)
            .buttons(MessageDialogButtons::YesNoCancelCustom(
                APPROVE.into(),
                COPY.into(),
                "Cancel".into(),
            ))
            .show_with_result(move |result| {
                let _ = tx.send(result);
            });
        match rx.await.map_err(|_| DECLINED)? {
            MessageDialogResult::Yes => break,
            MessageDialogResult::Custom(label) if label == APPROVE => break,
            MessageDialogResult::Custom(label) if label == COPY => {
                message = match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(NOTICE)) {
                    Ok(()) => format!("Notice copied. Paste it in the meeting chat and confirm after everyone agrees.\n\n{NOTICE}"),
                    Err(_) => format!("Clipboard unavailable. Read this notice aloud and confirm after everyone agrees.\n\n{NOTICE}"),
                };
            }
            _ => return Err(DECLINED.into()),
        }
    }
    let store = window
        .store("recording-consent-log.json")
        .map_err(|e| e.to_string())?;
    let mut entries = match store.get("entries") {
        None => Vec::new(),
        Some(serde_json::Value::Array(entries)) => entries,
        Some(_) => return Err("Could not read the existing consent log".into()),
    };
    entries.push(serde_json::json!({"meetingName":meeting_name, "confirmedAt":chrono::Utc::now().to_rfc3339(), "notice":NOTICE}));
    entries.drain(..entries.len().saturating_sub(5000));
    store.set("entries", serde_json::Value::Array(entries));
    store
        .save()
        .map_err(|e| format!("Could not save recording consent: {e}"))?;
    let token = uuid::Uuid::new_v4().to_string();
    *APPROVAL.lock().map_err(|_| DECLINED)? = Some(Approval {
        token: token.clone(),
        name: meeting_name,
        at: Instant::now(),
    });
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approval_is_bound_to_one_named_start_and_expires() {
        let now = Instant::now();
        let issue = || {
            Some(Approval {
                token: "once".into(),
                name: "A".into(),
                at: now,
            })
        };
        let mut pending = issue();
        assert!(take(&mut pending, "once", "B", now).is_err());
        assert!(take(&mut pending, "wrong", "A", now).is_err());
        assert!(take(&mut pending, "once", "A", now).is_ok());
        assert!(take(&mut pending, "once", "A", now).is_err());
        assert!(take(
            &mut issue(),
            "once",
            "A",
            now + TTL + Duration::from_secs(1)
        )
        .is_err());
    }
}
