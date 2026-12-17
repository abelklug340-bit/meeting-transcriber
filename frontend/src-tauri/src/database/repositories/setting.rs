use crate::database::models::{Setting, TranscriptSetting};
use crate::summary::CustomOpenAIConfig;
use sqlx::SqlitePool;

#[derive(serde::Deserialize, Debug)]
pub struct SaveModelConfigRequest {
    pub provider: String,
    pub model: String,
    #[serde(rename = "whisperModel")]
    pub whisper_model: String,
    #[serde(rename = "apiKey")]
    pub api_key: Option<String>,
    #[serde(rename = "ollamaEndpoint")]
    pub ollama_endpoint: Option<String>,
}

#[derive(serde::Deserialize, Debug)]
pub struct SaveTranscriptConfigRequest {
    pub provider: String,
    pub model: String,
    #[serde(rename = "apiKey")]
    pub api_key: Option<String>,
}

pub struct SettingsRepository;

// Transcript providers: localWhisper, deepgram, elevenLabs, groq, openai
// Summary providers: openai, claude, ollama, groq, added openrouter
// NOTE: Handle data exclusion in the higher layer as this is database abstraction layer(using SELECT *)

impl SettingsRepository {
    pub async fn get_model_config(
        pool: &SqlitePool,
    ) -> std::result::Result<Option<Setting>, sqlx::Error> {
        let setting = sqlx::query_as::<_, Setting>("SELECT * FROM settings LIMIT 1")
            .fetch_optional(pool)
            .await?;
        Ok(setting)
    }

    pub async fn save_model_config(
        pool: &SqlitePool,
        provider: &str,
        model: &str,
        whisper_model: &str,
        ollama_endpoint: Option<&str>,
    ) -> std::result::Result<(), sqlx::Error> {
        // Using id '1' for backward compatibility
        sqlx::query(
            r#"
            INSERT INTO settings (id, provider, model, whisperModel, ollamaEndpoint)
            VALUES ('1', $1, $2, $3, $4)
            ON CONFLICT(id) DO UPDATE SET
                provider = excluded.provider,
                model = excluded.model,
                whisperModel = excluded.whisperModel,
                ollamaEndpoint = excluded.ollamaEndpoint
            "#,
        )
        .bind(provider)
        .bind(model)
        .bind(whisper_model)
        .bind(ollama_endpoint)
        .execute(pool)
        .await?;

        Ok(())
    }

    pub async fn save_api_key(pool: &SqlitePool, provider: &str, api_key: &str) -> sqlx::Result<()> {
        super::credentials::set(pool, false, provider, Some(api_key)).await
    }

    pub async fn get_api_key(pool: &SqlitePool, provider: &str) -> sqlx::Result<Option<String>> {
        if provider == "custom-openai" {
            return Ok(Self::get_custom_openai_config(pool).await?.and_then(|c| c.api_key));
        }
        super::credentials::get(pool, false, provider).await
    }

    pub async fn get_transcript_config(
        pool: &SqlitePool,
    ) -> std::result::Result<Option<TranscriptSetting>, sqlx::Error> {
        let setting =
            sqlx::query_as::<_, TranscriptSetting>("SELECT * FROM transcript_settings LIMIT 1")
                .fetch_optional(pool)
                .await?;
        Ok(setting)

    }

    pub async fn save_transcript_config(
        pool: &SqlitePool,
        provider: &str,
        model: &str,
    ) -> std::result::Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            INSERT INTO transcript_settings (id, provider, model)
            VALUES ('1', $1, $2)
            ON CONFLICT(id) DO UPDATE SET
                provider = excluded.provider,
                model = excluded.model
            "#,
        )
        .bind(provider)
        .bind(model)
        .execute(pool)
        .await?;

        Ok(())
    }

    pub async fn save_transcript_api_key(pool: &SqlitePool, provider: &str, key: &str) -> sqlx::Result<()> {
        super::credentials::set(pool, true, provider, Some(key)).await
    }

    pub async fn get_transcript_api_key(pool: &SqlitePool, provider: &str) -> sqlx::Result<Option<String>> {
        super::credentials::get(pool, true, provider).await
    }

    pub async fn delete_api_key(pool: &SqlitePool, provider: &str) -> sqlx::Result<()> {
        if provider == "custom-openai" { return super::credentials::set_custom(pool, None).await; }
        super::credentials::set(pool, false, provider, None).await
    }

    pub async fn get_custom_openai_config(pool: &SqlitePool) -> sqlx::Result<Option<CustomOpenAIConfig>> {
        super::credentials::get_custom(pool).await
    }

    pub async fn save_custom_openai_config(pool: &SqlitePool, config: &CustomOpenAIConfig) -> sqlx::Result<()> {
        super::credentials::set_custom(pool, Some(config.clone())).await
    }
}
