# The soak test's tools image: the node image of deploy/docker/Dockerfile
# plus the wallet daemon, the command-line wallet, Python 3, the Docker
# command-line client (for the driver only) and the soak helpers.
#
# Build context: the same snapshot of the working tree the node image was
# built from. Needs the two images of deploy/docker/Dockerfile first:
#
#   docker build -f deploy/docker/Dockerfile --target builder -t qbq-soak-builder:1 .
#   docker build -f deploy/docker/Dockerfile --target runtime -t qbq-soak-node:1 .
#   docker build -f tools/devnet/soak/Dockerfile -t qbq-soak-tools:1 .
#
# Never deployed. Devnet only.

ARG BUILDER_IMAGE=qbq-soak-builder:1
ARG NODE_IMAGE=qbq-soak-node:1
ARG DOCKER_CLI_VERSION=28.3.2

FROM ${BUILDER_IMAGE} AS wallets
ARG CARGO_BUILD_JOBS=
RUN set -eu; \
    if [ -n "${CARGO_BUILD_JOBS}" ]; then export CARGO_BUILD_JOBS; else unset CARGO_BUILD_JOBS; fi; \
    cargo build --release --locked --offline -p qubiqoin-walletd -p qubiqoin-wallet-cli; \
    mkdir -p /out; \
    cp target/release/qubiqoin-walletd target/release/qubiqoin-wallet-cli /out/; \
    cd /out; sha256sum qubiqoin-walletd qubiqoin-wallet-cli | tee SHA256SUMS.wallets

FROM ${NODE_IMAGE} AS tools
ARG DOCKER_CLI_VERSION
USER 0:0
RUN set -eu; \
    apt-get update -qq; \
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
        python3 curl ca-certificates tini >/dev/null; \
    curl -fsSL "https://download.docker.com/linux/static/stable/x86_64/docker-${DOCKER_CLI_VERSION}.tgz" \
        | tar -xz -C /tmp docker/docker; \
    install -m 0755 /tmp/docker/docker /usr/local/bin/docker; \
    rm -rf /tmp/docker /var/lib/apt/lists/*
COPY --from=wallets --chown=0:0 --chmod=0755 /out/qubiqoin-walletd /out/qubiqoin-wallet-cli /usr/local/bin/
COPY --from=wallets /out/SHA256SUMS.wallets /usr/local/share/qubiqoin/SHA256SUMS.wallets
COPY tools/devnet /opt/qubiqoin/tools/devnet
COPY tools/refimpl /opt/qubiqoin/tools/refimpl
COPY tools/exchange-sim /opt/qubiqoin/tools/exchange-sim
RUN install -d -o 40333 -g 40333 /work
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
USER 40333:40333
WORKDIR /work
ENTRYPOINT []
CMD ["python3", "/opt/qubiqoin/tools/devnet/soak/txgen.py", "--help"]
