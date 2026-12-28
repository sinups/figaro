#!/usr/bin/env bash
# Publishes the four crates of the version in app/Cargo.toml to crates.io, each once the ones it
# needs are there. A crate that is there already is left out, so a run cut short can be repeated.
# A version on crates.io cannot be replaced or deleted. scripts/crates-check.sh tries it without
# publishing; the release workflow runs this one (app/README.md, “Releases”).
set -euo pipefail
cd "$(dirname "$0")/.."
version="$(sed -n 's/^version = "\(.*\)"/\1/p' app/Cargo.toml | head -1)"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "app/Cargo.toml says version '$version'" >&2; exit 1; }
for c in lang:crates/lang macperm:crates/macperm dictation:crates/dictation :app; do
  name="figaro${c%%:*}"; [[ "$name" == figaro ]] || name="figaro-${c%%:*}"
  # the index cargo itself reads: /fi/ga/NAME, a line of JSON for each version
  answer="$(curl -sS --retry 3 -w '\n%{http_code}' "https://index.crates.io/fi/ga/$name")"
  case "${answer##*$'\n'}" in
    200) if grep -qF "\"vers\":\"$version\"" <<< "$answer"; then echo "$name $version is there already"; continue; fi ;;
    404) ;;
    *) echo "crates.io did not answer about $name" >&2; exit 1 ;;
  esac
  # the libraries' own lock files get the new version here, which cargo calls a changed folder
  if [[ "$name" == figaro ]]; then (cd app && cargo publish --locked --allow-dirty)
  else (cd "${c#*:}" && cargo publish --allow-dirty); fi
done
