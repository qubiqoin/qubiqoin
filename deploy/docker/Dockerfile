# QUBIQOIN: Linux images for the node (qubiqoind, a "DNA") and the miner.
#
# Build context: a clean checkout of the repository root.
#
#   docker build -f deploy/docker/Dockerfile -t qubiqoin:0.1.0 .
#
# Stages (pick one with --target; the default is the runtime image):
#
#   builder   pinned Rust toolchain; the source and the release build stay in
#             it, so the workspace tests can be run inside it
#   runtime   Debian slim, non-root, nothing but the three programs
#   test      runtime plus Python 3 and tools/devnet (the devnet drivers)
#   dist      the Linux packages as plain files; use with
#             --output type=local,dest=<directory>
#
# The default command starts a mainnet node. Mainnet launched on
# 2026-12-05; its genesis block is
# 35c24199af6d1cb24224ef879f74d78bd8e28cbbc908db5694a7d89c57fd413d.
# Devnet examples are at the end of this file and in
# docs/operations/running-a-dna.md.

# Both base images are pinned by the digest of their multi-platform index.
# rust:1.98.0-bookworm as published 2026-08-25; debian:bookworm-slim as
# published 2026-11-23. To move a pin: `docker buildx imagetools inspect <tag>`.
ARG RUST_IMAGE=rust:1.98.0-bookworm@sha256:82150a52ec202c1b14d7817e14516c392bb7f5cfebd88f1ed531cb37ebd39922
ARG RUNTIME_IMAGE=debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e

# ---------------------------------------------------------------- builder --
FROM ${RUST_IMAGE} AS builder

# How many compilations run at once. Empty: one per CPU.
ARG CARGO_BUILD_JOBS=
# Timestamp for everything that would otherwise carry the build time (man
# pages, archive members). The release scripts pass the commit time.
ARG SOURCE_DATE_EPOCH=0

# RUSTUP_TOOLCHAIN makes rustup use the toolchain that is in the image and
# not download the extra components rust-toolchain.toml lists (rustfmt,
# clippy), which a build does not need. The version is checked below.
ENV RUSTUP_TOOLCHAIN=1.98.0 \
    CARGO_INCREMENTAL=0 \
    CARGO_TERM_COLOR=never \
    CARGO_NET_RETRY=5 \
    SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH}

WORKDIR /build

# Only what the workspace needs: the manifests, the crates, the programs and
# docs/ (tests and a few modules read specification vectors from it).
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
COPY apps ./apps
COPY docs ./docs
# The public release keys. With QUBIQOIN_BUILD_NETWORK=mainnet the build
# fails unless both are here (crates/qubiqoin-update/build.rs). The pattern
# is a wildcard so that a context without release-keys/ still builds: the
# node then has no trust root and reports that updates are unavailable.
COPY release-key[s] ./release-keys/
ARG QUBIQOIN_BUILD_NETWORK=
ENV QUBIQOIN_BUILD_NETWORK=${QUBIQOIN_BUILD_NETWORK}

# The image's compiler must be the one the repository pins.
RUN set -eu; \
    want="$(sed -n 's/^channel *= *"\(.*\)"/\1/p' rust-toolchain.toml)"; \
    have="$(rustc -V | cut -d' ' -f2)"; \
    echo "rust-toolchain.toml pins ${want}; this image has ${have}"; \
    [ "${want}" = "${have}" ]

# Every crate in Cargo.lock, so that nothing later needs the network.
RUN cargo fetch --locked

# The miner is built with its default features (cuda, opencl). Neither needs
# a vendor toolkit here: the CUDA kernel is shipped as PTX text inside the
# program, and both the NVIDIA driver and the OpenCL loader are opened with
# dlopen() when the miner starts.
RUN set -eu; \
    if [ -n "${CARGO_BUILD_JOBS}" ]; then export CARGO_BUILD_JOBS; else unset CARGO_BUILD_JOBS; fi; \
    cargo build --release --locked --offline -p qubiqoind -p qubiqoin-miner

# The health probe: one file, standard library only.
COPY deploy/docker/healthcheck.rs /build/deploy/docker/healthcheck.rs
RUN set -eu; \
    mkdir -p /out; \
    rustc --edition 2021 -C opt-level=s -C panic=abort -C codegen-units=1 -C strip=symbols \
        -o /out/qubiqoin-healthcheck deploy/docker/healthcheck.rs; \
    cp target/release/qubiqoind target/release/qubiqoin-miner /out/; \
    cd /out; \
    sha256sum qubiqoind qubiqoin-miner qubiqoin-healthcheck | tee SHA256SUMS.binaries; \
    ./qubiqoind --version; ./qubiqoin-miner --version

# ---------------------------------------------------------------- runtime --
FROM ${RUNTIME_IMAGE} AS runtime

# A fixed, unprivileged user. The entries are written directly instead of
# with useradd so that the layer does not depend on the day it was built.
RUN set -eu; \
    echo 'qubiqoin:x:40333:' >> /etc/group; \
    echo 'qubiqoin:x:40333:40333:QUBIQOIN node:/var/lib/qubiqoin:/usr/sbin/nologin' >> /etc/passwd; \
    install -d -o 40333 -g 40333 -m 0750 /var/lib/qubiqoin

COPY --from=builder --chown=0:0 --chmod=0755 \
    /out/qubiqoind /out/qubiqoin-miner /out/qubiqoin-healthcheck /usr/local/bin/

# The commit the image was built from, when the build passes it.
ARG VCS_REF=unknown
LABEL org.opencontainers.image.title="QUBIQOIN node (DNA) and miner" \
      org.opencontainers.image.description="qubiqoind and qubiqoin-miner, the QUBIQOIN mainnet node (DNA) and miner." \
      org.opencontainers.image.source="https://github.com/qubiqoin/qubiqoin" \
      org.opencontainers.image.url="https://qubiqoin.com" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0" \
      org.opencontainers.image.revision="${VCS_REF}"

# QUBIQOIN_NETWORK and QUBIQOIN_DATA_DIR are the node's own variables:
# `--network` and `--data-dir` read them when the flags are not given.
# NO_COLOR keeps terminal colour codes out of `docker logs`.
ENV QUBIQOIN_NETWORK=mainnet \
    QUBIQOIN_DATA_DIR=/var/lib/qubiqoin \
    NO_COLOR=1

USER 40333:40333
WORKDIR /var/lib/qubiqoin
VOLUME ["/var/lib/qubiqoin"]

# P2P and API ports: mainnet 40333/40334, testnet 41333/41334, devnet 42333/42334.
EXPOSE 40333 40334

# qubiqoind handles SIGTERM itself (it is process 1; there is no shell in
# between): it saves the peer book, closes the database and exits 0.
STOPSIGNAL SIGTERM

# Asks the node's own API on loopback. The probe reads the port from the
# node's command line (--rpc, --network) or from QUBIQOIN_NETWORK.
HEALTHCHECK --interval=30s --timeout=10s --start-period=30s --retries=3 \
    CMD ["qubiqoin-healthcheck"]

ENTRYPOINT ["qubiqoind"]
# A mainnet full node: P2P on 0.0.0.0:40333, the API on the container's
# loopback only.
CMD ["--network", "mainnet"]

# ------------------------------------------------------------------- test --
# The runtime image plus Python 3 and the devnet drivers. Never deployed.
FROM runtime AS test
USER 0:0
RUN set -eu; \
    apt-get update -qq; \
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends python3 >/dev/null; \
    rm -rf /var/lib/apt/lists/*
COPY tools/devnet /opt/qubiqoin/tools/devnet
COPY tools/refimpl /opt/qubiqoin/tools/refimpl
RUN install -d -o 40333 -g 40333 /work
USER 40333:40333
WORKDIR /work
ENTRYPOINT []
CMD ["python3", "/opt/qubiqoin/tools/devnet/smoke.py", "--bin", "/usr/local/bin", "--work", "/work/smoke"]

# --------------------------------------------------------------- packages --
# The country table of the DNA Map (DB-IP "IP to Country Lite", CC BY 4.0),
# which the release build passes as a named build context:
#   --build-context geo=<directory with dbip-country-lite.csv>
# It is never part of the repository. Without it this stage is empty and the
# packages carry no table.
FROM scratch AS geo

# The .deb and the .tar.gz, made from the very same files as the image.
FROM ${RUNTIME_IMAGE} AS packager
ARG SOURCE_DATE_EPOCH=0
ENV SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH}
RUN set -eu; \
    apt-get update -qq; \
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
        dpkg-dev help2man >/dev/null; \
    rm -rf /var/lib/apt/lists/*
WORKDIR /pkg
COPY --from=builder /out/qubiqoind /out/qubiqoin-miner /pkg/bin/
COPY --from=builder /build/Cargo.toml /pkg/src/Cargo.toml
COPY LICENSE-MIT LICENSE-APACHE NOTICE /pkg/src/
COPY deploy/packaging /pkg/src/deploy/packaging
COPY deploy/systemd /pkg/src/deploy/systemd
# A wildcard, so that an empty `geo` copies nothing instead of failing.
COPY --from=geo /dbip-country-lit[e].csv /pkg/geo/
RUN sh /pkg/src/deploy/packaging/build-packages.sh /pkg/bin /pkg/src /dist /pkg/geo

FROM scratch AS dist
COPY --from=packager /dist/ /

# ------------------------------------------------------------------ final --
# The default target is the runtime image.
FROM runtime AS final

# Devnet examples (a private development network; coins have no value):
#
#   docker network create --internal qbq-devnet
#   docker run -d --name qbq-a --network qbq-devnet qubiqoin:0.1.0 \
#       --network devnet --no-seeds --allow-private-peers
#   docker run -d --name qbq-b --network qbq-devnet qubiqoin:0.1.0 \
#       --network devnet --no-seeds --allow-private-peers --peer qbq-a:42333
#   docker exec qbq-b qubiqoin-healthcheck --print /v1/info
#   docker stop qbq-a qbq-b          # SIGTERM: clean stop, exit status 0
#
# A whole four-node devnet with a miner: deploy/docker/compose.devnet.yml.
