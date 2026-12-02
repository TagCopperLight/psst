<p align="center">
  <img src="assets/wordmark-dark.svg" alt="psst" width="240">
</p>

psst gathers the messages of apps, scripts and machines in one server. You read them from any device, and answer the program that asked. A program that doesn't know psst still reports through the snitch, which runs scripts that read its logs and container events.

![The web app's home page, with questions and problems waiting](assets/home.png)

[The design](docs/PSST.md) describes how it works.

## Run it

In `docker/`, copy `server.example.toml` to `server.toml`, list your sources' and views' public keys (`ssh-keygen -t ed25519` makes a key), and start the server behind your HTTPS reverse proxy:

```sh
cd docker
docker compose up -d
```

The server prints its own public key when it starts; sources need it.

The web app serves browsers and notifies phones. Copy `web.example.toml` to `web.toml` and set `origin` to the HTTPS address browsers open it at. On first start it prints its public key: list it in `server.toml` under the same name, both as a source and as a view:

```toml
[sources]
web = "ssh-ed25519 AAAA..."

[views]
web = { key = "ssh-ed25519 AAAA...", acts = true }
```

A view without `acts = true` only reads. Open the app, and approve the first device with the code it shows:

```sh
docker compose exec web psst-web approve <code>
```

Later devices are approved from the app's settings.

Each release holds the `psst-relay`, `snitch` and `psst` binaries with their SHA256 sums, and the server's and web app's images on ghcr.io. On each machine, put the binaries in `/usr/local/bin` and enable the units in `systemd/`: `psst-relay` carries messages to the server, and `snitch` runs the scripts listed in `/etc/psst/snitch.toml`, such as the ones in `scripts/` (Python, next to `snitch.py`). Read and answer with the CLI:

```sh
psst topics
psst history --level warn
psst questions
psst answer <source> <question> <choice>...
```

Its settings live in `~/.config/psst/cli.toml`: the server's address, the view's name and its key file.
