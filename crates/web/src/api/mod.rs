mod auth;
mod devices;
mod events;
mod pages;
mod settings;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::FromRequestParts,
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use psst_protocol::{Body, Message, Record, Reply, Request, Topic};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use webauthn_rs::prelude::PublicKeyCredential;

use crate::{app::App, store::Device};

pub const SESSION: &str = "psst_session";
pub const DEVICE: &str = "psst_device";
pub const PAIRING: &str = "psst_pairing";
const LONGEST_INLINE: usize = 2048;
const TEN_YEARS: i64 = 10 * 365 * 24 * 3600;

async fn health(axum::extract::State(app): axum::extract::State<Arc<App>>) -> (StatusCode, String) {
    match app.store().check() {
        Ok(()) => (StatusCode::OK, "ok".into()),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, format!("{error:#}")),
    }
}

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route(psst_protocol::HEALTH, get(health))
        .route("/api/me", get(auth::me))
        .route("/api/login", post(auth::start_login))
        .route("/api/login/finish", post(auth::finish_login))
        .route("/api/pair", post(auth::start_pairing).get(auth::pairing))
        .route("/api/pair/complete", post(auth::complete_pairing))
        .route("/api/pair/passkey", post(auth::start_registration))
        .route("/api/pair/finish", post(auth::finish_registration))
        .route("/api/pair/login", post(auth::start_pair_login))
        .route("/api/pair/login/finish", post(auth::finish_pair_login))
        .route("/api/passkey", post(auth::start_confirm))
        .route("/api/devices", get(devices::list).post(devices::approve))
        .route("/api/devices/{id}", delete(devices::remove))
        .route("/api/pairings/{code}", get(devices::waiting))
        .route(
            "/api/push",
            put(settings::subscribe).delete(settings::unsubscribe),
        )
        .route("/api/rules", get(settings::rules).put(settings::set_rules))
        .route("/api/topics", get(pages::topics))
        .route("/api/questions", get(pages::questions))
        .route("/api/history", get(pages::history))
        .route("/api/activity", get(pages::activity))
        .route("/api/bodies/{seq}/{digest}", get(pages::body))
        .route("/api/acknowledge", post(pages::acknowledge))
        .route("/api/unacknowledge", post(pages::unacknowledge))
        .route("/api/forget", post(pages::forget))
        .route("/api/answer", post(pages::answer))
        .route("/api/dismiss", post(pages::dismiss))
        .route("/api/events", get(events::stream))
        .with_state(app)
}

#[derive(Debug)]
pub enum ApiError {
    LoggedOut,
    Refused(String),
    NotFound(String),
    Invalid(String),
    Unreachable(String),
    Internal(anyhow::Error),
}

impl<E: Into<anyhow::Error>> From<E> for ApiError {
    fn from(error: E) -> Self {
        ApiError::Internal(error.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, reason) = match self {
            ApiError::LoggedOut => (StatusCode::UNAUTHORIZED, "log in first".to_string()),
            ApiError::Refused(reason) => (StatusCode::FORBIDDEN, reason),
            ApiError::NotFound(reason) => (StatusCode::NOT_FOUND, reason),
            ApiError::Invalid(reason) => (StatusCode::CONFLICT, reason),
            ApiError::Unreachable(reason) => (StatusCode::SERVICE_UNAVAILABLE, reason),
            ApiError::Internal(error) => {
                eprintln!("{error:#}");
                (StatusCode::INTERNAL_SERVER_ERROR, format!("{error:#}"))
            }
        };
        (status, Json(json!({ "error": reason }))).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

pub struct Session(pub Device);

impl Session {
    pub fn acting(&self) -> ApiResult<&Device> {
        match self.0.acts {
            true => Ok(&self.0),
            false => Err(ApiError::Refused("this device only reads".into())),
        }
    }
}

impl FromRequestParts<Arc<App>> for Session {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> ApiResult<Self> {
        let token = session_token(&parts.headers).ok_or(ApiError::LoggedOut)?;
        let device = app.store().session(token, app.settings.session)?;
        device.map(Session).ok_or(ApiError::LoggedOut)
    }
}

pub fn session_token(headers: &HeaderMap) -> Option<&str> {
    cookie(headers, SESSION).or_else(|| bearer_token(headers))
}

pub fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|raw| raw.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|token| !token.is_empty())
}

pub fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then_some(value))
}

pub fn set_cookie(name: &str, value: &str, max_age: i64) -> (header::HeaderName, HeaderValue) {
    let cookie =
        format!("{name}={value}; Path=/; Max-Age={max_age}; HttpOnly; Secure; SameSite=Lax");
    let value = HeaderValue::from_str(&cookie).expect("cookie values are base64 or uuids");
    (header::SET_COOKIE, value)
}

pub fn keep_cookie(name: &str, value: &str) -> (header::HeaderName, HeaderValue) {
    set_cookie(name, value, TEN_YEARS)
}

pub async fn ask(app: &App, request: Request) -> ApiResult<Reply> {
    match app.upstream.request(request).await {
        Ok(Reply::Failed { reason }) => Err(ApiError::Invalid(reason)),
        Ok(reply) => Ok(reply),
        Err(reason) => Err(ApiError::Unreachable(reason)),
    }
}

#[derive(Deserialize)]
pub struct Credential<T = PublicKeyCredential> {
    pub credential: T,
}

#[derive(Serialize)]
pub struct BodyView {
    #[serde(rename = "type")]
    media_type: String,
    #[serde(flatten)]
    content: Content,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Content {
    Text(String),
    Data(String),
    Digest(String),
}

impl BodyView {
    fn whole(body: Body) -> Self {
        let content = if body.media_type.starts_with("text/") {
            Content::Text(String::from_utf8_lossy(&body.data).into_owned())
        } else {
            Content::Data(STANDARD.encode(&body.data))
        };
        Self {
            media_type: body.media_type,
            content,
        }
    }

    fn listed(body: Body) -> Self {
        if body.media_type.starts_with("text/") && body.data.len() <= LONGEST_INLINE {
            return Self::whole(body);
        }
        Self {
            content: Content::Digest(digest(&body.data)),
            media_type: body.media_type,
        }
    }
}

pub fn digest(data: &[u8]) -> String {
    Sha256::digest(data)[..12]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[derive(Serialize)]
struct MessageView {
    #[serde(flatten)]
    message: Message,
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<BodyView>,
}

impl From<Message> for MessageView {
    fn from(mut message: Message) -> Self {
        let body = message.body.take().map(BodyView::listed);
        Self { message, body }
    }
}

#[derive(Serialize)]
pub struct RecordView {
    seq: i64,
    source: String,
    signer: String,
    message: MessageView,
}

impl TryFrom<&Record> for RecordView {
    type Error = anyhow::Error;

    fn try_from(record: &Record) -> anyhow::Result<Self> {
        Ok(Self {
            seq: record.seq,
            source: record.source.clone(),
            signer: record.signer.clone(),
            message: record.message()?.into(),
        })
    }
}

#[derive(Serialize)]
pub struct TopicView {
    source: String,
    key: String,
    acknowledged: bool,
    forgotten: bool,
    state: RecordView,
}

impl TryFrom<&Topic> for TopicView {
    type Error = anyhow::Error;

    fn try_from(topic: &Topic) -> anyhow::Result<Self> {
        Ok(Self {
            source: topic.source.clone(),
            key: topic.key.clone(),
            acknowledged: topic.acknowledged,
            forgotten: topic.forgotten,
            state: (&topic.state).try_into()?,
        })
    }
}

pub fn records(records: &[Record]) -> anyhow::Result<Vec<RecordView>> {
    records.iter().map(RecordView::try_from).collect()
}

pub fn what_it_does(acts: bool) -> &'static str {
    if acts { "can act" } else { "only reads" }
}
