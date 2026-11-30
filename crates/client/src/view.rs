use std::collections::VecDeque;

use anyhow::{Result, bail};
use psst_protocol::{Event, PrivateKey, Reply, Request, Signed, ViewDown, ViewUp};

use crate::socket::ClientSocket;

pub struct ViewClient {
    socket: ClientSocket,
    next_id: u64,
    events: VecDeque<Event>,
}

impl ViewClient {
    pub async fn connect(server: &str, name: &str, key: &PrivateKey) -> Result<Self> {
        let mut socket = ClientSocket::connect(server, "views").await?;
        let ViewDown::Challenge(challenge) = socket.receive().await? else {
            bail!("the server sent no challenge");
        };
        socket
            .send(&ViewUp::Login(Signed::sign(name, key, &challenge)?))
            .await?;
        let ViewDown::Welcome = socket.receive().await? else {
            bail!("the server didn't welcome the view");
        };
        Ok(Self {
            socket,
            next_id: 0,
            events: VecDeque::new(),
        })
    }

    pub async fn request(&mut self, request: Request) -> Result<Reply> {
        let id = self.next_id;
        self.next_id += 1;
        self.socket.send(&ViewUp::Request { id, request }).await?;
        loop {
            match self.socket.receive().await? {
                ViewDown::Reply { id: replied, reply } if replied == id => return Ok(reply),
                ViewDown::Event { event } => self.events.push_back(event),
                other => bail!("unexpected frame while waiting for reply {id}: {other:?}"),
            }
        }
    }

    pub async fn next_event(&mut self) -> Result<Event> {
        if let Some(event) = self.events.pop_front() {
            return Ok(event);
        }
        match self.socket.receive().await? {
            ViewDown::Event { event } => Ok(event),
            other => bail!("unexpected frame while waiting for an event: {other:?}"),
        }
    }
}
