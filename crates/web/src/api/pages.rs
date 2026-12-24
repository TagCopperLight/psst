use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::header,
    response::IntoResponse,
};
use jiff::{SignedDuration, Timestamp};
use psst_protocol::{Level, Reply, Request};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{ApiError, ApiResult, BodyView, Session, TopicView, ask, digest, records};
use crate::{app::App, cache::FOREVER};

const LONGEST_PAGE: u32 = 200;

pub async fn topics(State(app): State<Arc<App>>, _: Session) -> ApiResult<Json<Value>> {
    let Reply::Topics { topics } = ask(&app, Request::Topics).await? else {
        return Err(unexpected());
    };
    let topics = topics
        .iter()
        .map(TopicView::try_from)
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok(Json(json!({ "topics": topics })))
}

pub async fn questions(State(app): State<Arc<App>>, _: Session) -> ApiResult<Json<Value>> {
    messages(&app, Request::Questions).await
}

#[derive(Deserialize)]
pub struct HistoryQuery {
    source: Option<String>,
    key: Option<String>,
    level: Option<Level>,
    text: Option<String>,
    before: Option<Timestamp>,
    limit: Option<u32>,
}

pub async fn history(
    State(app): State<Arc<App>>,
    _: Session,
    Query(query): Query<HistoryQuery>,
) -> ApiResult<Json<Value>> {
    let request = Request::History {
        source: query.source.filter(|source| !source.is_empty()),
        key: query.key,
        level: query.level,
        text: query.text.as_deref().and_then(words),
        before: query.before,
        limit: query.limit.unwrap_or(50).min(LONGEST_PAGE),
    };
    messages(&app, request).await
}

pub async fn body(
    State(app): State<Arc<App>>,
    _: Session,
    Path((seq, wanted)): Path<(i64, String)>,
) -> ApiResult<impl IntoResponse> {
    let request = Request::Received {
        after: seq.saturating_sub(1),
        limit: 1,
    };
    let Reply::Messages { messages } = ask(&app, request).await? else {
        return Err(unexpected());
    };
    let message = match messages.first() {
        Some(record) if record.seq == seq => Some(record.message()?),
        _ => None,
    };
    let body = message
        .and_then(|message| message.body)
        .filter(|body| digest(&body.data) == wanted)
        .ok_or_else(|| ApiError::NotFound("this message is gone".into()))?;
    Ok((
        [(header::CACHE_CONTROL, FOREVER)],
        Json(BodyView::whole(body)),
    ))
}

fn words(text: &str) -> Option<String> {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

#[derive(Deserialize)]
pub struct ActivityQuery {
    days: u16,
    bins: u32,
}

pub async fn activity(
    State(app): State<Arc<App>>,
    _: Session,
    Query(ActivityQuery { days, bins }): Query<ActivityQuery>,
) -> ApiResult<Json<Value>> {
    let until = Timestamp::now();
    let since = until - SignedDuration::from_hours(24 * i64::from(days));
    let Reply::Activity { topics } = ask(&app, Request::Activity { since, until, bins }).await?
    else {
        return Err(unexpected());
    };
    Ok(Json(json!({ "topics": topics })))
}

#[derive(Deserialize)]
pub struct TopicId {
    source: String,
    key: String,
}

pub async fn acknowledge(
    State(app): State<Arc<App>>,
    session: Session,
    Json(TopicId { source, key }): Json<TopicId>,
) -> ApiResult<Json<Value>> {
    session.acting()?;
    act(&app, Request::Acknowledge { source, key }).await
}

pub async fn unacknowledge(
    State(app): State<Arc<App>>,
    session: Session,
    Json(TopicId { source, key }): Json<TopicId>,
) -> ApiResult<Json<Value>> {
    session.acting()?;
    act(&app, Request::Unacknowledge { source, key }).await
}

pub async fn forget(
    State(app): State<Arc<App>>,
    session: Session,
    Json(TopicId { source, key }): Json<TopicId>,
) -> ApiResult<Json<Value>> {
    session.acting()?;
    act(&app, Request::Forget { source, key }).await
}

#[derive(Deserialize)]
pub struct Answer {
    source: String,
    question: Uuid,
    choices: Vec<String>,
}

#[derive(Deserialize)]
pub struct QuestionId {
    source: String,
    question: Uuid,
}

pub async fn answer(
    State(app): State<Arc<App>>,
    session: Session,
    Json(answer): Json<Answer>,
) -> ApiResult<Json<Value>> {
    session.acting()?;
    let request = Request::Answer {
        source: answer.source,
        question: answer.question,
        choices: answer.choices,
    };
    act(&app, request).await
}

pub async fn dismiss(
    State(app): State<Arc<App>>,
    session: Session,
    Json(QuestionId { source, question }): Json<QuestionId>,
) -> ApiResult<Json<Value>> {
    session.acting()?;
    let request = Request::Dismiss { source, question };
    act(&app, request).await
}

async fn act(app: &App, request: Request) -> ApiResult<Json<Value>> {
    match ask(app, request).await? {
        Reply::Done => Ok(Json(json!({}))),
        _ => Err(unexpected()),
    }
}

async fn messages(app: &App, request: Request) -> ApiResult<Json<Value>> {
    let Reply::Messages { messages } = ask(app, request).await? else {
        return Err(unexpected());
    };
    Ok(Json(json!({ "messages": records(&messages)? })))
}

fn unexpected() -> ApiError {
    ApiError::Internal(anyhow::anyhow!(
        "the server answered with something unexpected"
    ))
}
