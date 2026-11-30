<p align="center">
  <img src="assets/wordmark-dark.svg" alt="psst" width="240">
</p>

psst gathers the messages of apps, scripts and machines in one server. You read them from any device, and answer the program that asked. A program that doesn't know psst still reports through the snitch, which runs scripts that read its logs and container events.

[The design](docs/PSST.md) describes how it works.

## Run it

In `docker/`, copy `server.example.toml` to `server.toml`, list your sources' and views' public keys (`ssh-keygen -t ed25519` makes a key), and start the server behind your HTTPS reverse proxy:

```sh
cd docker
docker compose up -d
```

The server prints its own public key when it starts; sources need it.

Each release holds the `psst-relay`, `snitch` and `psst` binaries with their SHA256 sums, and the server's image on ghcr.io. On each machine, put the binaries in `/usr/local/bin` and enable the units in `systemd/`: `psst-relay` carries messages to the server, and `snitch` runs the scripts listed in `/etc/psst/snitch.toml`, such as the ones in `scripts/` (Python, next to `snitch.py`). Read and answer with the CLI:

```sh
psst topics
psst questions
psst answer <source> <question> <choice>...
```

Its settings live in `~/.config/psst/cli.toml`: the server's address, the view's name and its key file.
