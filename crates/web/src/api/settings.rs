use std::sync::Arc;

use axum::{Json, extract::State};
use psst_protocol::Level;
use serde::Deserialize;
use serde_json::{Value, json};
use webauthn_rs::prelude::PublicKeyCredential;

use super::{ApiError, ApiResult, Session, auth::confirm};
use crate::{app::App, notify::Rules};

pub async fn rules(State(app): State<Arc<App>>, _: Session) -> ApiResult<Json<Rules>> {
    Ok(Json(app.store().rules()?))
}

#[derive(Deserialize)]
pub struct NewRules {
    credential: PublicKeyCredential,
    rules: Rules,
}

pub async fn set_rules(
    State(app): State<Arc<App>>,
    session: Session,
    Json(NewRules { credential, rules }): Json<NewRules>,
) -> ApiResult<Json<Value>> {
    let device = session.acting()?;
    confirm(&app, device, &credential)?;
    app.store().set_rules(&rules)?;
    let summary = format!("{} changed the notification rules", device.name);
    app.report(Level::Info, None, summary)?;
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
pub struct Subscription {
    subscription: Value,
}

pub async fn subscribe(
    State(app): State<Arc<App>>,
    session: Session,
    Json(Subscription { subscription }): Json<Subscription>,
) -> ApiResult<Json<Value>> {
    let endpoint = subscription["endpoint"].as_str().unwrap_or_default();
    if !endpoint.starts_with("https://") {
        return Err(ApiError::Invalid(
            "a subscription needs an https endpoint".into(),
        ));
    }
    app.store()
        .set_subscription(session.0.id, Some(&subscription.to_string()))?;
    Ok(Json(json!({})))
}

pub async fn unsubscribe(State(app): State<Arc<App>>, session: Session) -> ApiResult<Json<Value>> {
    app.store().set_subscription(session.0.id, None)?;
    Ok(Json(json!({})))
}
