use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
    response::{AppendHeaders, IntoResponse},
};
use psst_protocol::Level;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;
use webauthn_rs::prelude::PublicKeyCredential;

use super::{
    ApiError, ApiResult, Credential, DEVICE, SESSION, Session,
    auth::{confirm, device_key},
    cookie, set_cookie,
};
use crate::{
    app::App,
    store::{Approval, normalize_code},
};

pub async fn list(State(app): State<Arc<App>>, session: Session) -> ApiResult<Json<Value>> {
    let devices = app.store().devices()?;
    Ok(Json(json!({ "devices": devices, "current": session.0.id })))
}

pub async fn waiting(
    State(app): State<Arc<App>>,
    session: Session,
    Path(code): Path<String>,
) -> ApiResult<Json<Value>> {
    session.acting()?;
    let pairing = app
        .store()
        .waiting_pairing(&normalize_code(&code))?
        .ok_or_else(|| no_code(&code))?;
    Ok(Json(json!({ "hint": pairing.hint })))
}

#[derive(Deserialize)]
pub struct Approve {
    credential: PublicKeyCredential,
    code: String,
    name: String,
    acts: bool,
}

pub async fn approve(
    State(app): State<Arc<App>>,
    session: Session,
    Json(approve): Json<Approve>,
) -> ApiResult<Json<Value>> {
    let device = session.acting()?;
    let name = approve.name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(ApiError::Invalid(
            "a device's name has 1 to 40 characters".into(),
        ));
    }
    let code = normalize_code(&approve.code);
    confirm(&app, device, &approve.credential)?;
    let approval = Approval {
        name: name.into(),
        acts: approve.acts,
        approver: device.name.clone(),
    };
    app.store()
        .approve(&code, &approval)
        .map_err(|error| ApiError::Invalid(format!("{error:#}")))?;
    Ok(Json(json!({})))
}

pub async fn remove(
    State(app): State<Arc<App>>,
    session: Session,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(Credential { credential }): Json<Credential>,
) -> ApiResult<impl IntoResponse> {
    let device = session.acting()?;
    confirm(&app, device, &credential)?;
    let name = app
        .store()
        .remove_device(id)?
        .ok_or_else(|| ApiError::NotFound("no such device".into()))?;
    drop(app.removed.send(id));
    let summary = format!("{} removed the device {name}", device.name);
    app.report(Level::Info, Some(device_key(&name)), summary)?;
    let itself = cookie(&headers, DEVICE) == Some(id.to_string().as_str());
    let cookies = match itself {
        true => vec![set_cookie(SESSION, "", 0), set_cookie(DEVICE, "", 0)],
        false => Vec::new(),
    };
    Ok((AppendHeaders(cookies), Json(json!({ "itself": itself }))))
}

fn no_code(code: &str) -> ApiError {
    ApiError::NotFound(format!("no device is waiting with the code {code}"))
}
