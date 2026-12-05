#!/usr/bin/env sh
# Secret scanner for the QUBIQOIN repository. No dependencies beyond git,
# grep, tr and sed.
#
#   tools/secret-scan.sh staged          scan what is about to be committed
#   tools/secret-scan.sh range <A..B>    scan the patches in a commit range
#   tools/secret-scan.sh tree            scan every tracked file (used in CI)
#
# Exit status 0 = clean, 1 = something that looks like a secret was found,
# 2 = the scan could not be done (never reported as clean).
#
# Besides the generic patterns below, an operator can point the scanner at
# local files whose every non-empty line is a forbidden literal string:
#
#   git config --local --add qubiqoin.secretfile /path/outside/the/repo/file
#
# Those files stay outside the repository; only their path is in local config.
# The holder of the release keys points it at the two encrypted key files
# (docs/operations/key-ceremony.md).
#
# What this scanner does about the three gaps of audit finding QBQ-S-7:
#
# 1. Files with NUL bytes are scanned, not skipped. Every file and every patch
#    is read as bytes (grep -a, git --text), and once more with the NUL bytes
#    removed, which turns UTF-16 text (what `>` and Out-File write in Windows
#    PowerShell) into the same characters in one byte each.
# 2. The project's own secrets have patterns: the encrypted key file that
#    `qubiqoin-release keygen` writes, the bare seed it wrote before that, and
#    a recovery phrase saved to a file.
# 3. A commit range is read with `git log -m`, which shows a merge commit
#    against each of its parents, so what was added while resolving a merge
#    is scanned as well.
set -u

mode="${1:-staged}"

# Bytes, not characters: a pattern must mean the same in every locale, and a
# byte that is not valid UTF-8 must not end a match.
LC_ALL=C
export LC_ALL

# Generic patterns (extended regex). Written so that this file does not match
# its own patterns. They are deliberately narrow: a hook that cries wolf on
# ordinary wallet code gets bypassed. Passwords have no reliable shape, so
# those are covered by the literal-string files described above.
#
# The last three are QUBIQOIN's own:
#   - the encrypted secret key file: 448 hexadecimal digits that begin with
#     the format's magic bytes ("QBQSKENC" in hexadecimal). Encrypted, and
#     still never to be committed: a published file can be attacked for ever;
#   - a line that is nothing but 256 hexadecimal digits: the bare 128-byte
#     seed of a release or root key (the key file format before encryption,
#     and what `sign --secret -` reads);
#   - a line that is nothing but 24 lower-case words: a recovery phrase.
# The last two match a whole line only (after an optional "+" of a patch and
# up to three other bytes, for a byte-order mark), so test vectors and prose
# inside code and documents do not match.
patterns='gh[pousr]_[A-Za-z0-9]{36,}
github_pat_[A-Za-z0-9_]{60,}
-----BEGIN [A-Z ]*PRIVATE KEY-----
AKIA[0-9A-Z]{16}
xox[baprs]-[A-Za-z0-9-]{20,}
514251534b454e43[0-9a-f]{432}
^[+]?[^0-9A-Fa-f]{0,3}[0-9A-Fa-f]{256}[[:space:]]*$
^[+]?[^a-z]{0,3}([a-z]{3,8} ){23}[a-z]{3,8}[[:space:]]*$'

# File names that must never be tracked, whatever their content.
forbidden_names='(\.wallet$|\.key$|\.secret$|\.pem$|(^|/)\.env($|\.)|(^|/)id_(rsa|ed25519|ecdsa)$)'

# Removes NUL bytes: UTF-16 text becomes the same text in single bytes.
no_nul() { tr -d '\000'; }

case "$mode" in
  staged)
    content() { git diff --cached --no-color --text -U0 --diff-filter=ACMR | no_nul; }
    names()   { git diff --cached --name-only --diff-filter=ACMR; }
    ;;
  range)
    range="${2:?usage: secret-scan.sh range <A..B>}"
    # Fail closed: a range git cannot read must never be reported as clean.
    if ! git rev-list "$range" >/dev/null 2>&1; then
      echo "secret-scan: cannot read commit range '$range'; refusing to report it clean" >&2
      exit 2
    fi
    # -m: a merge commit is shown against each parent. Without it git prints
    # no patch for a merge, and what a merge adds would pass unseen.
    content() { git log -p -m --no-color --text -U0 "$range" | no_nul; }
    names()   { git log -m --name-only --format= "$range" | sort -u; }
    ;;
  tree)
    names()   { git ls-files; }
    ;;
  *)
    echo "unknown mode: $mode" >&2
    exit 2
    ;;
esac

found=0

bad_names=$(names | grep -E -i "$forbidden_names" || true)
if [ -n "$bad_names" ]; then
  echo "secret-scan: forbidden file name(s):" >&2
  echo "$bad_names" | sed 's/^/  /' >&2
  found=1
fi

# Tree mode: the tracked files that contain NUL bytes (grep -I treats such a
# file as having no match, so -L lists it). They are scanned a second time
# with the NUL bytes removed.
nul_files=
if [ "$mode" = tree ]; then
  nul_files=$(git ls-files -z | xargs -0 grep -I -L -e '' -- 2>/dev/null || true)
fi

# Prints "file:line" for every tracked file that matches the pattern $1, as
# bytes, and "file (NUL bytes removed)" for a file that matches only then.
tree_hits() {
  git ls-files -z | xargs -0 grep -a -H -n -E -e "$1" -- 2>/dev/null | cut -d: -f1,2
  [ -n "$nul_files" ] || return 0
  printf '%s\n' "$nul_files" | while IFS= read -r f; do
    [ -f "$f" ] || continue
    if no_nul < "$f" | grep -a -q -E -e "$1"; then
      echo "$f (NUL bytes removed)"
    fi
  done
}

# Report only the location and the pattern, never the matching text itself.
old_ifs=$IFS
IFS='
'
for p in $patterns; do
  if [ "$mode" = tree ]; then
    hits=$(tree_hits "$p" | sort -u)
  else
    # Only added lines count; for a whole-line pattern the "+" is in the pattern.
    hits=$(content | grep -a -n -E -e "$p" | grep -a -E '^[0-9]+:\+' | cut -d: -f1 | sed 's/^/patch line /')
  fi
  if [ -n "$hits" ]; then
    echo "secret-scan: pattern matched: $p" >&2
    echo "$hits" | head -20 | sed 's/^/  /' >&2
    found=1
  fi
done
IFS=$old_ifs

# Operator-supplied literal strings (never printed).
for f in $(git config --local --get-all qubiqoin.secretfile 2>/dev/null); do
  [ -r "$f" ] || continue
  while IFS= read -r line || [ -n "$line" ]; do
    line=$(printf '%s' "$line" | tr -d '\r')
    [ ${#line} -ge 6 ] || continue
    if [ "$mode" = tree ]; then
      hit=$(git ls-files -z | xargs -0 grep -a -l -F -e "$line" -- 2>/dev/null | head -5)
      if [ -z "$hit" ] && [ -n "$nul_files" ]; then
        hit=$(printf '%s\n' "$nul_files" | while IFS= read -r g; do
          [ -f "$g" ] || continue
          if no_nul < "$g" | grep -a -q -F -e "$line"; then echo "$g"; fi
        done | head -5)
      fi
    else
      hit=$(content | grep -a -c -F -e "$line")
      [ "$hit" = 0 ] && hit=
    fi
    if [ -n "$hit" ]; then
      echo "secret-scan: a literal from a local secret file is present in the content" >&2
      [ "$mode" = tree ] && echo "$hit" | sed 's/^/  /' >&2
      found=1
    fi
  done < "$f"
done

if [ "$found" -ne 0 ]; then
  echo "secret-scan: FAILED. Remove the secret, and rotate it if it was ever pushed." >&2
  exit 1
fi
echo "secret-scan: clean ($mode)"
exit 0
