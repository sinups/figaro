#!/usr/bin/env bash
# Puts a release on GitHub: the page v$version with the files, their checksums and the text.
#
#   scripts/release-github.sh 0.4.0 FOLDER            shows the text and the checksums, publishes nothing
#   scripts/release-github.sh 0.4.0 FOLDER --prerelease  makes the page and the tag, on the commit checked
#                                                     out; "latest" stays the version before
#   scripts/release-github.sh 0.4.0 FOLDER --publish  the same, and it is the latest at once
#
# FOLDER holds Figaro-0.4.0-*.{zip,dmg,exe}. SHA256SUMS.txt and latest.json are written beside them:
# with these the same folder serves the website's /update/ too.
# GITHUB_REPOSITORY names the repository, if not the one of this checkout.
set -euo pipefail
version="${1:-}"; folder="${2:-}"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && -d "$folder" && ( $# == 2 || "${3:-}" == --publish || "${3:-}" == --prerelease ) ]] \
  || { echo "usage: scripts/release-github.sh 0.4.0 FOLDER [--prerelease|--publish]" >&2; exit 2; }
folder="$(cd "$folder" && pwd)"
cd "$(dirname "$0")/.."
head="$(git rev-parse HEAD)"
text="$(mktemp)"; trap 'rm -f "$text"' EXIT
sums() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }

dmg="Figaro-$version-macos-arm64.dmg"; mac="Figaro-$version-macos-arm64.zip"
setup="Figaro-$version-windows-x64-setup.exe"; win="Figaro-$version-windows-x64.zip"
files=("$mac" "$win" "$dmg")
for f in "${files[@]}"; do [[ -s "$folder/$f" ]] || { echo "No $f in $folder" >&2; exit 1; }; done
# the installer is missing when its step failed: the archive goes out without it
if [[ -s "$folder/$setup" ]]; then files+=("$setup"); else setup=""; fi

(cd "$folder" && sums "${files[@]}" > SHA256SUMS.txt)
list="$(printf '"%s",' "${files[@]}")"
printf '{"version":"%s","page":"https://figaro.md/changelog/","files":[%s]}\n' "$version" "${list%,}" > "$folder/latest.json"

repo="${GITHUB_REPOSITORY:-$(gh repo view --json nameWithOwner -q .nameWithOwner)}"
at="https://github.com/$repo/releases/download/v$version"
{
  scripts/changelog.sh --notes "$version"
  printf '\n### Download\n\n| | |\n|---|---|\n'
  printf '| **macOS** 13 or later, Apple silicon | [%s](%s/%s) |\n' "$dmg" "$at" "$dmg"
  if [[ -n "$setup" ]]; then
    printf '| **Windows** 10 or 11, x64 | [%s](%s/%s) |\n' "$setup" "$at" "$setup"
  else
    printf '| **Windows** 10 or 11, x64 | [%s](%s/%s) |\n' "$win" "$at" "$win"
  fi
  printf '\nThe Mac program is signed and notarized by Apple. The Windows one is not signed yet, so SmartScreen warns on its first start. The checksums are in `SHA256SUMS.txt`.\n'
} > "$text"

if [[ $# == 2 ]]; then
  cat "$text" "$folder/SHA256SUMS.txt"
  exit 0
fi
# a draft first: the page is seen only once every file is on it
(cd "$folder" && gh release create "v$version" --repo "$repo" --draft --target "$head" \
  --title "Figaro $version" --notes-file "$text" "${files[@]}" SHA256SUMS.txt)
if [[ "$3" == --prerelease ]]; then
  gh release edit "v$version" --repo "$repo" --draft=false --prerelease
else
  gh release edit "v$version" --repo "$repo" --draft=false --latest
fi
