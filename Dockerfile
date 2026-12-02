FROM --platform=$BUILDPLATFORM node:24-bookworm-slim AS frontend
WORKDIR /build/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend ./
RUN npm run build

FROM rust:1.100.1-trixie AS build
WORKDIR /build
COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY --from=frontend /build/frontend/dist ./frontend/dist
RUN cargo build --release --locked

FROM debian:trixie-slim
WORKDIR /app
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && install -d -o 10001 -g 10001 /app/data
COPY --from=build /build/target/release/djcat /usr/local/bin/djcat
COPY frontend/src/components/ui/LICENSE /usr/share/doc/djcat/shadcn-LICENSE
USER 10001:10001
EXPOSE 3000
ENTRYPOINT ["/usr/local/bin/djcat"]
CMD ["serve", "/app/config.toml"]
