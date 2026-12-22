#!/usr/bin/env bash
# Looks for secrets with gitleaks: in the files here (`dir`) or in every commit (`git`).
#
#   packaging/ci/secret-scan.sh dir|git [<base>]
#
# With a base, a change is held to the base's exceptions as well as its own, so it can't excuse
# itself: an exception is merged first, and what needs it comes in a later change.
set -euo pipefail

mode="${1:-}"
base="${2:-}"
[[ "$mode" == dir || "$mode" == git ]] || { echo "usage: secret-scan.sh dir|git [<base>]" >&2; exit 2; }

# Exceptions live in .gitleaks.toml alone: not in a comment beside a secret, nor in a list of
# findings to skip.
if [[ -e .gitleaksignore ]]; then
  echo "::error::.gitleaksignore: use .gitleaks.toml"
  exit 1
fi

scan() { gitleaks "$mode" . --config "$1" --ignore-gitleaks-allow --redact --no-banner; }

failed=0
scan .gitleaks.toml || failed=1

if [[ -n "$base" ]]; then
  git rev-parse --quiet --verify "$base^{commit}" >/dev/null || { echo "::error::no commit $base to compare with"; exit 1; }
  if [[ -z "$(git ls-tree "$base" -- .gitleaks.toml)" ]]; then
    echo "::warning file=.gitleaks.toml::the base has no list of exceptions: check each one before merging"
  elif ! git diff --quiet "$base" -- .gitleaks.toml; then
    echo "::warning file=.gitleaks.toml::this change edits what the secret scan passes over: check each exception before merging"
    rules="$(mktemp)"
    trap 'rm -f "$rules"' EXIT
    git show "$base:.gitleaks.toml" >"$rules"
    scan "$rules" || { echo "::error::a secret by the base's exceptions: merge a new exception before what needs it"; failed=1; }
  fi
fi
exit "$failed"
