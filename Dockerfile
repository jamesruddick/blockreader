FROM --platform=$BUILDPLATFORM node:26-slim AS web
WORKDIR /src/web
RUN npm install --global pnpm@12.31.0
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY web ./
RUN pnpm build

FROM rust:1.100-slim-trixie AS app
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY --from=web /src/web/dist ./web/dist
RUN cargo build --release --locked --bin blockreader \
  && mkdir -p /out/data /out/backups \
  && chmod 1777 /out/data /out/backups \
  && cp target/release/blockreader /out/

FROM gcr.io/distroless/cc-debian13:nonroot
# The folders keep their open permissions, so a new volume works with any "user:" setting.
COPY --from=app /out/ /
ENV BLOCKREADER_BLOCKS=/blocks BLOCKREADER_DATA=/data BLOCKREADER_BACKUPS=/backups SQLITE_TMPDIR=/data/tmp
VOLUME /data
EXPOSE 8400
HEALTHCHECK CMD ["/blockreader", "health"]
ENTRYPOINT ["/blockreader"]
