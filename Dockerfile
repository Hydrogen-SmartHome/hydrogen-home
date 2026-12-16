# Hydrogen: one small image with the core, the web UI and the bundled integrations.
#   docker build -t hydrogen .
#   docker run -d --name hydrogen -p 8123:8123 -p 1883:1883 -v hydrogen:/data --restart unless-stopped hydrogen
# For network device discovery (mDNS) use --network host instead of -p.
# Multi-arch (Raspberry Pi 4 / Zero 2 W):
#   docker buildx build --platform linux/amd64,linux/arm64,linux/arm/v7 -t hydrogen .

FROM --platform=$BUILDPLATFORM node:22-bookworm-slim AS web
WORKDIR /src/web
RUN corepack enable && corepack prepare pnpm@12.26.0 --activate
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY web/ ./
RUN pnpm build

FROM rust:1-bookworm AS core
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY core core
COPY marketplace/catalog.json marketplace/catalog.json
COPY sdk sdk
COPY integrations integrations
COPY docs/openapi.json docs/openapi.json
COPY --from=web /src/web/build web/build
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p hydrogen && cp target/release/hydrogen /hydrogen && mkdir /data

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=core /hydrogen /usr/local/bin/hydrogen
COPY --from=core --chown=65532:65532 /data /data
ENV H2_DATA=/data
VOLUME /data
EXPOSE 8123 1883
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s CMD ["/usr/local/bin/hydrogen", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/hydrogen"]
CMD ["--integration", "mqtt-discovery", "--integration", "lan"]
