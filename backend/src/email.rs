//! Transactional email delivery via Resend HTTP API (decision 0014).
//! Never logs recipient emails, tokens, message bodies, or provider responses.

use std::time::Duration;

use serde::Serialize;

use crate::{config::EmailConfig, domain::email::EmailMessage};

const SEND_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub struct EmailError;

#[derive(Serialize)]
struct ResendRequest<'a> {
    from: &'a str,
    to: [&'a str; 1],
    subject: &'a str,
    text: &'a str,
    html: &'a str,
}

pub async fn send_email(
    http: &reqwest::Client,
    cfg: &EmailConfig,
    to: &str,
    msg: &EmailMessage,
) -> Result<(), EmailError> {
    let body = ResendRequest {
        from: &cfg.from,
        to: [to],
        subject: &msg.subject,
        text: &msg.text,
        html: &msg.html,
    };
    let resp = http
        .post(&cfg.api_url)
        .bearer_auth(&cfg.api_key)
        .timeout(SEND_TIMEOUT)
        .json(&body)
        .send()
        .await
        .map_err(|e| {
            tracing::warn!(
                timeout = e.is_timeout(),
                connect = e.is_connect(),
                "email send failed"
            );
            EmailError
        })?;
    if !resp.status().is_success() {
        tracing::warn!(
            status = resp.status().as_u16(),
            "email provider returned error"
        );
        return Err(EmailError);
    }
    Ok(())
}
