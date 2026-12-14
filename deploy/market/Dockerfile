# syntax=docker/dockerfile:1
FROM rust:1.98.0-bookworm@sha256:82150a52ec202c1b14d7817e14516c392bb7f5cfebd88f1ed531cb37ebd39922 AS build
WORKDIR /src
COPY Cargo.lock Cargo.toml rust-toolchain.toml ./
COPY crates ./crates
COPY apps ./apps
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target \
    cargo build -j 5 --release --locked -p qubiqoin-market && cp target/release/qubiqoin-market /qubiqoin-market

FROM scratch
COPY --from=build /qubiqoin-market /qubiqoin-market
