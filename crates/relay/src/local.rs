use std::{collections::HashSet, sync::Arc};

use anyhow::{Result, bail};
use psst_client::Socket;
use psst_protocol::{SourceDown, SourceUp};
use tokio::{net::UnixStream, sync::broadcast::error::RecvError};

use crate::{Shared, state::Kind};

pub async fn serve(shared: Arc<Shared>, stream: UnixStream) {
    let mut socket = match Socket::accept(stream).await {
        Ok(socket) => socket,
        Err(error) => return eprintln!("relay: refused a local connection: {error:#}"),
    };
    if let Err(error) = serve_socket(&shared, &mut socket).await {
        let reason = format!("{error:#}");
        eprintln!("relay: closing a local connection: {reason}");
        if let Err(error) = socket.close(&reason).await {
            eprintln!("relay: could not close the connection: {error:#}");
        }
    }
}

async fn serve_socket(shared: &Shared, socket: &mut Socket<UnixStream>) -> Result<()> {
    let mut outcomes = shared.outcomes.subscribe();
    let mut subscribed = HashSet::new();
    loop {
        tokio::select! {
            frame = socket.next::<SourceUp>() => {
                let Some(frame) = frame? else { return Ok(()) };
                match &frame {
                    SourceUp::Message(signed) => {
                        let (signer, id) = (signed.signer.clone(), signed.peek_uuid("id")?);
                        shared.state().enqueue(Kind::Message, &signer, id, &frame)?;
                        shared.queued.notify_one();
                        socket.send(&SourceDown::Queued { signer, id }).await?;
                    }
                    SourceUp::Confirm(signed) => {
                        let (signer, id) = (signed.signer.clone(), signed.peek_uuid("question")?);
                        shared.state().enqueue(Kind::Confirmation, &signer, id, &frame)?;
                        shared.queued.notify_one();
                        socket.send(&SourceDown::Queued { signer, id }).await?;
                    }
                    SourceUp::Subscribe { sources } => {
                        for source in sources {
                            if shared.state().add_source(source)? {
                                shared.queued.notify_one();
                            }
                            let kept = shared.state().outcomes_for(source)?;
                            for outcome in kept {
                                socket.send(&SourceDown::Outcome(outcome)).await?;
                            }
                            subscribed.insert(source.clone());
                        }
                    }
                }
            }
            outcome = outcomes.recv() => match outcome {
                Ok((outcome, signed)) if subscribed.contains(&outcome.source) => {
                    socket.send(&SourceDown::Outcome(signed)).await?;
                }
                Ok(_) => {}
                Err(RecvError::Lagged(missed)) => bail!("fell {missed} outcomes behind"),
                Err(RecvError::Closed) => bail!("the relay is shutting down"),
            },
        }
    }
}
