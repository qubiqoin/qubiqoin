# The QUBIQOIN fuzzing image: a nightly Rust toolchain with cargo-fuzz
# (libFuzzer, AddressSanitizer) and the pinned stable toolchain for the
# smoke harness.
#
# Build (from the repository root):
#   docker build -t qbq-fuzz:1 -f fuzz/docker/Dockerfile fuzz/docker
#
# The image holds no QUBIQOIN source. The sources are mounted read-only at
# /src-ro when a container starts and copied to /work inside it.
FROM debian:bookworm

RUN apt-get update \
 && apt-get install -y --no-install-recommends \
        ca-certificates curl build-essential clang lld llvm pkg-config \
        python3 rsync git \
 && rm -rf /var/lib/apt/lists/*

ENV RUSTUP_HOME=/opt/rustup \
    CARGO_HOME=/opt/cargo \
    PATH=/opt/cargo/bin:$PATH

# The nightly toolchain cargo-fuzz needs. Pin it for a reproducible image:
#   --build-arg NIGHTLY=nightly-2026-12-03
ARG NIGHTLY=nightly
# The stable toolchain of rust-toolchain.toml, for the smoke harness.
ARG STABLE=1.98.0

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o /tmp/rustup-init.sh \
 && sh /tmp/rustup-init.sh -y --no-modify-path --profile minimal --default-toolchain none \
 && rm /tmp/rustup-init.sh \
 && rustup toolchain install "${NIGHTLY}" --profile minimal --component llvm-tools-preview \
 && rustup toolchain install "${STABLE}" --profile minimal \
 && rustup default "${NIGHTLY}" \
 && rustc +"${NIGHTLY}" --version --verbose > /opt/toolchain-nightly.txt \
 && rustc +"${STABLE}" --version --verbose > /opt/toolchain-stable.txt

RUN cargo install cargo-fuzz --locked \
 && cargo fuzz --version > /opt/cargo-fuzz-version.txt

ENV QBQ_NIGHTLY=${NIGHTLY} \
    QBQ_STABLE=${STABLE} \
    CARGO_TARGET_DIR=/target \
    QBQ_FUZZ_NET=1

WORKDIR /work
CMD ["sleep", "infinity"]
