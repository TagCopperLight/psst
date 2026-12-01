use std::sync::Arc;

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{AppendHeaders, IntoResponse, Response},
};
use psst_protocol::Level;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;
use webauthn_rs::prelude::{
    PasskeyAuthentication, PublicKeyCredential, RegisterPublicKeyCredential,
};

use super::{
    ApiError, ApiResult, Credential, DEVICE, PAIRING, SESSION, Session, cookie, keep_cookie,
    set_cookie,
};
use crate::{
    app::App,
    store::{Device, hash},
};

pub async fn me(State(app): State<Arc<App>>, headers: HeaderMap) -> ApiResult<Response> {
    let session = match cookie(&headers, SESSION) {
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
    Ok(Json(json!({
        "device": { "id": device.id, "name": device.name, "acts": device.acts },
        "vapid": app.pusher.public_key(),
        "connected": *app.upstream.connected().borrow(),
    }))
    .into_response())
}

pub async fn start_login(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let device = known_device(&app, &headers)?.ok_or(ApiError::LoggedOut)?;
    let (options, state) = app
        .webauthn
        .start_passkey_authentication(std::slice::from_ref(&device.passkey))?;
    app.logins.start(device.id, state);
    Ok(Json(serde_json::to_value(options)?))
}

pub async fn finish_login(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    Json(Credential { credential }): Json<Credential>,
) -> ApiResult<impl IntoResponse> {
    let device = known_device(&app, &headers)?.ok_or(ApiError::LoggedOut)?;
    let state = app.logins.finish(&device.id);
    verify(&app, &device, state, &credential, "a login")?;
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
    let (options, state) = app
        .webauthn
        .start_passkey_authentication(std::slice::from_ref(&session.0.passkey))?;
    app.confirms.start(session.0.id, state);
    Ok(Json(serde_json::to_value(options)?))
}

pub fn confirm(app: &App, device: &Device, credential: &PublicKeyCredential) -> ApiResult<()> {
    let state = app.confirms.finish(&device.id);
    verify(app, device, state, credential, "a confirmation")
}

fn verify(
    app: &App,
    device: &Device,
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
            let mut passkey = device.passkey.clone();
            if passkey.update_credential(&result) == Some(true) {
                app.store().save_passkey(device.id, &passkey)?;
            }
            Ok(())
        }
        Err(reason) => {
            let summary = format!(
                "Refused the passkey of {} for {what}: {reason}",
                device.name
            );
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
    })))
}

pub async fn start_registration(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let token = cookie(&headers, PAIRING).ok_or_else(no_pairing)?;
    let pairing = app.store().pairing(token)?.ok_or_else(no_pairing)?;
    let approval = pairing
        .approval
        .ok_or_else(|| ApiError::Refused("no device approved this one yet".into()))?;
    let id = Uuid::new_v4();
    let (options, state) =
        app.webauthn
            .start_passkey_registration(id, &approval.name, &approval.name, None)?;
    app.registrations.start(hash(token), (id, state));
    Ok(Json(serde_json::to_value(options)?))
}

pub async fn finish_registration(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    Json(Credential { credential }): Json<Credential<RegisterPublicKeyCredential>>,
) -> ApiResult<impl IntoResponse> {
    let token = cookie(&headers, PAIRING).ok_or_else(no_pairing)?;
    let pairing = app.store().pairing(token)?.ok_or_else(no_pairing)?;
    let approval = pairing
        .approval
        .ok_or_else(|| ApiError::Refused("no device approved this one yet".into()))?;
    let (id, state) = app
        .registrations
        .finish(&hash(token))
        .ok_or_else(|| ApiError::Refused("the passkey took too long, try again".into()))?;
    let passkey = app
        .webauthn
        .finish_passkey_registration(&credential, &state)
        .map_err(|error| ApiError::Refused(format!("the passkey was refused: {error}")))?;
    let device = Device {
        id,
        name: approval.name.clone(),
        acts: approval.acts,
        passkey,
    };
    let session = {
        let store = app.store();
        store.add_device(&device)?;
        store.close_pairing(token)?;
        store.open_session(id)?
    };
    let summary = format!(
        "Added the device {}, which {}, approved by {}",
        device.name,
        super::what_it_does(device.acts),
        approval.approver,
    );
    app.report(Level::Warn, Some(device_key(&device.name)), summary)?;
    let cookies = AppendHeaders([
        set_cookie(SESSION, &session, app.settings.session.as_secs()),
        keep_cookie(DEVICE, &id.to_string()),
        set_cookie(PAIRING, "", 0),
    ]);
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
