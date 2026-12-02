# Protocol

What sources, the server and views say to each other. Part of [PSST](../PSST.md).

## Requirements

1. The server reads only what it needs to route and keep a message. The content reaches views untouched.
2. A message keeps the id and time its source gave it, so sending it twice never duplicates it and history stays in order.
3. A topic's state is its latest message.
4. Every question ends once, and its source learns how.
5. The server keeps each outcome until its source confirms it.
6. Only a source's private key makes a message the server takes as that source's, and only the server's private key makes an outcome its source takes. Whatever carries them in between needs no trust.

## Design

### Messages

A message has two parts. The server reads the first:

- an **id** and a **time**, both set by the source;
- a **level**: debug, info, warn or error;
- a **key**, optional, which makes the message part of a topic;
- a **due** time, optional, by which the next message on its key should come;
- a **form**, optional, which makes the message a question.

The second part is for views only:

- a **summary**: one line of plain text, so every view can list the message;
- a **body**, optional: any content, tagged with its media type, such as `text/markdown`, `text/x-diff` or `image/png`.

A view renders the types it knows, and shows other text as is and anything else as a file. The server searches bodies whose type starts with `text/`.

### Topics

The messages a source sends under one key form a topic, and keys belong to their source. The topic's state is its latest message by the source's time, so each message on a key describes the thing as it is now, and an older message that arrives late joins the history without changing the state. A note that doesn't, such as "backup started", goes without a key.

When a message carries a due time and no message comes on its key by then, the server adds its own message to the topic, at error, saying since when it's had no news. The topic's state is still its latest message, so views treat it like any other error, and the server's signature shows where it came from. The source's next newer message on the key sets the state again, even one made before the due time that arrived late. A due time comes from the source, which knows its own schedule. A key that never got a first message has none, so it goes unnoticed.

Views can **acknowledge** a topic, to say it's been seen, take that back with **unacknowledge**, and **forget** it. The next message on an acknowledged key wakes the topic up, or, if the server's settings say so, only a message of a higher level than the one acknowledged. A forgotten topic leaves the views, keeps its history, stops waiting for its due time, and comes back with the next message on its key. All three are shared by every view.

### Questions

A form holds items, each with a label and a fixed list of choices, and optionally an **expires** time, after which the question no longer counts. A question is answered whole: one choice per item, sent at once.

A question ends once, in one of four ways, and the server tells its source which:

- **answered**, with the choices;
- **replaced** by a newer question on the same key;
- **expired**, when its expires time passed;
- **dismissed** by a view, or because its topic was forgotten.

A source that doesn't wait for the answer ignores the outcomes it doesn't need. Acting on an answer doesn't change the topic: the source sends a new message once it has acted.

### Delivery

A source, or the relay on its machine, opens a connection to the server and keeps it open. Messages go up through it, and the server answers each one: taken, or refused with the reason. The connection names the sources whose outcomes it carries, and the server sends it their outcomes that wait for confirmation, then each new one as soon as it exists. The source confirms each outcome with its signature, and the server sends it again on the next connection until it does, so a source may get the same outcome twice and drops it by the question's id. The relay keeps each outcome until its source's confirmation passes through, so a program that collects an outcome without confirming it removes nothing.

### Keys

Each source has an Ed25519 key pair, in OpenSSH's format, so `ssh-keygen` makes one. It keeps the private half, and the server's settings list the public half under the source's name. Every signature names what it's for, a message, an outcome, a confirmation or a view's login, so one can't pass for another.

- **Messages** are signed by their source. The server drops a message whose signature doesn't match, and one whose id it already has, so a copied message sent again changes nothing.
- **Outcomes** are signed by the server, and each source knows the server's public key. Anyone who gets an outcome can read it, but can't change it, and only its source's signed confirmation removes it.

A relay therefore holds no secret and can't forge anything. Its queue still shows the content of the messages waiting in it, so only the relay's own user reads it.
