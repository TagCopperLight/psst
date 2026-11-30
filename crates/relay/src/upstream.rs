use std::{collections::HashSet, convert::Infallible, time::Duration};

use anyhow::{Result, bail};
use psst_client::{ClientSocket, Socket};
use psst_protocol::{SourceDown, SourceUp};
use tokio::time::sleep;

use crate::{Shared, state::Kind};

const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(60);

pub async fn run(shared: &Shared) -> Infallible {
    let mut retry = FIRST_RETRY;
    loop {
        match Socket::connect(&shared.server, "sources").await {
            Ok(mut socket) => {
                retry = FIRST_RETRY;
                if let Err(error) = serve(shared, &mut socket).await {
                    eprintln!("relay: lost the server: {error:#}");
                }
            }
            Err(error) => eprintln!("relay: can't reach the server: {error:#}"),
        }
        sleep(retry).await;
        retry = (retry * 2).min(LAST_RETRY);
    }
}

async fn serve(shared: &Shared, socket: &mut ClientSocket) -> Result<()> {
    let mut subscribed = HashSet::new();
    let mut sent = 0;
    loop {
        let queued = shared.queued.notified();
        let sources: Vec<String> = shared
            .state()
            .sources()?
            .into_iter()
            .filter(|source| !subscribed.contains(source))
            .collect();
        if !sources.is_empty() {
            subscribed.extend(sources.iter().cloned());
            socket.send(&SourceUp::Subscribe { sources }).await?;
        }
        let pending = shared.state().queued_after(sent)?;
        for (seq, frame) in pending {
            socket.send(&frame).await?;
            sent = seq;
        }
        tokio::select! {
            frame = socket.receive::<SourceDown>() => handle(shared, frame?)?,
            () = queued => {}
        }
    }
}

fn handle(shared: &Shared, frame: SourceDown) -> Result<()> {
    let mut state = shared.state();
    match frame {
        SourceDown::Received { signer, id } => state.dequeue(Kind::Message, &signer, id)?,
        SourceDown::Refused { signer, id, reason } => {
            eprintln!("relay: the server refused message {id} from {signer:?}: {reason}");
            state.dequeue(Kind::Message, &signer, id)?;
        }
        SourceDown::Confirmed { signer, question } => {
            state.dequeue(Kind::Confirmation, &signer, question)?;
            state.drop_outcome(&signer, question)?;
        }
        SourceDown::Unconfirmed {
            signer,
            question,
            reason,
        } => {
            eprintln!("relay: the server refused a confirmation from {signer:?}: {reason}");
            state.dequeue(Kind::Confirmation, &signer, question)?;
        }
        SourceDown::Outcome(signed) => {
            let outcome = signed.peek()?;
            state.keep_outcome(&outcome, &signed)?;
            drop(state);
            shared.publish(outcome, signed);
        }
        SourceDown::Queued { .. } => bail!("the server answered like a relay"),
    }
    Ok(())
}
