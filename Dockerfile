# syntax=docker/dockerfile:1

FROM rust:1.100-alpine AS build

RUN apk add --no-cache build-base

WORKDIR /src

# Compile dependencies first so source changes do not rebuild the whole tree.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src \
    && echo 'fn main() {}' > src/main.rs \
    && cargo build --release --locked \
    && rm -rf src

COPY src ./src
COPY templates ./templates
COPY static ./static
RUN cargo build --release --locked

FROM alpine:3.22

RUN apk add --no-cache ca-certificates su-exec \
    && addgroup -S -g 10001 imgbored \
    && adduser -S -D -H -u 10001 -G imgbored imgbored

COPY --from=build /src/target/release/imgbored /usr/local/bin/imgbored
COPY docker/entrypoint.sh /entrypoint.sh
RUN chmod +x /entrypoint.sh

ENV BIND_ADDR=0.0.0.0:3000 \
    DATA_DIR=/data \
    RUST_LOG=info

EXPOSE 3000
VOLUME ["/data"]

HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD wget -qO- http://127.0.0.1:3000/healthz || exit 1

ENTRYPOINT ["/entrypoint.sh"]
CMD ["imgbored"]
