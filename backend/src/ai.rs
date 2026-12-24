//! Minimal OpenAI-compatible Chat Completions client (decisions 0010 & 0011).
//! Supports text parsing (Step 8.2) and multimodal receipt OCR (Step 8.3).
//! Never logs user input, images, prompts, response bodies, or API keys.

use std::time::Duration;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::config::AiConfig;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
const VISION_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiError {
    Timeout,
    Transport,
    ProviderStatus(u16),
    InvalidOutput,
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    temperature: u8,
    response_format: ResponseFormat,
    messages: [Message<'a>; 2],
}

#[derive(Serialize)]
struct ResponseFormat {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Serialize)]
struct Message<'a> {
    role: &'static str,
    content: Content<'a>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Content<'a> {
    Text(&'a str),
    Parts([VisionPart<'a>; 2]),
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum VisionPart<'a> {
    Text { text: &'a str },
    ImageUrl { image_url: ImageUrl<'a> },
}

#[derive(Serialize)]
struct ImageUrl<'a> {
    url: &'a str,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: ChoiceMessage,
}

#[derive(Deserialize)]
struct ChoiceMessage {
    content: Option<String>,
}

fn strip_code_fence(raw: &str) -> &str {
    let trimmed = raw.trim();
    let Some(rest) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    // Drop optional language tag on the opening fence line (e.g. `json`).
    let body = match rest.find('\n') {
        Some(idx) => &rest[idx + 1..],
        None => return trimmed,
    };
    body.strip_suffix("```").map_or(trimmed, str::trim)
}

async fn send_chat_json<T: DeserializeOwned, B: Serialize>(
    http: &reqwest::Client,
    cfg: &AiConfig,
    timeout: Duration,
    body: &B,
) -> Result<T, AiError> {
    let res = http
        .post(&cfg.api_url)
        .bearer_auth(&cfg.api_key)
        .timeout(timeout)
        .json(body)
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                AiError::Timeout
            } else {
                AiError::Transport
            }
        })?;

    if !res.status().is_success() {
        return Err(AiError::ProviderStatus(res.status().as_u16()));
    }

    let parsed: ChatResponse = res.json().await.map_err(|e| {
        if e.is_timeout() {
            AiError::Timeout
        } else {
            AiError::InvalidOutput
        }
    })?;

    let content = parsed
        .choices
        .into_iter()
        .next()
        .and_then(|c| c.message.content)
        .ok_or(AiError::InvalidOutput)?;
    let cleaned = strip_code_fence(&content);
    serde_json::from_str(cleaned).map_err(|_| AiError::InvalidOutput)
}

/// Calls an OpenAI-compatible `/chat/completions` endpoint expecting a JSON object response.
pub async fn chat_json<T: DeserializeOwned>(
    http: &reqwest::Client,
    cfg: &AiConfig,
    system: &str,
    user: &str,
) -> Result<T, AiError> {
    let body = ChatRequest {
        model: &cfg.model,
        temperature: 0,
        response_format: ResponseFormat {
            kind: "json_object",
        },
        messages: [
            Message {
                role: "system",
                content: Content::Text(system),
            },
            Message {
                role: "user",
                content: Content::Text(user),
            },
        ],
    };
    send_chat_json(http, cfg, REQUEST_TIMEOUT, &body).await
}

/// Calls an OpenAI-compatible multimodal `/chat/completions` endpoint with a receipt image data URI.
pub async fn chat_vision_json<T: DeserializeOwned>(
    http: &reqwest::Client,
    cfg: &AiConfig,
    system: &str,
    user_text: &str,
    image_data_uri: &str,
) -> Result<T, AiError> {
    let body = ChatRequest {
        model: &cfg.model,
        temperature: 0,
        response_format: ResponseFormat {
            kind: "json_object",
        },
        messages: [
            Message {
                role: "system",
                content: Content::Text(system),
            },
            Message {
                role: "user",
                content: Content::Parts([
                    VisionPart::Text { text: user_text },
                    VisionPart::ImageUrl {
                        image_url: ImageUrl {
                            url: image_data_uri,
                        },
                    },
                ]),
            },
        ],
    };
    send_chat_json(http, cfg, VISION_TIMEOUT, &body).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_code_fence_handles_plain_and_fenced_json() {
        assert_eq!(strip_code_fence(r#"{"a":1}"#), r#"{"a":1}"#);
        assert_eq!(strip_code_fence("```json\n{\"a\":1}\n```"), r#"{"a":1}"#);
        assert_eq!(strip_code_fence("```\n{\"a\":1}\n```"), r#"{"a":1}"#);
        assert_eq!(
            strip_code_fence("  ```json\n  {\"a\":1}\n  ```  "),
            r#"{"a":1}"#
        );
    }
}
