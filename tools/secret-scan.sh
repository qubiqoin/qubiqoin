#!/usr/bin/env sh
# Secret scanner for the QUBIQOIN repository. No dependencies beyond git + grep.
#
#   tools/secret-scan.sh staged          scan what is about to be committed
#   tools/secret-scan.sh range <A..B>    scan the patches in a commit range
#   tools/secret-scan.sh tree            scan every tracked file (used in CI)
#
# Exit status 0 = clean, 1 = something that looks like a secret was found.
#
# Besides the generic patterns below, an operator can point the scanner at
# local files whose every non-empty line is a forbidden literal string:
#
#   git config --local --add qubiqoin.secretfile /path/outside/the/repo/file
#
# Those files stay outside the repository; only their path is in local config.
set -u

mode="${1:-staged}"

# Generic patterns (extended regex). Written so that this file does not match
# its own patterns. They are deliberately narrow: a hook that cries wolf on
# ordinary wallet code gets bypassed. Passwords have no reliable shape, so
# those are covered by the literal-string files described above.
patterns='gh[pousr]_[A-Za-z0-9]{36,}
github_pat_[A-Za-z0-9_]{60,}
-----BEGIN [A-Z ]*PRIVATE KEY-----
AKIA[0-9A-Z]{16}
xox[baprs]-[A-Za-z0-9-]{20,}'

# File names that must never be tracked, whatever their content.
forbidden_names='(\.wallet$|\.key$|\.secret$|\.pem$|(^|/)\.env($|\.)|(^|/)id_(rsa|ed25519|ecdsa)$)'

case "$mode" in
  staged)
    content() { git diff --cached --no-color -U0 --diff-filter=ACMR; }
    names()   { git diff --cached --name-only --diff-filter=ACMR; }
    ;;
  range)
    range="${2:?usage: secret-scan.sh range <A..B>}"
    # Fail closed: a range git cannot read must never be reported as clean.
    if ! git rev-list "$range" >/dev/null 2>&1; then
      echo "secret-scan: cannot read commit range '$range'; refusing to report it clean" >&2
      exit 2
    fi
    content() { git log -p --no-color -U0 "$range"; }
    names()   { git log --name-only --format= "$range" | sort -u; }
    ;;
  tree)
    content() { git ls-files -z | xargs -0 grep -I -H -n -E -e "$1" -- 2>/dev/null; }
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

# Report only the location and the pattern, never the matching text itself.
old_ifs=$IFS
IFS='
'
for p in $patterns; do
  if [ "$mode" = tree ]; then
    hits=$(content "$p" | cut -d: -f1,2 | sort -u)
  else
    hits=$(content | grep -n -E -e "$p" | grep -E '^[0-9]+:\+' | cut -d: -f1 | sed 's/^/patch line /')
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
      hit=$(git ls-files -z | xargs -0 grep -I -l -F -e "$line" -- 2>/dev/null | head -5)
    else
      hit=$(content | grep -c -F -e "$line")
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
