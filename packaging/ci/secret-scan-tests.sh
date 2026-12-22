#!/usr/bin/env bash
# Tries secret-scan.sh on repositories made here, with a made-up key: a secret a change adds is
# found whatever git takes the file for, and one that was there before is a warning.
#
#   packaging/ci/secret-scan-tests.sh
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.org GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.org
# (In two pieces, so that this file has no key in it.)
key="ghp""_a8Kd03mZq7Lw2Xc9Vb4Nt6Rj1Hs5Fy0GpUeT"

commit() { git add -A && git commit -qm "$1"; }
plain() { echo "token = $key" >"$1"; }
with_nul() { printf 'token = %s\n\0\n' "$key" >"$1"; }

# What each case has before the change, and what the change does.
before_clean() { :; }
before_binary() { echo '*.dat binary' >.gitattributes; }
before_leaked() { plain old.txt; }
before_leaked_binary() { before_binary; plain old.dat; }
change_nothing() { echo more >>readme; }
change_text() { plain new.txt; }
change_binary() { plain new.dat; }
change_attribute() { before_binary; plain new.dat; }
change_no_diff() { echo '*.txt -diff' >.gitattributes; plain new.txt; }
change_nul() { with_nul new.txt; }

failed=0
# try <passes|warns|fails> <before> <change>: as on a pull request, whose merge commit is looked at.
try() {
  local want="$1" at="$work/$2-$3" mode got out
  mkdir "$at"
  cd "$at"
  git init -q -b main .
  cp "$here/../../.gitleaks.toml" .
  echo hello >readme
  "before_$2"
  commit before
  git switch -qc change
  "change_$3"
  commit change
  git switch -q main
  git merge -q --no-ff -m merge change
  for mode in dir git; do
    got=fails
    if out="$("$here/secret-scan.sh" "$mode" HEAD^1 2>&1)"; then
      got=passes
      [[ "$out" != *"a secret that was there before this change"* ]] || got=warns
    fi
    if [[ "$got" == "$want" ]]; then
      echo "ok $mode: before $2, change $3: $got"
    else
      echo "::error::secret-scan.sh $mode: before $2, change $3: $got, not $want"
      failed=1
    fi
  done
}

try passes clean nothing
try warns leaked nothing
try warns leaked_binary nothing
try fails clean text
try fails binary binary
try fails clean attribute
try fails clean no_diff
try fails clean nul
try fails leaked nul

# The whole history (the weekly run): a secret that was in a binary file and is gone from the tree.
cd "$work/binary-binary"
git rm -q new.dat
commit gone
if "$here/secret-scan.sh" git >/dev/null 2>&1; then
  echo "::error::secret-scan.sh git: a secret in the history of a binary file wasn't found"
  failed=1
else
  echo "ok git, no base: a secret in the history of a binary file"
fi
exit "$failed"
