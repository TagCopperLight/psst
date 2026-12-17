use std::sync::Arc;

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{AppendHeaders, IntoResponse, Response},
};
use psst_protocol::Level;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;
use webauthn_rs::prelude::{
    Passkey, PasskeyAuthentication, PublicKeyCredential, RegisterPublicKeyCredential,
};

use super::{
    ApiError, ApiResult, Credential, DEVICE, PAIRING, SESSION, Session, cookie, keep_cookie,
    session_token, set_cookie,
};
use crate::{
    app::App,
    store::{Approval, Device, hash},
};

pub async fn me(State(app): State<Arc<App>>, headers: HeaderMap) -> ApiResult<Response> {
    let cookie_token = cookie(&headers, SESSION);
    let session = match session_token(&headers) {
        Some(token) => app.store().session(token, app.settings.session)?,
        None => None,
    };
    let Some(device) = session else {
        let next = match known_device(&app, &headers)? {
            Some(_) => "login",
            None => "pair",
        };
        return Ok((StatusCode::UNAUTHORIZED, Json(json!({ "next": next }))).into_response());
    };
    let body = Json(json!({
        "device": { "id": device.id, "name": device.name, "acts": device.acts },
        "vapid": app.pusher.public_key(),
        "connected": *app.upstream.connected().borrow(),
    }));
    match cookie_token {
        Some(token) => Ok((
            [set_cookie(SESSION, token, app.settings.session.as_secs())],
            body,
        )
            .into_response()),
        None => Ok(body.into_response()),
    }
}

pub async fn start_login(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let device = known_device(&app, &headers)?.ok_or(ApiError::LoggedOut)?;
    let (options, state) = start_authentication(&app)?;
    app.logins.start(device.id, state);
    Ok(Json(options))
}

pub async fn finish_login(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    Json(Credential { credential }): Json<Credential>,
) -> ApiResult<impl IntoResponse> {
    let device = known_device(&app, &headers)?.ok_or(ApiError::LoggedOut)?;
    let state = app.logins.finish(&device.id);
    verify(&app, &device.name, state, &credential, "a login")?;
    let token = app.store().open_session(device.id)?;
    Ok((
        [set_cookie(SESSION, &token, app.settings.session.as_secs())],
        Json(json!({})),
    ))
}

pub async fn start_confirm(
    State(app): State<Arc<App>>,
    session: Session,
) -> ApiResult<Json<Value>> {
    let (options, state) = start_authentication(&app)?;
    app.confirms.start(session.0.id, state);
    Ok(Json(options))
}

pub fn confirm(app: &App, device: &Device, credential: &PublicKeyCredential) -> ApiResult<()> {
    let state = app.confirms.finish(&device.id);
    verify(app, &device.name, state, credential, "a confirmation")
}

fn start_authentication(app: &App) -> ApiResult<(Value, PasskeyAuthentication)> {
    let passkeys: Vec<Passkey> = app
        .store()
        .passkeys()?
        .into_iter()
        .map(|stored| stored.passkey)
        .collect();
    let (options, state) = app.webauthn.start_passkey_authentication(&passkeys)?;
    Ok((serde_json::to_value(options)?, state))
}

fn verify(
    app: &App,
    who: &str,
    state: Option<PasskeyAuthentication>,
    credential: &PublicKeyCredential,
    what: &str,
) -> ApiResult<()> {
    let checked = state
        .ok_or_else(|| "no passkey was asked for, or it took too long".to_string())
        .and_then(|state| {
            app.webauthn
                .finish_passkey_authentication(credential, &state)
                .map_err(|error| error.to_string())
        });
    match checked {
        Ok(result) => {
            let store = app.store();
            for mut stored in store.passkeys()? {
                if stored.passkey.update_credential(&result) == Some(true) {
                    store.save_passkey(&stored)?;
                }
            }
            Ok(())
        }
        Err(reason) => {
            let summary = format!("Refused the passkey on {who} for {what}: {reason}");
            app.report(Level::Warn, None, summary)?;
            Err(ApiError::Refused(format!(
                "the passkey was refused: {reason}"
            )))
        }
    }
}

#[derive(Deserialize)]
pub struct Hint {
    hint: String,
}

pub async fn start_pairing(
    State(app): State<Arc<App>>,
    Json(Hint { hint }): Json<Hint>,
) -> ApiResult<impl IntoResponse> {
    let hint: String = hint.trim().chars().take(40).collect();
    let (token, pairing) = app.store().open_pairing(&hint)?;
    let cookie = set_cookie(
        PAIRING,
        &token,
        pairing.expires - jiff::Timestamp::now().as_second(),
    );
    let body = json!({ "code": pairing.code, "expires": pairing.expires });
    Ok(([cookie], Json(body)))
}

pub async fn pairing(State(app): State<Arc<App>>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let token = cookie(&headers, PAIRING).ok_or_else(no_pairing)?;
    let pairing = app.store().pairing(token)?.ok_or_else(no_pairing)?;
    Ok(Json(json!({
        "code": pairing.code,
        "expires": pairing.expires,
        "approved": pairing.approval.is_some(),
        "passkeys": app.store().has_passkeys()?,
    })))
}

pub async fn start_registration(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let (token, approval) = approved(&app, &headers)?;
    let (options, state) =
        app.webauthn
            .start_passkey_registration(Uuid::new_v4(), "psst", &approval.name, None)?;
    app.registrations.start(hash(token), state);
    Ok(Json(serde_json::to_value(options)?))
}

pub async fn finish_registration(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    Json(Credential { credential }): Json<Credential<RegisterPublicKeyCredential>>,
) -> ApiResult<impl IntoResponse> {
    let (token, approval) = approved(&app, &headers)?;
    let state = app
        .registrations
        .finish(&hash(token))
        .ok_or_else(|| ApiError::Refused("the passkey took too long, try again".into()))?;
    let passkey = app
        .webauthn
        .finish_passkey_registration(&credential, &state)
        .map_err(|error| ApiError::Refused(format!("the passkey was refused: {error}")))?;
    app.store().add_passkey(&passkey)?;
    add_device(&app, token, approval)
}

pub async fn start_pair_login(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let (token, _) = approved(&app, &headers)?;
    let (options, state) = start_authentication(&app)?;
    app.pair_logins.start(hash(token), state);
    Ok(Json(options))
}

pub async fn finish_pair_login(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    Json(Credential { credential }): Json<Credential>,
) -> ApiResult<impl IntoResponse> {
    let (token, approval) = approved(&app, &headers)?;
    let state = app.pair_logins.finish(&hash(token));
    verify(&app, &approval.name, state, &credential, "adding it")?;
    add_device(&app, token, approval)
}

pub async fn complete_pairing(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let (token, approval) = approved(&app, &headers)?;
    let (device, session, cookies) = create_device(&app, token, approval)?;
    Ok((
        cookies,
        Json(json!({
            "device": { "id": device.id, "name": device.name, "acts": device.acts },
            "device_id": device.id,
            "session_token": session,
            "vapid": app.pusher.public_key(),
        })),
    ))
}

fn approved<'a>(app: &App, headers: &'a HeaderMap) -> ApiResult<(&'a str, Approval)> {
    let token = cookie(headers, PAIRING).ok_or_else(no_pairing)?;
    let pairing = app.store().pairing(token)?.ok_or_else(no_pairing)?;
    let approval = pairing
        .approval
        .ok_or_else(|| ApiError::Refused("no device approved this one yet".into()))?;
    Ok((token, approval))
}

type AuthCookies = AppendHeaders<[(HeaderName, HeaderValue); 3]>;

fn create_device(
    app: &App,
    token: &str,
    approval: Approval,
) -> ApiResult<(Device, String, AuthCookies)> {
    let device = Device {
        id: Uuid::new_v4(),
        name: approval.name,
        acts: approval.acts,
    };
    let session = {
        let store = app.store();
        store.add_device(&device)?;
        store.close_pairing(token)?;
        store.open_session(device.id)?
    };
    let summary = format!(
        "New device that {}, approved by {}",
        super::what_it_does(device.acts),
        approval.approver,
    );
    app.report(Level::Warn, Some(device_key(&device.name)), summary)?;
    let cookies = AppendHeaders([
        set_cookie(SESSION, &session, app.settings.session.as_secs()),
        keep_cookie(DEVICE, &device.id.to_string()),
        set_cookie(PAIRING, "", 0),
    ]);
    Ok((device, session, cookies))
}

fn add_device(app: &App, token: &str, approval: Approval) -> ApiResult<impl IntoResponse + use<>> {
    let (_, _, cookies) = create_device(app, token, approval)?;
    Ok((cookies, Json(json!({}))))
}

pub fn device_key(name: &str) -> String {
    format!("devices/{name}")
}

fn known_device(app: &App, headers: &HeaderMap) -> ApiResult<Option<Device>> {
    let Some(id) = cookie(headers, DEVICE).and_then(|id| id.parse().ok()) else {
        return Ok(None);
    };
    Ok(app.store().device(id)?)
}

fn no_pairing() -> ApiError {
    ApiError::NotFound("no code is waiting on this browser, or it expired".into())
}
