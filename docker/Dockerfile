FROM rust:1-slim-trixie AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p psst-server

FROM debian:trixie-slim
RUN useradd --system --uid 10001 psst && mkdir /var/lib/psst && chown psst /var/lib/psst
COPY --from=build /src/target/release/psst-server /usr/local/bin/psst-server
USER psst
VOLUME /var/lib/psst
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=10s --start-period=30s --retries=3 CMD ["psst-server", "health", "/etc/psst/server.toml"]
ENTRYPOINT ["psst-server", "/etc/psst/server.toml"]
