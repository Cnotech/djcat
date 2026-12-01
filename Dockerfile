FROM rust:1.100.1-trixie AS build
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM debian:trixie-slim
WORKDIR /app
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && install -d -o 10001 -g 10001 /app/data
COPY --from=build /build/target/release/djcat /usr/local/bin/djcat
USER 10001:10001
EXPOSE 3000
ENTRYPOINT ["/usr/local/bin/djcat"]
CMD ["serve", "/app/config.toml"]
