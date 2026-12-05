#!/bin/sh
# Runs lintian on the .deb. Meant for a throw-away Debian container:
#
#   docker run --rm -v <dist-dir>:/dist:ro -v <repo>/deploy/packaging/tests:/t:ro \
#       debian:bookworm sh /t/lintian.sh
#
# Prints every tag lintian reports, including the pedantic and informational
# ones, and the lintian version. Exit status 0 when lintian reports no error
# and no warning.
set -eu
exec 2>&1
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends lintian >/dev/null
. /etc/os-release
echo "lintian $(lintian --version | awk '{print $NF}') on $PRETTY_NAME"
deb=$(ls /dist/qubiqoin_*_amd64.deb)
echo "+ lintian --info --display-info --pedantic --no-tag-display-limit $(basename "$deb")"
set +e
lintian --info --display-info --pedantic --no-tag-display-limit --allow-root "$deb" >/tmp/lintian.out
rc=$?
set -e
# The long explanations are printed once per tag; keep the tag lines here and
# the explanations after them.
echo "--- tags"
grep -E '^[EWIPXO]: ' /tmp/lintian.out || echo "(none)"
echo "--- counts"
for k in E W I P X O; do
	echo "$k: $(grep -c "^$k: " /tmp/lintian.out || true)"
done
echo "--- lintian exit status: $rc"
echo "--- full output"
cat /tmp/lintian.out
if grep -qE '^[EW]: ' /tmp/lintian.out; then exit 1; fi
exit 0
