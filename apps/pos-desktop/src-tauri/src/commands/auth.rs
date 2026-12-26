//! Auth, first-run setup, override PIN, loopback URL, and OS keychain commands.

use tauri::State;
use uuid::Uuid;

use crate::PosApp;

// --- auth commands (Phase 7): the same login / setup / switch /
// logout / override surface as the edge HTTP `/pos/auth/*`
// endpoints, backed by the same `rp_db` functions the HTTP
// handlers call. The frontend (`src/auth.ts`) uses these instead
// of HTTP when it runs inside the Tauri shell, where there is no
// Vite proxy and no HTTP edge to talk to. Login responses use
// the canonical flat `rp_auth_http::LoginResponse` shape, so
// `normalizeSession` parses them exactly like the HTTP ones.

/// Map an auth failure to the same message the HTTP layer
/// returns (see `rp_auth_http::login_error`): a generic 401
/// text for bad credentials, so the boundary cannot probe
/// which emails exist or which accounts are active.
fn auth_err(err: rp_auth::AuthError) -> String {
    use rp_auth::AuthError;
    match err {
        AuthError::InvalidCredentials | AuthError::AccountInactive => {
            "invalid credentials".to_string()
        }
        AuthError::PortalNotLinked => "portal user has no linked customer".to_string(),
        AuthError::PermissionDenied(message) => message,
        AuthError::InvalidSession => "invalid or expired session".to_string(),
        _ => "login failed".to_string(),
    }
}

#[tauri::command]
pub async fn auth_login(
    app: State<'_, PosApp>,
    email: String,
    password: String,
) -> Result<rp_auth_http::LoginResponse, String> {
    let outcome = rp_db::login_with_password(app.edge().pool(), &email, &password, false)
        .await
        .map_err(auth_err)?;
    // Best-effort keychain persistence (post-v1.3.0 roadmap
    // item 3): a keychain failure must never fail a login —
    // the in-memory token still works for the app's lifetime.
    let _ = crate::keychain::store_session_token(&outcome.token);
    Ok(rp_auth_http::LoginResponse::from_outcome(&outcome))
}

#[tauri::command]
pub async fn auth_setup(
    app: State<'_, PosApp>,
    email: String,
    display_name: Option<String>,
    password: String,
) -> Result<rp_auth_http::LoginResponse, String> {
    let outcome = rp_db::setup_first_admin(
        app.edge().pool(),
        app.edge().config().org_id,
        &email,
        display_name.as_deref(),
        &password,
    )
    .await
    .map_err(|err| match err {
        rp_db::SetupError::AlreadySetup => {
            "setup already complete — a user already exists".to_string()
        }
        rp_db::SetupError::InvalidInput(message) => message,
        rp_db::SetupError::Database(_) => "setup failed".to_string(),
    })?;
    // Best-effort keychain persistence — see `auth_login`.
    let _ = crate::keychain::store_session_token(&outcome.token);
    Ok(rp_auth_http::LoginResponse::from_outcome(&outcome))
}

#[tauri::command]
pub async fn auth_setup_status(
    app: State<'_, PosApp>,
) -> Result<rp_auth_http::SetupStatusResponse, String> {
    let count = rp_db::count_users(app.edge().pool())
        .await
        .map_err(|_| "setup status check failed".to_string())?;
    Ok(rp_auth_http::SetupStatusResponse {
        needs_setup: count == 0,
    })
}

#[tauri::command]
pub async fn auth_counter_switch(
    app: State<'_, PosApp>,
    email: String,
    pin: Option<String>,
    badge_token: Option<String>,
) -> Result<rp_auth_http::LoginResponse, String> {
    let pool = app.edge().pool();
    let outcome = if let Some(pin) = pin.as_deref() {
        rp_db::login_with_pin(pool, &email, pin)
            .await
            .map_err(auth_err)?
    } else if let Some(badge) = badge_token.as_deref() {
        rp_db::login_with_badge(pool, &email, badge)
            .await
            .map_err(auth_err)?
    } else {
        return Err("counter-switch needs a pin or a badge_token".to_string());
    };
    // Best-effort keychain persistence — see `auth_login`.
    let _ = crate::keychain::store_session_token(&outcome.token);
    Ok(rp_auth_http::LoginResponse::from_outcome(&outcome))
}

#[tauri::command]
pub async fn auth_logout(
    app: State<'_, PosApp>,
    token: String,
) -> Result<rp_auth_http::LogoutResponse, String> {
    // Best-effort, like the HTTP logout: the frontend clears its
    // local session regardless, so an unknown/expired token is
    // `revoked: false`, never an error. The keychain entry is
    // cleared too (post-v1.3.0 roadmap item 3) so a restart
    // after logout does not resurrect the session.
    let _ = crate::keychain::clear_session_token();
    let pool = app.edge().pool();
    let revoked = match rp_db::validate_session_token(pool, &token).await {
        Ok(session) => rp_db::revoke_session(pool, session.id).await.is_ok(),
        Err(_) => false,
    };
    Ok(rp_auth_http::LogoutResponse { revoked })
}

#[tauri::command]
pub async fn auth_override_verify(
    app: State<'_, PosApp>,
    user_id: String,
    pin: String,
    reason_code: String,
) -> Result<rp_auth_http::OverrideVerifyResponse, String> {
    if reason_code.trim().is_empty() {
        return Err("reason_code is required".to_string());
    }
    let user_id =
        Uuid::parse_str(&user_id).map_err(|_| format!("user_id is not a UUID: {user_id:?}"))?;
    let pool = app.edge().pool();
    let user = rp_db::get_user_by_id(pool, user_id)
        .await
        .map_err(|_| auth_err(rp_auth::AuthError::InvalidCredentials))?;
    let approval = rp_db::verify_manager_override(
        pool,
        &user.email,
        &rp_auth::OverrideCredential::Pin(pin),
        &reason_code,
        None,
    )
    .await
    .map_err(auth_err)?;
    Ok(rp_auth_http::OverrideVerifyResponse::from_approval(
        &approval,
    ))
}

/// Return the base URL (`http://127.0.0.1:<port>`) of the embedded
/// loopback `rp-edge` HTTP server started in `main.rs`, so the
/// frontend reaches every edge endpoint (including back-office,
/// Sync dead-letters, and Admin screens) with full Bearer RBAC.
#[tauri::command]
pub fn get_api_base_url(app: State<'_, PosApp>) -> Result<String, String> {
    app.loopback_url()
        .ok_or_else(|| "embedded edge HTTP server is not running".to_string())
}

// --- OS-keychain session commands (post-v1.3.0 roadmap item 3).
// The frontend logs in over HTTP to the loopback edge (see
// `src/auth.ts`), so it stores / restores / clears the token
// through these commands directly rather than through the
// `auth_*` commands above (which persist best-effort as well,
// for the day the frontend switches to them).

/// The stored session token, or `None` when nothing is stored.
/// The frontend calls this once on startup (native Tauri only)
/// to restore the session without re-entering credentials.
#[tauri::command]
pub fn auth_keychain_get() -> Result<Option<String>, String> {
    crate::keychain::load_session_token()
}

/// Store a session token in the OS keychain. Called by the
/// frontend after an HTTP login / setup / counter-switch.
#[tauri::command]
pub fn auth_keychain_store(token: String) -> Result<(), String> {
    crate::keychain::store_session_token(&token)
}

/// Delete the stored session token. Called by the frontend on
/// logout (and a no-op when nothing is stored).
#[tauri::command]
pub fn auth_keychain_clear() -> Result<(), String> {
    crate::keychain::clear_session_token()
}
