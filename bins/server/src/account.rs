//! Accounts: the browser id everything of a reader is kept under, and how a
//! browser that lost it (history cleared, another device) gets back to it: in
//! local mode the server signs its own browsers in, and other devices with its
//! password (see `local`). A session (`session`) proves the account — never the
//! account's id itself, which alone opens nothing.

use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use centra_store::now_ms;

use crate::api::{owner, ApiError, ApiResult, AppState};

// ---------------------------------------------------------------- the API

/// `GET /api/account`: whether signing in is on offer here, and the account
/// this browser's id belongs to, if any.
pub async fn status(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let owner = owner(&headers)?;
    let client = state.pool.get().await?;
    let keys = client.query("SELECT provider, name, since FROM account WHERE owner = $1 ORDER BY since", &[&owner]).await?;
    let account = keys.first();
    let username = if account.is_some() { crate::username::ensure(&client, &owner).await? } else { None };
    // The way this browser signed in, which the status page and admin checks read.
    let via: Option<String> = match session_hash(&headers) {
        Some(key) => client.query_opt("SELECT provider FROM account_session WHERE token_hash = $1", &[&key]).await?.map(|r| r.get(0)),
        None => None,
    };
    let admin = crate::presence::is_admin(&state);
    Ok(Json(json!({
        // Local mode: the server's own account, and whether other devices need its password.
        "local": state.local.as_ref().map(|l| json!({ "password": l.has_password() })),
        // Every exchange of the order system is the admin's alone for now; the page offers the others Bitget alone.
        "trader": account.is_some() && admin,
        // Whose trading keys this browser may open: the account's, never the
        // browser's own id (which alone opens its drawings), one-way.
        "holder": account.map(|_| trade_holder(&owner)),
        "account": account.map(|r| json!({
            "name": r.get::<_, Option<String>>(1),
            "since": r.get::<_, i64>(2),
            "devices": state.sessions.count(&owner),
            "username": username,
            "via": via,
            "keys": keys.iter().map(|k| json!({ "provider": k.get::<_, String>(0), "name": k.get::<_, Option<String>>(1), "since": k.get::<_, i64>(2) })).collect::<Vec<_>>(),
        })),
    })))
}

/// The name a browser's trading keys are kept under for an account: the same
/// on every sign-in to it, and of no use to open anything else.
fn trade_holder(owner: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(format!("20c trade holder\0{owner}").as_bytes());
    hash[..16].iter().map(|b| format!("{b:02x}")).collect()
}

/// `GET /api/account/trade-key`: the signed-in account's key for the trading
/// keys its browsers keep (made the first time), and the name they are kept
/// under. A session only: a browser's own id, or no sign-in, gets nothing.
/// The trading keys never come here, so this key alone opens none of them.
pub async fn trade_key(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    use base64::Engine;
    let owner = owner(&headers)?;
    if session_hash(&headers).is_none() {
        return Err(ApiError(axum::http::StatusCode::FORBIDDEN, "sign in first".into()));
    }
    let client = state.pool.get().await?;
    if client.query_opt("SELECT 1 FROM account WHERE owner = $1 LIMIT 1", &[&owner]).await?.is_none() {
        return Err(ApiError(axum::http::StatusCode::FORBIDDEN, "sign in first".into()));
    }
    let mut fresh = [0u8; 32];
    getrandom::fill(&mut fresh).map_err(|e| ApiError(axum::http::StatusCode::SERVICE_UNAVAILABLE, format!("no randomness: {e}")))?;
    // Made once: two browsers asking at the same moment get the same key.
    client
        .execute("INSERT INTO trade_key (owner, secret, created_at) VALUES ($1, $2, $3) ON CONFLICT (owner) DO NOTHING", &[&owner, &fresh.as_slice(), &now_ms()])
        .await?;
    fresh.fill(0);
    let secret: Vec<u8> = client.query_one("SELECT secret FROM trade_key WHERE owner = $1", &[&owner]).await?.get(0);
    let body = Json(json!({ "holder": trade_holder(&owner), "key": base64::engine::general_purpose::STANDARD.encode(&secret) }));
    Ok(([(axum::http::header::CACHE_CONTROL, "no-store")], body).into_response())
}

/// `DELETE /api/account/session`: this browser signs out; the account and
/// every other browser signed in to it stay as they are.
pub async fn sign_out(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    let token = headers.get(crate::session::SESSION_HEADER).and_then(|v| v.to_str().ok()).ok_or_else(|| ApiError::bad_request("this browser is not signed in"))?;
    state.sessions.close(token).await.map_err(|e| {
        tracing::error!(error = %e, "closing a session");
        ApiError(axum::http::StatusCode::SERVICE_UNAVAILABLE, "could not sign out — try again".into())
    })?;
    Ok(crate::session::signed_out_here(state.local.is_none(), axum::http::StatusCode::NO_CONTENT))
}

/// `POST /api/account/session`: a browser that kept its token in the page
/// moves it into the httpOnly cookie, once; the page then keeps only the mark.
pub async fn adopt(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    let token = headers.get(crate::session::SESSION_HEADER).and_then(|v| v.to_str().ok()).ok_or_else(|| ApiError::bad_request("this browser is not signed in"))?;
    // The middleware let it through only as a live session.
    Ok(crate::session::hand_over(token, state.local.is_none(), json!({})))
}

/// `DELETE /api/account/sessions`: every browser signed in to the account,
/// this one too, is signed out — for a phone lost or a session seen.
pub async fn sign_out_everywhere(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    let owner = owner(&headers)?;
    if headers.get(crate::session::SESSION_HEADER).is_none() {
        return Err(ApiError::bad_request("this browser is not signed in"));
    }
    let n = state.sessions.close_all(&owner).await.map_err(|e| {
        tracing::error!(error = %e, "closing sessions");
        ApiError(axum::http::StatusCode::SERVICE_UNAVAILABLE, "could not sign out — try again".into())
    })?;
    tracing::info!(owner = crate::api::short_owner(&owner), sessions = n, "signed out everywhere");
    Ok(crate::session::signed_out_here(state.local.is_none(), Json(json!({ "signedOut": n }))))
}

/// The hash of the session this request came with, if it came with one that is live.
pub fn session_hash(headers: &HeaderMap) -> Option<String> {
    let token = headers.get(crate::session::SESSION_HEADER)?.to_str().ok()?;
    Some(crate::session::hash(token))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trade_holder_is_the_same_for_one_account_and_gives_nothing_of_it_away() {
        let a = trade_holder("0123456789abcdef0123456789abcdef");
        assert_eq!(a, trade_holder("0123456789abcdef0123456789abcdef"));
        assert_ne!(a, trade_holder("0123456789abcdef0123456789abcdee"));
        assert_eq!(a.len(), 32);
        assert!(!a.contains("0123456789abcdef"));
    }
}