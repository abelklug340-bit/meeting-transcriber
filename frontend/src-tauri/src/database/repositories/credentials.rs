//! SQLite stores opaque references only. Create a new credential before a
//! database commit, then retire the previous credential after that commit.
use crate::summary::CustomOpenAIConfig;
use sqlx::{AssertSqlSafe, SqliteConnection, SqlitePool};
use uuid::Uuid;

const REF: &str = "spoken-vault:";
const NOTES: &[(&str, &str)] = &[
    ("openai", "openaiApiKey"),
    ("claude", "anthropicApiKey"),
    ("ollama", "ollamaApiKey"),
    ("groq", "groqApiKey"),
    ("openrouter", "openRouterApiKey"),
];
const SPEECH: &[(&str, &str)] = &[
    ("localWhisper", "whisperApiKey"),
    ("deepgram", "deepgramApiKey"),
    ("elevenLabs", "elevenLabsApiKey"),
    ("groq", "groqApiKey"),
    ("openai", "openaiApiKey"),
];

fn problem(e: impl std::fmt::Display) -> sqlx::Error {
    sqlx::Error::Protocol(format!("Credential storage: {e}"))
}

fn table(speech: bool) -> &'static str {
    if speech {
        "transcript_settings"
    } else {
        "settings"
    }
}
fn column(speech: bool, provider: &str) -> sqlx::Result<Option<&'static str>> {
    if (speech && provider == "parakeet") || (!speech && provider == "builtin-ai") {
        return Ok(None);
    }
    (if speech { SPEECH } else { NOTES })
        .iter()
        .find(|(name, _)| *name == provider)
        .map(|(_, col)| Some(*col))
        .ok_or_else(|| problem("unknown provider"))
}

fn is_ref(value: &str) -> bool {
    value
        .strip_prefix(REF)
        .is_some_and(|s| Uuid::parse_str(s).is_ok())
}

fn entry(reference: &str) -> sqlx::Result<keyring::Entry> {
    keyring::Entry::new("com.spoken.desktop", reference).map_err(problem)
}

fn resolve(value: Option<String>) -> sqlx::Result<Option<String>> {
    match value.filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(reference) if is_ref(&reference) => {
            entry(&reference)?.get_password().map(Some).map_err(problem)
        }
        Some(_) => Err(problem(
            "Unlock the system credential store and reopen SpOken to migrate the saved key",
        )),
    }
}

fn prepare(key: Option<&str>) -> sqlx::Result<Option<String>> {
    let Some(key) = key.filter(|k| !k.is_empty()) else {
        return Ok(None);
    };
    let reference = format!("{REF}{}", Uuid::new_v4());
    entry(&reference)?.set_password(key).map_err(problem)?;
    Ok(Some(reference))
}

fn retire(value: Option<&str>) {
    if let Some(reference) = value.filter(|v| is_ref(v)) {
        if let Err(e) = entry(reference).and_then(|e| e.delete_credential().map_err(problem)) {
            log::warn!("Could not retire an unused credential: {e}");
        }
    }
}

// All SQL identifiers originate exclusively in the two tables above.
async fn stored(
    db: &mut SqliteConnection,
    speech: bool,
    col: &'static str,
) -> sqlx::Result<Option<String>> {
    let sql = format!("SELECT {col} FROM {} WHERE id='1'", table(speech));
    Ok(sqlx::query_scalar::<_, Option<String>>(AssertSqlSafe(sql))
        .fetch_optional(db)
        .await?
        .flatten())
}

pub async fn get(pool: &SqlitePool, speech: bool, provider: &str) -> sqlx::Result<Option<String>> {
    let Some(col) = column(speech, provider)? else {
        return Ok(None);
    };
    resolve(stored(&mut *pool.acquire().await?, speech, col).await?)
}

pub async fn set(
    pool: &SqlitePool,
    speech: bool,
    provider: &str,
    key: Option<&str>,
) -> sqlx::Result<()> {
    let Some(col) = column(speech, provider)? else {
        return Ok(());
    };
    write(pool, speech, col, key, false).await
}

async fn write(
    pool: &SqlitePool,
    speech: bool,
    col: &'static str,
    key: Option<&str>,
    migrate: bool,
) -> sqlx::Result<()> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let old = stored(&mut tx, speech, col).await?;
    if migrate && old.as_deref().is_none_or(|v| v.is_empty() || is_ref(v)) {
        return Ok(());
    }
    if migrate {
        sqlx::query("PRAGMA secure_delete=ON")
            .execute(&mut *tx)
            .await?;
    }
    let new = prepare(if migrate { old.as_deref() } else { key })?;
    let sql = if speech {
        format!("INSERT INTO transcript_settings (id,provider,model,{col}) VALUES ('1','parakeet',?,?) ON CONFLICT(id) DO UPDATE SET {col}=excluded.{col}")
    } else {
        format!("INSERT INTO settings (id,provider,model,whisperModel,{col}) VALUES ('1','openai',?,'large-v3',?) ON CONFLICT(id) DO UPDATE SET {col}=excluded.{col}")
    };
    let model = if speech {
        crate::config::DEFAULT_PARAKEET_MODEL
    } else {
        "gpt-4o-2024-11-20"
    };
    if let Err(e) = sqlx::query(AssertSqlSafe(sql))
        .bind(model)
        .bind(&new)
        .execute(&mut *tx)
        .await
    {
        retire(new.as_deref());
        return Err(e);
    }
    // If the commit result is uncertain keep both credentials recoverable.
    tx.commit().await?;
    retire(old.as_deref());
    Ok(())
}

async fn custom(db: &mut SqliteConnection) -> sqlx::Result<Option<CustomOpenAIConfig>> {
    let json: Option<String> = sqlx::query_scalar::<_, Option<String>>(
        "SELECT customOpenAIConfig FROM settings WHERE id='1'",
    )
    .fetch_optional(db)
    .await?
    .flatten();
    json.map(|v| serde_json::from_str(&v).map_err(problem))
        .transpose()
}

pub async fn get_custom(pool: &SqlitePool) -> sqlx::Result<Option<CustomOpenAIConfig>> {
    let mut config = custom(&mut *pool.acquire().await?).await?;
    if let Some(c) = config.as_mut() {
        c.api_key = resolve(c.api_key.take())?;
    }
    Ok(config)
}

pub async fn set_custom(pool: &SqlitePool, config: Option<CustomOpenAIConfig>) -> sqlx::Result<()> {
    write_custom(pool, config, false).await
}

async fn write_custom(
    pool: &SqlitePool,
    config: Option<CustomOpenAIConfig>,
    migrate: bool,
) -> sqlx::Result<()> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let old = custom(&mut tx).await?;
    let old_key = old.as_ref().and_then(|c| c.api_key.clone());
    if migrate && old_key.as_deref().is_none_or(|v| v.is_empty() || is_ref(v)) {
        return Ok(());
    }
    if migrate {
        sqlx::query("PRAGMA secure_delete=ON")
            .execute(&mut *tx)
            .await?;
    }
    let mut config = if migrate { old } else { config };
    let new = prepare(config.as_ref().and_then(|c| c.api_key.as_deref()))?;
    let result = if let Some(c) = config.as_mut() {
        c.api_key = new.clone();
        let json = serde_json::to_string(c).map_err(problem)?;
        sqlx::query("INSERT INTO settings (id,provider,model,whisperModel,customOpenAIConfig) VALUES ('1','custom-openai',?,'large-v3',?) ON CONFLICT(id) DO UPDATE SET customOpenAIConfig=excluded.customOpenAIConfig")
            .bind(&c.model).bind(json).execute(&mut *tx).await
    } else {
        sqlx::query("UPDATE settings SET customOpenAIConfig=NULL WHERE id='1'")
            .execute(&mut *tx)
            .await
    };
    if let Err(e) = result {
        retire(new.as_deref());
        return Err(e);
    }
    tx.commit().await?;
    retire(old_key.as_deref());
    Ok(())
}

pub async fn migrate(pool: &SqlitePool) -> sqlx::Result<()> {
    for (speech, columns) in [(false, NOTES), (true, SPEECH)] {
        for (_, col) in columns {
            write(pool, speech, col, None, true).await?;
        }
    }
    // Some imported Meetily databases carry this retired provider column.
    write(pool, false, "geminiApiKey", None, true).await?;
    write_custom(pool, None, true).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run with a disposable unlocked vault to exercise the platform provider.
    #[tokio::test]
    #[ignore = "requires an unlocked test credential store"]
    async fn migrates_replaces_and_deletes_a_legacy_key() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO settings (id,provider,model,whisperModel,openaiApiKey) VALUES ('1','openai','test','test','synthetic-one') ON CONFLICT(id) DO UPDATE SET openaiApiKey='synthetic-one'")
            .execute(&pool).await.unwrap();
        sqlx::query("UPDATE settings SET geminiApiKey='synthetic-legacy' WHERE id='1'")
            .execute(&pool)
            .await
            .unwrap();
        migrate(&pool).await.unwrap();
        migrate(&pool).await.unwrap();
        let reference = stored(&mut *pool.acquire().await.unwrap(), false, "openaiApiKey")
            .await
            .unwrap()
            .unwrap();
        assert!(is_ref(&reference));
        let legacy = stored(&mut *pool.acquire().await.unwrap(), false, "geminiApiKey")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            resolve(Some(legacy.clone())).unwrap().as_deref(),
            Some("synthetic-legacy")
        );
        retire(Some(&legacy));
        assert_eq!(
            get(&pool, false, "openai").await.unwrap().as_deref(),
            Some("synthetic-one")
        );
        set(&pool, false, "openai", Some("synthetic-two"))
            .await
            .unwrap();
        assert!(matches!(
            entry(&reference).unwrap().get_password(),
            Err(keyring::Error::NoEntry)
        ));
        assert_eq!(
            get(&pool, false, "openai").await.unwrap().as_deref(),
            Some("synthetic-two")
        );
        set(&pool, false, "openai", None).await.unwrap();
        assert_eq!(get(&pool, false, "openai").await.unwrap(), None);
    }
}
