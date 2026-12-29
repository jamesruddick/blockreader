FROM --platform=$BUILDPLATFORM node:26-slim AS web
WORKDIR /src/web
RUN npm install --global pnpm@12.31.0
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY web ./
RUN pnpm build

FROM rust:1.100-slim-trixie AS app
RUN apt-get update \
  && apt-get install --yes --no-install-recommends libdav1d-dev pkg-config fonts-dejavu-core \
  && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY --from=web /src/web/dist ./web/dist
RUN cargo build --release --locked --bin blockreader \
  && mkdir -p /out/data \
  && chmod 1777 /out/data \
  && cp target/release/blockreader /out/ \
  && mkdir -p /out/usr/lib /out/usr/share/fonts \
  && cp -a /usr/lib/*-linux-gnu/libdav1d.so.[0-9]* /out/usr/lib/ \
  && cp -a /usr/share/fonts/truetype/dejavu /out/usr/share/fonts/

FROM gcr.io/distroless/cc-debian13:nonroot
# The folder keeps its open permissions, so a new volume works with any "user:" setting.
COPY --from=app /out/ /
ENV BLOCKREADER_BLOCKS=/blocks BLOCKREADER_DATA=/data SQLITE_TMPDIR=/data/tmp
VOLUME /data
EXPOSE 8400
HEALTHCHECK CMD ["/blockreader", "health"]
ENTRYPOINT ["/blockreader"]
