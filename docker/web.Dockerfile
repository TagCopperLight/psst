FROM oven/bun:1.4-slim AS ui
WORKDIR /ui
COPY crates/web/ui/package.json crates/web/ui/bun.lock ./
RUN bun install --frozen-lockfile
COPY crates/web/ui ./
RUN bun run build

FROM rust:1-slim-trixie AS build
WORKDIR /src
COPY . .
COPY --from=ui /ui/dist crates/web/ui/dist
RUN cargo build --release --locked -p psst-web

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
RUN useradd --system --uid 10001 psst && mkdir /var/lib/psst-web && chown psst /var/lib/psst-web
COPY --from=build /src/target/release/psst-web /usr/local/bin/psst-web
USER psst
VOLUME /var/lib/psst-web
EXPOSE 8081
HEALTHCHECK --interval=30s --timeout=10s --start-period=30s --retries=3 CMD ["psst-web", "health"]
ENTRYPOINT ["psst-web"]
CMD ["serve"]
