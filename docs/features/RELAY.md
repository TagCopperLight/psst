# Relay

The service on each machine that carries its sources' messages to the server. Part of [PSST](../PSST.md).

## Requirements

1. A source on the machine sends and collects without caring whether the server is reachable.
2. The relay holds no secret and can't forge anything.

## Design

The relay listens on a local socket, open to any program on the machine, since every message is already signed ([PROTOCOL](PROTOCOL.md#keys)). It speaks the same protocol as the server, so a source talks to either the same way. A container reaches it through the socket mounted inside.

It queues each message on disk and answers that it's queued, then keeps it until the server takes or refuses it, so messages made offline arrive later, in order, with their own time. It keeps one connection to the server, whose address is the one setting it needs: the socket and the queue's folder have defaults.

Outcomes the server sends wait in the relay until the server accepts their source's confirmation, which the relay queues like a message. They're signed by the server, so the relay hands them to any program that asks.

Only the relay's own user reads its queue, since messages waiting there are in clear.
