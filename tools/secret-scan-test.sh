#!/usr/bin/env sh
# Tests of tools/secret-scan.sh, in a throwaway repository under a temporary
# directory. Run from anywhere:   sh tools/secret-scan-test.sh
#
# Every "secret" here is made up on the spot from pieces, so that this file
# itself contains nothing the scanner matches. None of them is, or ever was,
# a real credential or key.
#
# The cases are those of audit finding QBQ-S-7
# (docs/audit/2026-12-04-supply-chain.md) and their opposites: what must be
# caught, in every mode, and what must not be mistaken for a secret.
set -u

scanner="$(cd "$(dirname "$0")" && pwd)/secret-scan.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failures=0

# repeat <string> <count>
repeat() {
  i=0
  out=
  while [ "$i" -lt "$2" ]; do
    out="$out$1"
    i=$((i + 1))
  done
  printf '%s' "$out"
}

# Made-up secrets, assembled so that their shape is not in this file.
token="gh""p_$(repeat a 36)"
pem="-----BEGIN OPENSSH PRIVATE"" KEY-----"
seed="$(repeat 5a 128)"
keyfile="51425153""4b454e43$(repeat 0 432)"
phrase="$(repeat 'abandon ' 23)about"
publickey="01$(repeat ab 2656)"

# expect <status> <description> <mode> [range]
expect() {
  want="$1"
  what="$2"
  shift 2
  sh "$scanner" "$@" >"$work/out" 2>&1
  got=$?
  if [ "$got" -ne "$want" ]; then
    echo "FAIL: $what: exit $got, expected $want"
    sed 's/^/      /' "$work/out"
    failures=$((failures + 1))
  else
    echo "ok:   $what"
  fi
  # The scanner names the place, never the secret.
  if grep -q -F -e "$token" -e "$seed" -e "$phrase" "$work/out"; then
    echo "FAIL: $what: the scanner printed the secret"
    failures=$((failures + 1))
  fi
}

utf16() { printf '%s\n' "$1" | iconv -f UTF-8 -t UTF-16; }

if ! command -v iconv >/dev/null 2>&1; then
  echo "FAIL: iconv is needed to make the UTF-16 test files" >&2
  exit 1
fi

repo="$work/repo"
git init -q "$repo"
cd "$repo" || exit 1
git config user.name "secret-scan test"
git config user.email "test@invalid"
git config commit.gpgsign false
git config core.autocrlf false

printf 'nothing secret\n' > readme.txt
git add readme.txt
git commit -q -m base
base=$(git rev-parse HEAD)
expect 0 "a clean repository is clean (tree)" tree

# commit_and_check <description> <file>: the staged file must be caught in
# all three modes; the commit is then taken back.
commit_and_check() {
  label="$1"
  file="$2"
  git add -- "$file"
  expect 1 "$label (staged)" staged
  git commit -q -m "add $file"
  expect 1 "$label (tree)" tree
  expect 1 "$label (range)" range "$base..HEAD"
  git reset -q --hard "$base"
}

# The control of the audit: a plain ASCII token.
printf 'token = %s\n' "$token" > config.txt
commit_and_check "an ASCII token" config.txt

# Gap 1: the same token, and a private key header, in UTF-16 files (what
# Windows PowerShell 5.1 writes with ">" and Out-File).
utf16 "token = $token" > notes.txt
commit_and_check "a token in a UTF-16 file" notes.txt
utf16 "$pem" > id.txt
commit_and_check "a private key header in a UTF-16 file" id.txt
# A token inside a file that is binary for other reasons.
{ printf 'PK\003\004\000\000binary'; printf '%s' "$token"; printf '\000\001\002'; } > archive.bin
commit_and_check "a token inside a binary file" archive.bin

# Gap 2: the project's own secrets under innocent names.
printf '%s\n' "$seed" > build-output.txt
commit_and_check "the bare seed of a release key (256 hexadecimal digits)" build-output.txt
printf '%s\r\n' "$seed" > crlf.txt
commit_and_check "the bare seed with a Windows line end" crlf.txt
utf16 "$seed" > seed16.txt
commit_and_check "the bare seed in a UTF-16 file" seed16.txt
printf '%s\n' "$keyfile" > backup.txt
commit_and_check "an encrypted secret key file" backup.txt
printf '%s\n' "$phrase" > words.txt
commit_and_check "a recovery phrase of 24 words" words.txt
utf16 "$phrase" > words16.txt
commit_and_check "a recovery phrase in a UTF-16 file" words16.txt

# Forbidden names, whatever is in the file.
for name in release.secret main.wallet server.pem id_ed25519 .env deep/dir/x.key; do
  mkdir -p "$(dirname "$name")"
  printf 'harmless\n' > "$name"
  git add -f -- "$name"
  expect 1 "a file named $name (staged)" staged
  git reset -q --hard "$base"
done

# Gap 3: a token that enters through a merge commit.
git checkout -q -b side
printf 'side work\n' > side.txt
git add side.txt
git commit -q -m side
git checkout -q -
printf 'main work\n' > main.txt
git add main.txt
git commit -q -m main
git merge -q --no-ff --no-commit side >/dev/null 2>&1
printf 'token = %s\n' "$token" > merged.txt
git add merged.txt
git commit -q -m "merge side"
expect 1 "a token added by a merge commit (range)" range "$base..HEAD"
expect 1 "a token added by a merge commit (tree)" tree
git reset -q --hard "$base"
git branch -q -D side

# A literal from an operator's secret file, in ASCII and in UTF-16.
printf 'correct horse battery staple\n' > "$work/literals"
git config --local --add qubiqoin.secretfile "$work/literals"
printf 'password: correct horse battery staple\n' > login.txt
commit_and_check "a literal of a local secret file" login.txt
utf16 "password: correct horse battery staple" > login16.txt
commit_and_check "a literal of a local secret file, in UTF-16" login16.txt
git config --local --unset-all qubiqoin.secretfile

# What is not a secret must not be reported, in any mode.
printf '%s\n' "$publickey" > production.pub
printf '{ "seed": "%s", "note": "a test vector inside a document" }\n' "$seed" > vectors.json
printf 'let phrase = "%s";\n' "$phrase" > test.rs
printf 'checksum = "%s"\n' "$(repeat 0f 32)" > lock.txt
printf 'the words of an ordinary sentence that goes on for a while and then stops here\n' > prose.txt
printf '%s\n' "$(repeat 5a 127)" > short.txt
printf '%s\n' "$(repeat 5a 129)" > long.txt
printf '\211PNG\r\n\032\n\000\000\000\rIHDR\000\000' > picture.png
utf16 "ordinary text in UTF-16" > ordinary16.txt
git add production.pub vectors.json test.rs lock.txt prose.txt short.txt long.txt picture.png ordinary16.txt
expect 0 "public keys, test vectors, checksums, prose and pictures are not secrets (staged)" staged
git commit -q -m "ordinary files"
expect 0 "public keys, test vectors, checksums, prose and pictures are not secrets (tree)" tree
expect 0 "public keys, test vectors, checksums, prose and pictures are not secrets (range)" range "$base..HEAD"

# A range that cannot be read is an error, never "clean".
expect 2 "an unreadable range is refused" range "no-such-commit..HEAD"
expect 2 "an unknown mode is refused" everything

if [ "$failures" -ne 0 ]; then
  echo "secret-scan-test: $failures failure(s)"
  exit 1
fi
echo "secret-scan-test: all cases passed"
exit 0
