# Builds the Hive OS custom-miner package qubiqoin-<version>.tar.gz.
#
# Build context: a clean checkout of the repository root. Use
# integrations/hiveos/build-package.sh, which calls this file.
#
# The miner is compiled against the C library of Ubuntu 20.04 (glibc 2.31),
# so that it starts on every Hive OS image from 20.04 on. The programs of
# the regular Linux packages are built on Debian 12 and need glibc 2.34;
# they would not start there.
#
# The compiler is not downloaded: it is copied from the same pinned official
# Rust image the regular Linux build uses (deploy/docker/Dockerfile). The
# Rust toolchain itself runs on glibc 2.17 and later.
#
# CUDA and OpenCL need nothing at build time. The CUDA kernel is PTX text
# inside the miner; the NVIDIA driver and the OpenCL loader are opened with
# dlopen() when the miner starts on the rig.

ARG RUST_IMAGE=rust:1.98.0-bookworm@sha256:82150a52ec202c1b14d7817e14516c392bb7f5cfebd88f1ed531cb37ebd39922
ARG HIVE_BASE_IMAGE=ubuntu:20.04@sha256:8feb4d8ca5354def3d8fce243717141ce31e2c428701f6682bd2fafe15388214

FROM ${RUST_IMAGE} AS toolchain

FROM ${HIVE_BASE_IMAGE} AS build
ARG CARGO_BUILD_JOBS=
ARG SOURCE_DATE_EPOCH=0
ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    RUSTUP_TOOLCHAIN=1.98.0 \
    CARGO_INCREMENTAL=0 \
    CARGO_TERM_COLOR=never \
    CARGO_NET_RETRY=5 \
    SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH} \
    LC_ALL=C \
    TZ=UTC
RUN set -eu; \
    apt-get update -qq; \
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
        gcc libc6-dev binutils ca-certificates >/dev/null; \
    rm -rf /var/lib/apt/lists/*
COPY --from=toolchain /usr/local/rustup /usr/local/rustup
COPY --from=toolchain /usr/local/cargo /usr/local/cargo

WORKDIR /build
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
COPY apps ./apps
COPY docs ./docs
RUN set -eu; \
    want="$(sed -n 's/^channel *= *"\(.*\)"/\1/p' rust-toolchain.toml)"; \
    have="$(rustc -V | cut -d' ' -f2)"; \
    echo "rust-toolchain.toml pins ${want}; this image has ${have}"; \
    [ "${want}" = "${have}" ]
RUN cargo fetch --locked
RUN set -eu; \
    if [ -n "${CARGO_BUILD_JOBS}" ]; then export CARGO_BUILD_JOBS; else unset CARGO_BUILD_JOBS; fi; \
    cargo build --release --locked --offline -p qubiqoin-miner

# The package: a directory `qubiqoin` with the four Hive OS scripts, the
# miner, its checksum and the licenses.
ARG VERSION
COPY integrations/hiveos/qubiqoin /pkg/qubiqoin
COPY integrations/hiveos/README.md LICENSE-MIT LICENSE-APACHE NOTICE /pkg/qubiqoin/
RUN set -eu; \
    umask 022; \
    P=/pkg/qubiqoin; \
    [ -n "${VERSION:-}" ] || { echo "VERSION is not set" >&2; exit 1; }; \
    cp target/release/qubiqoin-miner "$P/"; \
    got="$("$P/qubiqoin-miner" --version | awk '{print $2}')"; \
    [ "$got" = "$VERSION" ] || { echo "the miner says it is $got, not $VERSION" >&2; exit 1; }; \
    if grep -rl "$(printf '\r')" "$P"/*.sh "$P"/h-manifest.conf; then echo "CR line endings in the package" >&2; exit 1; fi; \
    sed -i "s/^CUSTOM_VERSION=.*/CUSTOM_VERSION=$VERSION/" "$P/h-manifest.conf"; \
    (cd "$P" && sha256sum qubiqoin-miner >qubiqoin-miner.sha256); \
    chmod 755 "$P" "$P"/*.sh "$P/qubiqoin-miner"; \
    chmod 644 "$P/h-manifest.conf" "$P/qubiqoin-miner.sha256" "$P/README.md" "$P/NOTICE" "$P"/LICENSE-*; \
    echo "highest glibc symbol version the miner needs: $(objdump -T "$P/qubiqoin-miner" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -n 1)"; \
    echo "shared libraries:"; objdump -p "$P/qubiqoin-miner" | grep NEEDED; \
    mkdir -p /out; \
    tar --sort=name --format=ustar --owner=0 --group=0 --numeric-owner \
        --mtime="@${SOURCE_DATE_EPOCH}" -C /pkg -cf - qubiqoin | gzip -9n >"/out/qubiqoin-$VERSION.tar.gz"; \
    (cd /out && sha256sum "qubiqoin-$VERSION.tar.gz" >"qubiqoin-$VERSION.tar.gz.sha256" && cat "qubiqoin-$VERSION.tar.gz.sha256"); \
    tar -tzvf "/out/qubiqoin-$VERSION.tar.gz"

FROM scratch AS out
COPY --from=build /out/ /
