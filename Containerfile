# syntax=docker/dockerfile:1@sha256:572cebbc2b15e6f84c077742952674889cb63cd5e9b80abdffcbe587b6f19183
#
# Multi-stage build, run by CI as `docker buildx build -f Containerfile .` for linux/amd64 and
# linux/arm64. Both base images are pinned by digest; Renovate moves tag and digest together. The
# Rust version of the build stage must equal the one of mise.toml (`mise run lint` checks it).

FROM rust:1.101.0-slim-trixie@sha256:80ef3a39857119e38e07dec5b547e64e0834a0454a94786fd3b4addf82d18f97 AS build
WORKDIR /src
# Only what the build needs; add a COPY here (and to .dockerignore) for files embedded at build time.
COPY Cargo.toml Cargo.lock ./
COPY src ./src
# The binary is called `app` by `[[bin]]` in Cargo.toml, whatever the package is called.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --locked --release \
    && install -D target/release/app /out/app

# distroless: no shell, no package manager; glibc, libgcc and CA certificates; user 65532.
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
COPY --from=build /out/app /app
USER 65532:65532
ENTRYPOINT ["/app"]
