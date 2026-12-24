use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};

use crate::{
    ApiError, AppState,
    auth::{
        oauth,
        session::{self, CurrentUser},
        token,
    },
    config::{ProviderConfig, SignupMode},
    db::{
        self, identities, invites,
        users::{self, NewUser},
    },
    error::{ErrorBody, InternalError},
    routes::auth::{LOCALES, Peer, check_signup_ip, user_agent},
};

const COOKIE_ATTRS: &str = "HttpOnly; Secure; SameSite=Lax; Path=/api/v1/auth/oauth";

fn provider<'a>(state: &'a AppState, name: &str) -> Result<&'a ProviderConfig, ApiError> {
    match name {
        "google" => state.config.google.as_ref(),
        "kakao" => state.config.kakao.as_ref(),
        _ => None,
    }
    .ok_or(ApiError::not_found_code("provider_not_configured"))
}

/// Same origin as the frontend (Decision 1): the Vite proxy or Caddy forwards it to the API.
fn redirect_uri(state: &AppState, name: &str) -> String {
    format!(
        "{}/api/v1/auth/oauth/{name}/callback",
        state.config.frontend_origin
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/oauth/{provider}/start",
    params(
        ("provider" = String, Path, description = "`google` or `kakao`"),
        ("mode" = Option<String>, Query, description = "`login` (default) or `link` (needs a session at the callback)"),
        ("invite" = Option<String>, Query, description = "Invite code; needed to sign up a new user"),
        ("locale" = Option<String>, Query, description = "UI language (`vi`, `ko`, `en`, `zh`; else `en`) for a new user; also sets the base currency"),
        ("tz" = Option<String>, Query, description = "IANA time zone for a new user; `UTC` if unknown"),
    ),
    responses(
        (status = 302, description = "Redirect to the provider; sets the `cashflow_oauth` cookie"),
        (status = 404, description = "provider_not_configured", body = ErrorBody),
        InternalError,
    )
)]
pub async fn start(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let p = provider(&state, &name)?;
    let mode = match query.get("mode").map(String::as_str) {
        Some("link") => "link",
        _ => "login",
    };
    // Only a well-formed code goes into the cookie; anything else could not redeem anyway.
    let invite = query
        .get("invite")
        .filter(|c| token::hash(c).is_some())
        .map_or("", String::as_str);
    // A new user's defaults. Checked again at the callback, since the cookie comes back from the browser.
    let locale = query
        .get("locale")
        .map(String::as_str)
        .filter(|l| LOCALES.contains(l))
        .unwrap_or("en");
    // Hex, so the cookie part can hold neither `.` nor `;`.
    let tz = query
        .get("tz")
        .filter(|z| z.chars().count() <= 64 && !z.contains('\0'))
        .map_or(String::new(), |z| token::hex(z.as_bytes()));
    let (url, csrf, verifier) = oauth::authorize(&name, p, &redirect_uri(&state, &name));
    let cookie = format!(
        "cashflow_oauth={csrf}.{verifier}.{mode}.{invite}.{locale}.{tz}; {COOKIE_ATTRS}; Max-Age=600"
    );
    Ok((
        StatusCode::FOUND,
        [(header::LOCATION, url), (header::SET_COOKIE, cookie)],
    )
        .into_response())
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/oauth/{provider}/callback",
    params(
        ("provider" = String, Path, description = "`google` or `kakao`"),
        ("code" = Option<String>, Query, description = "Authorization code from the provider"),
        ("state" = Option<String>, Query, description = "Must equal the state in the `cashflow_oauth` cookie"),
    ),
    responses(
        (status = 302, description = "Redirect to `/`, `/settings?welcome=1`, `/settings?linked=<p>`, \
            `/settings?error=identity_in_use&provider=<p>` or `/login?error=<oauth_failed|invite_required|email_in_use|rate_limited>&provider=<p>`; \
            clears `cashflow_oauth` and sets the session cookie when signed in"),
        (status = 404, description = "provider_not_configured", body = ErrorBody),
        InternalError,
    )
)]
pub async fn callback(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    user: Result<CurrentUser, ApiError>,
    peer: Peer,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let p = provider(&state, &name)?;
    // A browser navigation must not end on JSON: any error (already logged by `ApiError`) is a failed login.
    let (target, token) = finish(&state, &name, p, &query, user.ok(), peer, &headers)
        .await
        .unwrap_or_else(|_| (format!("/login?error=oauth_failed&provider={name}"), None));
    let mut res = (StatusCode::FOUND, [(header::LOCATION, target)]).into_response();
    if let Some(token) = token {
        res.headers_mut()
            .append(header::SET_COOKIE, session::cookie(&token));
    }
    let clear = format!("cashflow_oauth=; {COOKIE_ATTRS}; Max-Age=0");
    res.headers_mut().append(
        header::SET_COOKIE,
        HeaderValue::from_str(&clear).expect("constant cookie"),
    );
    Ok(res)
}

/// (where to send the browser, token of a new session).
async fn finish(
    state: &AppState,
    name: &str,
    p: &ProviderConfig,
    query: &HashMap<String, String>,
    user: Option<CurrentUser>,
    peer: Peer,
    headers: &HeaderMap,
) -> Result<(String, Option<String>), ApiError> {
    let to_login = |error: &str| Ok((format!("/login?error={error}&provider={name}"), None));
    let cookie = session::cookie_value(headers, "cashflow_oauth");
    let Some([csrf, verifier, mode, invite, locale, tz]) = cookie
        .map(|c| c.split('.').collect::<Vec<_>>())
        .and_then(|parts| <[&str; 6]>::try_from(parts).ok())
    else {
        return to_login("oauth_failed");
    };
    let (Some(code), Some(got)) = (query.get("code"), query.get("state")) else {
        return to_login("oauth_failed");
    };
    // Digests, so the comparison time does not depend on where the values differ.
    if csrf.is_empty() || Sha256::digest(csrf) != Sha256::digest(got) {
        return to_login("oauth_failed");
    }
    let redirect_uri = redirect_uri(state, name);
    let Some(id) = oauth::identity(
        &state.http,
        name,
        p,
        &redirect_uri,
        code.clone(),
        verifier.into(),
    )
    .await
    else {
        return to_login("oauth_failed");
    };

    let mut tx = db::app_tx(&state.pool).await?;
    let owner = identities::owner(&mut tx, name, &id.provider_user_id).await?;
    let in_use = Ok((
        format!("/settings?error=identity_in_use&provider={name}"),
        None,
    ));
    if mode == "link" {
        let Some(user) = user else {
            return to_login("oauth_failed");
        };
        match owner {
            Some(Some(owner)) if owner == user.id => {}
            // Linked to another user, live or deleted.
            Some(_) => return in_use,
            None => {
                if let Err(e) = identities::insert(
                    &mut tx,
                    user.id,
                    name,
                    &id.provider_user_id,
                    id.email.as_deref(),
                )
                .await
                {
                    return match e.as_database_error() {
                        Some(d) if d.is_unique_violation() => in_use,
                        _ => Err(e.into()),
                    };
                }
            }
        }
        tx.commit().await?;
        return Ok((format!("/settings?linked={name}"), None));
    }

    match owner {
        Some(Some(user_id)) => {
            let token = session::create(&mut tx, user_id, user_agent(headers)).await?;
            tx.commit().await?;
            return Ok(("/".into(), Some(token)));
        }
        Some(None) => return to_login("oauth_failed"),
        None => {}
    }
    if check_signup_ip(state, headers, peer).is_err() {
        return to_login("rate_limited");
    }
    if state.config.signup_mode == SignupMode::InviteOnly
        && invites::redeem(&mut tx, invite).await?.is_none()
    {
        return to_login("invite_required");
    }
    // Base currency from the language, as in the sign-up form (Decision 6).
    let (locale, base_currency) = match locale {
        "vi" => ("vi", "VND"),
        "ko" => ("ko", "KRW"),
        "zh" => ("zh", "CNY"),
        _ => ("en", "USD"),
    };
    let tz = token::unhex(tz)
        .and_then(|b| String::from_utf8(b).ok())
        .filter(|z| !z.contains('\0'));
    let timezone = match tz {
        Some(z) if users::timezone_exists(&mut tx, &z).await? => z,
        _ => "UTC".into(),
    };
    let new_user = NewUser {
        email: id.email.as_deref(),
        email_verified: id.email.is_some(),
        password_hash: None,
        display_name: &id.name,
        locale,
        base_currency,
        timezone: &timezone,
    };
    let user_id = match users::insert(&mut tx, &new_user).await {
        Ok(user_id) => user_id,
        // Spec §10: never link to an existing account by email. Returning drops the
        // transaction, so the invite is not used up.
        Err(e)
            if e.as_database_error()
                .is_some_and(|d| d.is_unique_violation()) =>
        {
            return to_login("email_in_use");
        }
        Err(e) => return Err(e.into()),
    };
    identities::insert(
        &mut tx,
        user_id,
        name,
        &id.provider_user_id,
        id.email.as_deref(),
    )
    .await?;
    let token = session::create(&mut tx, user_id, user_agent(headers)).await?;
    tx.commit().await?;
    Ok(("/settings?welcome=1".into(), Some(token)))
}
