# syntax=docker/dockerfile:1
FROM rust:1-slim-bookworm AS build
WORKDIR /app

# 의존성만 먼저 빌드해서 캐시한다.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs && touch src/lib.rs \
 && cargo build --release --locked && rm -rf src

COPY src ./src
RUN touch src/main.rs src/lib.rs && cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 app \
 && mkdir /data && chown app /data
COPY --from=build /app/target/release/dueboard /usr/local/bin/dueboard

ARG APP_VERSION=dev
ENV APP_VERSION=${APP_VERSION} \
    DB_PATH=/data/dueboard.db \
    PORT=8080
USER app
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s CMD curl -fsS http://localhost:8080/health || exit 1
CMD ["dueboard"]
