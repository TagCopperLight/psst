use anyhow::{Context, Result, bail};
use psst_protocol::{Message, Outcome};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
};

pub const SECRET: &str = "PSST_SNITCH";
pub const SOCKET: &str = "PSST_SNITCH_SOCKET";
pub const STATE: &str = "STATE_DIRECTORY";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub secret: String,
    pub command: Command,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Send { message: Message },
    Ask { message: Message, wait: bool },
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Response {
    Sent,
    Answered { outcome: Outcome },
    Failed { reason: String },
}

pub async fn call(command: Command) -> Result<Response> {
    let secret = std::env::var(SECRET).with_context(|| {
        format!("{SECRET} isn't set: only scripts the snitch starts can use it")
    })?;
    let socket = std::env::var(SOCKET).with_context(|| format!("{SOCKET} isn't set"))?;
    let stream = UnixStream::connect(&socket)
        .await
        .with_context(|| format!("connecting to the snitch at {socket}"))?;
    let (read, mut write) = stream.into_split();
    write_line(&mut write, &Request { secret, command }).await?;
    match read_line(&mut BufReader::new(read)).await? {
        Response::Failed { reason } => bail!(reason),
        response => Ok(response),
    }
}

pub async fn write_line(
    write: &mut (impl AsyncWriteExt + Unpin),
    value: &impl Serialize,
) -> Result<()> {
    let mut line = serde_json::to_string(value)?;
    line.push('\n');
    write.write_all(line.as_bytes()).await?;
    Ok(())
}

pub async fn read_line<T: serde::de::DeserializeOwned>(
    read: &mut (impl AsyncBufReadExt + Unpin),
) -> Result<T> {
    let mut line = String::new();
    read.read_line(&mut line).await?;
    if line.is_empty() {
        bail!("the connection closed");
    }
    Ok(serde_json::from_str(&line)?)
}
