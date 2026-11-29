# Relay

The service on each machine that carries its sources' messages to the server. Part of [PSST](../PSST.md).

## Requirements

1. A source on the machine sends and collects without caring whether the server is reachable.
2. The relay holds no secret and can't forge anything.

## Design

The relay listens on a local socket, open to any program on the machine, since every message is already signed ([PROTOCOL](PROTOCOL.md#keys)). A container reaches it through the socket mounted inside.

It queues each message on disk until the server confirms it, so messages made offline arrive later, in order, with their own time. It keeps one connection to the server, whose address is its only setting.

Outcomes the server sends wait in the relay until their source collects them. They're encrypted for their source, so the relay hands them to any program that asks.

Only the relay's own user reads its queue, since messages waiting there are in clear.
