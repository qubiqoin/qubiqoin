#!/usr/bin/env bash
# Runs inside the qbq-fuzz container. See fuzz/README.md.
#
#   fuzz.sh sync                      copy /src-ro to /work (the sources are mounted read-only)
#   fuzz.sh build                     cargo fuzz build (all targets, nightly, AddressSanitizer)
#   fuzz.sh run <target> <seconds>    one target for a wall-clock time; restarts after a crash
#   fuzz.sh all [jobs]                every target: 1200 s for the critical ones, 300 s for the others
#   fuzz.sh some <seconds> <target>.. the named targets, <seconds> each, in parallel
#   fuzz.sh cmin <target>             minimise the corpus of a target into /out/cmin/<target>
#   fuzz.sh tmin <target> <file>      minimise one crashing input
#   fuzz.sh repro <target> <file>     run one input once
#   fuzz.sh stable [filter..]         the stable smoke harness (toolchain $QBQ_STABLE), network targets included
#   fuzz.sh stats                     the table of all runs so far
#   fuzz.sh reset                     forget corpora, artifacts, logs and statistics
#
# Layout: /src-ro (read-only: git archive of the commit under test, with
# fuzz/ beside it), /work (the copy that is built), /target (cargo target
# directory, a volume), /out (the host's .local/fuzz/out).
#
# The fuzzers do not write to /out directly: it is a Windows directory
# seen through a synchronous network file system, and a fuzzer that writes
# a corpus file or a log line there waits for the host every time (measured:
# 30 executions per second instead of 2,000). They write to $LIVE on the
# volume; every finished run is copied to /out.
set -u
NIGHTLY="${QBQ_NIGHTLY:-nightly}"
STABLE="${QBQ_STABLE:-1.98.0}"
TRIPLE=x86_64-unknown-linux-gnu
BIN="/target/${TRIPLE}/release"
export QBQ_FUZZ_DIR=/work/fuzz QBQ_REPO_DIR=/work QBQ_FUZZ_NET=1
# One fuzzer is one thread of work. The code under test verifies signatures
# on rayon's global pool, which would start a thread per core of the host
# in every fuzzer; eight fuzzers would then spin on far more than the eight
# CPUs the container may use and throttle each other.
export RAYON_NUM_THREADS=1
# Leak detection is off: the fixtures (a node, a chain, a runtime) live in
# statics for the life of the process.
export ASAN_OPTIONS="detect_leaks=0:allocator_may_return_null=1:${ASAN_OPTIONS:-}"
LIVE=/target/out
mkdir -p "${LIVE}/corpus" "${LIVE}/artifacts" "${LIVE}/logs" "${LIVE}/stats" "${LIVE}/cmin" /out

# Copies what a target produced to the host.
publish() {
    local target="$1"
    mkdir -p "/out/corpus/${target}" "/out/artifacts/${target}" /out/logs /out/stats /out/cmin
    rsync -a --delete "${LIVE}/corpus/${target}/" "/out/corpus/${target}/" 2>/dev/null
    rsync -a "${LIVE}/artifacts/${target}/" "/out/artifacts/${target}/" 2>/dev/null
    cp -f "${LIVE}/logs/${target}".*log /out/logs/ 2>/dev/null
    cp -f "${LIVE}/stats/${target}.tsv" /out/stats/ 2>/dev/null
    [ -d "${LIVE}/cmin/${target}" ] && rsync -a --delete "${LIVE}/cmin/${target}/" "/out/cmin/${target}/" 2>/dev/null
    return 0
}

meta() { # name -> "critical needs_net timeout"
    awk -F'\t' -v t="$1" '$1 == t { print $2, $3, $4 }' /work/fuzz/targets.tsv
}

cmd_sync() {
    mkdir -p /work
    rsync -a --delete --exclude '/fuzz/target' --exclude '/target' --exclude '/website' --exclude '/design' /src-ro/ /work/
    echo "synced: commit $(cat /src-ro/.fuzz-commit 2>/dev/null || echo '?')"
}

cmd_build() {
    cd /work/fuzz || exit 1
    cargo "+${NIGHTLY}" fuzz build 2>&1 | tail -n 40
    ls "${BIN}" | grep -c -v '\.' | sed 's/^/binaries: /'
}

# One libFuzzer process until it ends (time is up, or a crash).
one_run() {
    local target="$1" seconds="$2" timeout="$3" log="$4"
    "${BIN}/${target}" \
        "${LIVE}/corpus/${target}" "/work/fuzz/seeds/${target}" \
        -max_total_time="${seconds}" \
        -timeout="${timeout}" \
        -rss_limit_mb=1200 \
        -print_final_stats=1 \
        -artifact_prefix="${LIVE}/artifacts/${target}/" \
        >>"${log}" 2>&1
}

cmd_run() {
    local target="$1" budget="$2"
    local timeout
    timeout="$(meta "${target}" | awk '{ print $3 }')"
    timeout="${timeout:-20}"
    mkdir -p "${LIVE}/corpus/${target}" "${LIVE}/artifacts/${target}"
    local log="${LIVE}/logs/${target}.log"
    local started now left code runs=0 crashes=0
    started="$(date +%s)"
    echo "=== ${target}: ${budget} s from $(date -u +%FT%TZ)" >>"${log}"
    while :; do
        now="$(date +%s)"
        left=$((budget - (now - started)))
        [ "${left}" -le 5 ] && break
        runs=$((runs + 1))
        one_run "${target}" "${left}" "${timeout}" "${log}"
        code=$?
        if [ "${code}" -ne 0 ]; then
            crashes=$((crashes + 1))
            echo "=== ${target}: run ${runs} ended with status ${code} after $(( $(date +%s) - started )) s" >>"${log}"
            # The same input found at once again and again: do not spin.
            [ "${crashes}" -ge 40 ] && break
        fi
    done
    now="$(date +%s)"
    # Totals over all runs of this invocation.
    awk -v t="${target}" -v wall="$((now - started))" -v runs="${runs}" -v crashes="${crashes}" -v from="${started}" '
        /^=== / && $0 ~ ("from ") { seen = 1; execs = 0; cov = ""; ft = ""; corp = ""; next }
        seen && /^stat::number_of_executed_units:/ { execs += $2 }
        seen && /^#[0-9]+/ && / cov: / {
            for (i = 1; i <= NF; i++) { if ($i == "cov:") cov = $(i+1); if ($i == "ft:") ft = $(i+1); if ($i == "corp:") corp = $(i+1) }
        }
        END { printf "%s\t%d\t%d\t%.0f\t%s\t%s\t%s\t%d\t%d\n", t, wall, execs, (wall > 0 ? execs / wall : 0), cov, ft, corp, runs, crashes }
    ' "${log}" >>"${LIVE}/stats/${target}.tsv"
    publish "${target}"
    echo "${target}: $(tail -n 1 "${LIVE}/stats/${target}.tsv")"
}

cmd_all() {
    local jobs="${1:-8}"
    {
        awk -F'\t' '$2 == "1" { print $1, 1200 }' /work/fuzz/targets.tsv
        awk -F'\t' '$2 != "1" { print $1, 300 }' /work/fuzz/targets.tsv
    } | xargs -P "${jobs}" -L 1 bash /work/fuzz/docker/fuzz.sh run
}

cmd_some() {
    local seconds="$1"
    shift
    printf '%s\n' "$@" | xargs -P 8 -I{} bash /work/fuzz/docker/fuzz.sh run {} "${seconds}"
}

cmd_cmin() {
    local target="$1"
    rm -rf "${LIVE}/cmin/${target}"
    mkdir -p "${LIVE}/cmin/${target}"
    # The seeds are not merged in: they are committed beside the corpus.
    "${BIN}/${target}" -merge=1 -timeout=60 -rss_limit_mb=1200 "${LIVE}/cmin/${target}" "${LIVE}/corpus/${target}" \
        >"${LIVE}/logs/${target}.cmin.log" 2>&1
    publish "${target}"
    local before after bytes
    before="$(ls "${LIVE}/corpus/${target}" | wc -l)"
    after="$(ls "${LIVE}/cmin/${target}" | wc -l)"
    bytes="$(cat "${LIVE}/cmin/${target}"/* 2>/dev/null | wc -c)"
    printf '%s\t%s\t%s\t%s\n' "${target}" "${before}" "${after}" "${bytes}" >>"${LIVE}/cmin.tsv"
    cp -f "${LIVE}/cmin.tsv" /out/cmin.tsv
    echo "${target}: ${before} -> ${after} files, ${bytes} bytes"
}

cmd_tmin() {
    local target="$1" file="$2"
    "${BIN}/${target}" -minimize_crash=1 -runs=200000 -max_total_time=120 -timeout=60 \
        -exact_artifact_path="${file}.min" "${file}" 2>&1 | tail -n 5
    ls -l "${file}" "${file}.min" 2>/dev/null
}

cmd_repro() {
    local target="$1" file="$2"
    "${BIN}/${target}" -timeout=120 "${file}" 2>&1 | tail -n 40
}

cmd_stable() {
    cd /work/fuzz || exit 1
    CARGO_TARGET_DIR=/target/stable cargo "+${STABLE}" test --release -p qbq-fuzz-stable -- "$@"
}

cmd_stats() {
    printf 'target\twall_s\texecs\texec_per_s\tcov\tft\tcorpus\truns\tcrashes\n'
    cat "${LIVE}"/stats/*.tsv 2>/dev/null
}

cmd_reset() {
    rm -rf "${LIVE}" /out/corpus /out/artifacts /out/logs /out/stats /out/cmin
    echo reset
}

case "${1:-}" in
    sync) cmd_sync ;;
    build) cmd_build ;;
    run) cmd_run "$2" "$3" ;;
    all) cmd_all "${2:-8}" ;;
    some) shift; cmd_some "$@" ;;
    cmin) cmd_cmin "$2" ;;
    tmin) cmd_tmin "$2" "$3" ;;
    repro) cmd_repro "$2" "$3" ;;
    stable) shift; cmd_stable "$@" ;;
    stats) cmd_stats ;;
    reset) cmd_reset ;;
    publish) publish "$2" ;;
    *) sed -n '2,16p' "$0"; exit 2 ;;
esac
