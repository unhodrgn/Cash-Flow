use oauth2::{
    AuthType, AuthUrl, AuthorizationCode, ClientId, ClientSecret, CsrfToken, EndpointNotSet,
    EndpointSet, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope, TokenResponse, TokenUrl,
    basic::BasicClient,
};
use serde_json::Value;

use crate::config::ProviderConfig;

/// A user as the provider reports it.
#[derive(Debug, PartialEq)]
pub struct Identity {
    pub provider_user_id: String,
    /// Only when the provider says it is verified.
    pub email: Option<String>,
    /// Ready for `users.display_name`: trimmed, at most 50 characters, never empty.
    pub name: String,
}

type Client = BasicClient<EndpointSet, EndpointNotSet, EndpointNotSet, EndpointNotSet, EndpointSet>;

fn client(p: &ProviderConfig, redirect_uri: &str) -> Client {
    let client = BasicClient::new(ClientId::new(p.client_id.clone()))
        .set_auth_uri(AuthUrl::new(p.auth_url.clone()).expect("provider URLs are constants"))
        .set_token_uri(TokenUrl::new(p.token_url.clone()).expect("provider URLs are constants"))
        .set_redirect_uri(
            RedirectUrl::new(redirect_uri.into()).expect("APP_FRONTEND_ORIGIN is validated"),
        )
        // Kakao requires the credentials in the body; Google accepts them there.
        .set_auth_type(AuthType::RequestBody);
    if p.client_secret.is_empty() {
        client
    } else {
        client.set_client_secret(ClientSecret::new(p.client_secret.clone()))
    }
}

/// (URL to send the browser to, `state`, PKCE verifier).
pub fn authorize(
    provider: &str,
    p: &ProviderConfig,
    redirect_uri: &str,
) -> (String, String, String) {
    let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
    // Kakao separates scopes with commas; Google (RFC 6749) with spaces.
    let separator = if provider == "kakao" { "," } else { " " };
    let (url, state) = client(p, redirect_uri)
        .authorize_url(CsrfToken::new_random)
        .add_scope(Scope::new(p.scopes.join(separator)))
        .set_pkce_challenge(challenge)
        .url();
    (url.into(), state.into_secret(), verifier.into_secret())
}

/// Trades the code for a token and reads the user; `None` if any provider call fails.
pub async fn identity(
    http: &reqwest::Client,
    provider: &str,
    p: &ProviderConfig,
    redirect_uri: &str,
    code: String,
    verifier: String,
) -> Option<Identity> {
    let token = client(p, redirect_uri)
        .exchange_code(AuthorizationCode::new(code))
        .set_pkce_verifier(PkceCodeVerifier::new(verifier))
        .request_async(http)
        .await
        .inspect_err(|_| tracing::warn!(provider, "oauth code exchange failed"))
        .ok()?;
    let user: Value = async {
        http.get(&p.userinfo_url)
            .bearer_auth(token.access_token().secret())
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
    }
    .await
    .inspect_err(|_| tracing::warn!(provider, "oauth userinfo failed"))
    .ok()?;
    parse(provider, &user)
}

fn parse(provider: &str, user: &Value) -> Option<Identity> {
    let (id, email, verified, name) = if provider == "kakao" {
        let account = &user["kakao_account"];
        (
            user["id"].as_number()?.to_string(),
            &account["email"],
            &account["is_email_verified"],
            &account["profile"]["nickname"],
        )
    } else {
        (
            user["sub"].as_str()?.to_string(),
            &user["email"],
            &user["email_verified"],
            &user["name"],
        )
    };
    let name: String = name
        .as_str()
        .unwrap_or("")
        .trim()
        .chars()
        .take(50)
        .collect();
    Some(Identity {
        provider_user_id: Some(id).filter(|id| !id.is_empty())?,
        email: email
            .as_str()
            .filter(|_| verified.as_bool() == Some(true))
            .map(str::to_string),
        name: if name.is_empty() { "User".into() } else { name },
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_google_and_kakao_users() {
        let google =
            json!({"sub": "g1", "email": "a@x.com", "email_verified": true, "name": " Ann "});
        assert_eq!(
            parse("google", &google),
            Some(Identity {
                provider_user_id: "g1".into(),
                email: Some("a@x.com".into()),
                name: "Ann".into()
            })
        );
        let unverified = json!({"sub": "g1", "email": "a@x.com", "email_verified": false});
        let parsed = parse("google", &unverified).unwrap();
        assert_eq!((parsed.email, parsed.name.as_str()), (None, "User"));
        assert_eq!(parse("google", &json!({"sub": ""})), None);

        let long = "가".repeat(60);
        let kakao = json!({"id": 123, "kakao_account": {
            "email": "k@x.com", "is_email_verified": true, "profile": {"nickname": long}}});
        let parsed = parse("kakao", &kakao).unwrap();
        assert_eq!(parsed.provider_user_id, "123");
        assert_eq!(parsed.email.as_deref(), Some("k@x.com"));
        assert_eq!(parsed.name.chars().count(), 50);
        assert_eq!(parse("kakao", &json!({"id": "123"})), None);
    }
}
