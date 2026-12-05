#!/bin/sh
# Builds the Linux packages from programs that are already built:
#
#   qubiqoin_<version>_amd64.deb
#   qubiqoin-<version>-linux-x86_64.tar.gz
#   SHA256SUMS
#
#   build-packages.sh <bin-dir> <src-dir> <out-dir> [<geo-dir>]
#
# <bin-dir>  holds qubiqoind and qubiqoin-miner
# <src-dir>  holds Cargo.toml, LICENSE-MIT, LICENSE-APACHE, NOTICE,
#            deploy/packaging and deploy/systemd
# <geo-dir>  may hold dbip-country-lite.csv, the country table of the DNA Map
#            (DB-IP "IP to Country Lite", CC BY 4.0). If it does, the .deb
#            carries it as /usr/share/qubiqoin/geo/dbip-country-lite.csv and
#            the .tar.gz as geo/dbip-country-lite.csv, unmodified.
#
# It runs in the `packager` stage of deploy/docker/Dockerfile (Debian 12
# with dpkg-dev and help2man), never on the host. Every timestamp it writes
# is SOURCE_DATE_EPOCH, every file is owned by root, names are sorted and
# compression is single-threaded, so the same programs give the same
# packages, byte for byte.
set -eu

BIN=${1:?directory with qubiqoind and qubiqoin-miner}
SRC=${2:?source directory}
OUT=${3:?output directory}
PK="$SRC/deploy/packaging"
GEO=
if [ -n "${4:-}" ] && [ -f "$4/dbip-country-lite.csv" ]; then GEO="$4/dbip-country-lite.csv"; fi
GEO_ATTRIBUTION='IP Geolocation by DB-IP (https://db-ip.com)'

: "${SOURCE_DATE_EPOCH:=0}"
export SOURCE_DATE_EPOCH
export LC_ALL=C TZ=UTC
umask 022

MAINTAINER=${QUBIQOIN_DEB_MAINTAINER:-QUBIQOIN <364514518+qubiqoin@users.noreply.github.com>}

die() {
	echo "build-packages: $*" >&2
	exit 1
}

# --- what is being packaged -------------------------------------------------

VERSION=$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' "$SRC/Cargo.toml")
[ -n "$VERSION" ] || die "no version in $SRC/Cargo.toml"
for p in qubiqoind qubiqoin-miner; do
	[ -x "$BIN/$p" ] || die "$BIN/$p is missing"
	got=$("$BIN/$p" --version | awk '{print $2}')
	[ "$got" = "$VERSION" ] || die "$p says it is version '$got', the workspace is $VERSION"
done
[ "$(uname -m)" = x86_64 ] || die "this script packages x86_64 programs only"
[ "$(dpkg --print-architecture)" = amd64 ] || die "not an amd64 system"

# A checkout with Windows line endings would give maintainer scripts that
# do not run.
cr=$(printf '\r')
for f in "$PK"/deb/* "$PK"/tarball/* "$SRC"/deploy/systemd/*; do
	if grep -q "$cr" "$f"; then die "$f has CR line endings"; fi
done

top=$(sed -n '1s/^qubiqoin (\([^)]*\)).*/\1/p' "$PK/deb/changelog")
[ "$top" = "$VERSION" ] || die "deploy/packaging/deb/changelog starts with '$top', not $VERSION: add an entry"

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$OUT"

# --- the .deb -----------------------------------------------------------------

ROOT="$WORK/deb/qubiqoin"
DOC="$ROOT/usr/share/doc/qubiqoin"
MAN="$ROOT/usr/share/man/man1"
mkdir -p "$ROOT/DEBIAN" "$ROOT/usr/bin" "$ROOT/usr/lib/systemd/system" \
	"$ROOT/etc/qubiqoin" "$DOC" "$MAN"

install -m 0755 "$BIN/qubiqoind" "$BIN/qubiqoin-miner" "$ROOT/usr/bin/"
install -m 0644 "$SRC/deploy/systemd/qubiqoind.service" \
	"$SRC/deploy/systemd/qubiqoin-miner.service" \
	"$SRC/deploy/systemd/qubiqoin-update.service" \
	"$SRC/deploy/systemd/qubiqoin-update.timer" "$ROOT/usr/lib/systemd/system/"
install -m 0644 "$PK/deb/qubiqoind.env" "$PK/deb/miner.env" "$ROOT/etc/qubiqoin/"
install -m 0644 "$PK/deb/README.Debian" "$SRC/NOTICE" "$DOC/"
gzip -9n <"$PK/deb/changelog" >"$DOC/changelog.gz"
if [ -n "$GEO" ]; then
	mkdir -p "$ROOT/usr/share/qubiqoin/geo"
	install -m 0644 "$GEO" "$ROOT/usr/share/qubiqoin/geo/"
fi

# The copyright file: the project's two licenses. The MIT text is taken from
# LICENSE-MIT; Apache-2.0 is in /usr/share/common-licenses on Debian.
{
	cat "$PK/deb/copyright.head"
	echo "License: Expat"
	sed -e '1,/^$/d' -e 's/^$/./' -e 's/^/ /' "$SRC/LICENSE-MIT"
	cat <<'EOF'

License: Apache-2.0
 Licensed under the Apache License, Version 2.0 (the "License"); you may
 not use this file except in compliance with the License. You may obtain a
 copy of the License at
 .
     https://www.apache.org/licenses/LICENSE-2.0
 .
 Unless required by applicable law or agreed to in writing, software
 distributed under the License is distributed on an "AS IS" BASIS, WITHOUT
 WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied. See the
 License for the specific language governing permissions and limitations
 under the License.
 .
 On Debian systems, the complete text of the Apache License, Version 2.0
 can be found in /usr/share/common-licenses/Apache-2.0.
EOF
	if [ -n "$GEO" ]; then
		cat <<EOF

Files: usr/share/qubiqoin/geo/dbip-country-lite.csv
Copyright: DB-IP.com (https://db-ip.com)
License: CC-BY-4.0
Comment:
 The DB-IP "IP to Country Lite" database, distributed unmodified. Where
 its data is shown, the attribution is: $GEO_ATTRIBUTION

License: CC-BY-4.0
 Creative Commons Attribution 4.0 International. The licence text is at
 https://creativecommons.org/licenses/by/4.0/legalcode
EOF
	fi
} >"$DOC/copyright"
chmod 0644 "$DOC/copyright" "$DOC/changelog.gz"

# Manual pages from the programs' own --help, so they cannot drift.
help2man --no-info --section 1 --source "QUBIQOIN $VERSION" \
	--name "QUBIQOIN full node (DNA)" --version-string "$VERSION" \
	--output "$WORK/qubiqoind.1" "$ROOT/usr/bin/qubiqoind"
help2man --no-info --section 1 --source "QUBIQOIN $VERSION" \
	--name "QUBIQOIN miner (CPU or GPU)" --version-string "$VERSION" \
	--output "$WORK/qubiqoin-miner.1" "$ROOT/usr/bin/qubiqoin-miner"
gzip -9n <"$WORK/qubiqoind.1" >"$MAN/qubiqoind.1.gz"
gzip -9n <"$WORK/qubiqoin-miner.1" >"$MAN/qubiqoin-miner.1.gz"
chmod 0644 "$MAN"/*.gz

if [ -f "$PK/deb/lintian-overrides" ]; then
	mkdir -p "$ROOT/usr/share/lintian/overrides"
	install -m 0644 "$PK/deb/lintian-overrides" "$ROOT/usr/share/lintian/overrides/qubiqoin"
fi

# Shared-library dependencies, from the programs themselves.
mkdir -p "$WORK/shlibs/debian"
printf 'Source: qubiqoin\n\nPackage: qubiqoin\nArchitecture: amd64\n' >"$WORK/shlibs/debian/control"
SHLIBS=$(cd "$WORK/shlibs" && dpkg-shlibdeps -O \
	-e"$ROOT/usr/bin/qubiqoind" -e"$ROOT/usr/bin/qubiqoin-miner" 2>"$WORK/shlibdeps.log" |
	sed -n 's/^shlibs:Depends=//p')
[ -n "$SHLIBS" ] || {
	cat "$WORK/shlibdeps.log" >&2
	die "dpkg-shlibdeps found no dependencies"
}

SIZE=$(cd "$ROOT" && du -sk --apparent-size usr etc | awk '{s += $1} END {print s}')

cat >"$ROOT/DEBIAN/control" <<EOF
Package: qubiqoin
Version: $VERSION
Architecture: amd64
Maintainer: $MAINTAINER
Installed-Size: $SIZE
Depends: $SHLIBS, adduser
Suggests: ocl-icd-libopencl1
Section: net
Priority: optional
Homepage: https://qubiqoin.com
Description: post-quantum cryptocurrency: full node (DNA) and miner
 QUBIQOIN (QBQ) is a mineable, transparent, post-quantum cryptocurrency
 with its own network. This package contains qubiqoind, the full node of
 the QUBIQOIN Network (a "DNA"), and qubiqoin-miner, the CPU and GPU miner,
 with a systemd unit for each.
 .
 The QUBIQOIN mainnet launched on 2026-12-05; its genesis block is
 35c24199af6d1cb24224ef879f74d78bd8e28cbbc908db5694a7d89c57fd413d.
 The node and miner services are not
 enabled or started when the package is installed. The timer
 qubiqoin-update.timer is: every 15 minutes it installs a newer release
 signed by the project's release key, if there is one, and restarts the
 services that run (see README.Debian to turn it off).
EOF

printf '/etc/qubiqoin/miner.env\n/etc/qubiqoin/qubiqoind.env\n' >"$ROOT/DEBIAN/conffiles"
install -m 0755 "$PK/deb/postinst" "$PK/deb/prerm" "$PK/deb/postrm" "$ROOT/DEBIAN/"
(cd "$ROOT" && find usr -type f | sort | xargs md5sum) >"$ROOT/DEBIAN/md5sums"
chmod 0644 "$ROOT/DEBIAN/control" "$ROOT/DEBIAN/conffiles" "$ROOT/DEBIAN/md5sums"

find "$ROOT" -depth -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
DEB="$OUT/qubiqoin_${VERSION}_amd64.deb"
dpkg-deb --root-owner-group -Zxz --threads-max=1 --build "$ROOT" "$DEB" >/dev/null

# --- the .tar.gz --------------------------------------------------------------

NAME="qubiqoin-$VERSION-linux-x86_64"
T="$WORK/tar/$NAME"
mkdir -p "$T/systemd"
install -m 0755 "$BIN/qubiqoind" "$BIN/qubiqoin-miner" "$T/"
install -m 0644 "$SRC/LICENSE-MIT" "$SRC/LICENSE-APACHE" "$SRC/NOTICE" "$T/"
# README.txt: lines that start with @GEO@ are for a package with the country
# table, lines that start with @NOGEO@ for one without.
if [ -n "$GEO" ]; then keep=GEO drop=NOGEO; else keep=NOGEO drop=GEO; fi
sed -e "s/@VERSION@/$VERSION/g" -e "/^@$drop@/d" -e "s/^@$keep@//" "$PK/tarball/README.txt" >"$T/README.txt"
chmod 0644 "$T/README.txt"
install -m 0644 "$SRC/deploy/systemd/qubiqoind.service" \
	"$SRC/deploy/systemd/qubiqoin-miner.service" \
	"$SRC/deploy/systemd/qubiqoin-update.service" \
	"$SRC/deploy/systemd/qubiqoin-update.timer" "$T/systemd/"
if [ -n "$GEO" ]; then
	mkdir -p "$T/geo"
	install -m 0644 "$GEO" "$T/geo/"
	(cd "$T" && sha256sum qubiqoind qubiqoin-miner geo/dbip-country-lite.csv >SHA256SUMS)
else
	(cd "$T" && sha256sum qubiqoind qubiqoin-miner >SHA256SUMS)
fi
TGZ="$OUT/$NAME.tar.gz"
tar --sort=name --format=ustar --owner=0 --group=0 --numeric-owner \
	--mtime="@$SOURCE_DATE_EPOCH" -C "$WORK/tar" -cf - "$NAME" | gzip -9n >"$TGZ"

# --- checksums ----------------------------------------------------------------

(cd "$OUT" && sha256sum "$(basename "$DEB")" "$(basename "$TGZ")" >SHA256SUMS)
(cd "$BIN" && sha256sum qubiqoind qubiqoin-miner) >"$OUT/SHA256SUMS.binaries"

echo "--- control"
dpkg-deb --info "$DEB"
echo "--- contents"
dpkg-deb --contents "$DEB"
echo "--- tarball"
tar -tzvf "$TGZ"
echo "--- sha256"
cat "$OUT/SHA256SUMS" "$OUT/SHA256SUMS.binaries"
