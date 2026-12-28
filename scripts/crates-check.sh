#!/bin/zsh
# Checks, before the crates go to crates.io, that they would go and would work. Publishes nothing.
#
#   scripts/crates-check.sh            everything below
#   scripts/crates-check.sh package    only 1 and 2
#   scripts/crates-check.sh install    only 3 (macOS)
#
# 1. The four crates have the program's version: they are published together.
# 2. `cargo publish --dry-run` of figaro-lang, figaro-macperm, figaro-dictation and figaro, in this
#    order, each built from its packaged files alone. Not published yet, the first three are
#    taken from the packages of this run (a workspace in a temporary folder), not from crates.io.
# 3. `cargo install --path app` into a temporary folder, and the program it gives, started once
#    with a temporary home folder, makes a signed ~/Applications/Figaro.app and runs from there;
#    started after another build, it replaces the program inside with the same signature.
#    No clicks and no system prompts: the command run is the engine's self-check.
#
# FIGARO_CHECK_TARGET=DIR keeps the build of 3 there, for the next run.
#
# scripts/crates-publish.sh publishes them.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
what="${1:-all}"
work=$(mktemp -d "${${TMPDIR:-/tmp}%/}/figaro-crates.XXXXXX")
trap '[[ -n "$work" && -d "$work" ]] && rm -rf "$work"' EXIT INT TERM

version_of() { sed -n 's/^version = "\(.*\)"/\1/p' "$root/$1/Cargo.toml" | head -1; }

if [[ "$what" == all || "$what" == package ]]; then
  v=$(version_of app)
  for c in crates/lang crates/macperm crates/dictation; do
    [[ "$(version_of $c)" == "$v" ]] || { echo "$c/Cargo.toml has $(version_of $c), app/Cargo.toml $v: they go out together" >&2; exit 1; }
  done
  bad=$(grep -h 'package = "figaro-' "$root/app/Cargo.toml" "$root"/crates/*/Cargo.toml | grep -v "version = \"$v\"" || true)
  [[ -z "$bad" ]] || { echo "a dependency asks for another version than $v:" >&2; echo "$bad" >&2; exit 1; }
  echo "1. version $v everywhere"

  # what git would give: the files of the repository, and new ones not ignored
  src="$work/src"
  mkdir -p "$src"
  (cd "$root" && git ls-files -z --cached --others --exclude-standard -- app crates CHANGELOG.md CHANGELOG.ru.md LICENSE) |
    (cd "$root" && rsync -a --from0 --files-from=- ./ "$src/")
  cat > "$src/Cargo.toml" <<'TOML'
[workspace]
members = ["crates/lang", "crates/macperm", "crates/dictation", "app"]
resolver = "2"
TOML
  cp "$root/app/Cargo.lock" "$src/Cargo.lock"
  (cd "$src" && CARGO_TARGET_DIR="$work/target" cargo publish --workspace --dry-run --allow-dirty 2>&1) | tee "$work/publish.log" | grep -E '^ *(Packaged|Packaging|Verifying|Uploading|warning: aborting)|^error' || true
  grep -q '^error' "$work/publish.log" && { echo "cargo publish --dry-run failed: see above" >&2; exit 1; }
  for c in figaro-lang figaro-macperm figaro-dictation figaro; do
    grep -q "Uploading $c v$v" "$work/publish.log" || { echo "$c was not checked" >&2; tail -40 "$work/publish.log" >&2; exit 1; }
  done
  echo "2. cargo publish --dry-run passes for figaro-lang, figaro-macperm, figaro-dictation, figaro"
fi

if [[ "$what" == all || "$what" == install ]]; then
  [[ "$(uname)" == Darwin ]] || { echo "3. the app is made on macOS only: skipped"; exit 0; }
  inst="$work/root"
  CARGO_TARGET_DIR="${FIGARO_CHECK_TARGET:-$work/install-target}" cargo install --quiet --locked --path "$root/app" --root "$inst"
  bin="$inst/bin/figaro"
  otool -s __TEXT __info_plist "$bin" | grep -q 'Contents of (__TEXT,__info_plist)' || { echo "no Info.plist inside the program" >&2; exit 1; }
  home="$work/home"
  mkdir -p "$home"
  app="$home/Applications/Figaro.app"
  run() { env -u FIGARO_SIGN_IDENTITY HOME="$home" FIGARO_APPLICATIONS_DIR="$work/no-applications" "$bin" --engine-selftest > "$work/selftest.log" 2> "$work/selftest.err"; }
  run || { echo "the self-check through Figaro.app failed:" >&2; cat "$work/selftest.err" "$work/selftest.log" >&2; exit 1; }
  tail -1 "$work/selftest.log"
  [[ -x "$app/Contents/MacOS/figaro" && -s "$app/Contents/Resources/AppIcon.icns" && -s "$app/Contents/Resources/ru.lproj/InfoPlist.strings" ]] || { echo "Figaro.app is not whole" >&2; ls -R "$app" >&2; exit 1; }
  grep -q "<string>$(version_of app)</string>" "$app/Contents/Info.plist" || { echo "Info.plist has another version" >&2; exit 1; }
  # signed again, the copy differs from the program in its signature only
  [[ "$(head -1 "$app/Contents/Resources/made-from")" == "${bin:A}" ]] || { echo "Figaro.app was not made of the installed program" >&2; exit 1; }
  codesign --verify --deep --strict "$app" || { echo "Figaro.app's signature does not hold" >&2; exit 1; }
  req=$(codesign -d -r- "$app" 2>&1 | grep designated)
  [[ "$req" == *'certificate leaf'* ]] || { echo "not signed with the certificate of this Mac: $req" >&2; exit 1; }
  echo "3. $(head -1 "$work/selftest.err")"
  # started again: nothing is made; after another build: the same signature, the new program
  made=$(stat -f %m "$app/Contents/MacOS/figaro")
  sleep 1
  run
  [[ "$(stat -f %m "$app/Contents/MacOS/figaro")" == "$made" ]] || { echo "Figaro.app was made again for the same program" >&2; exit 1; }
  touch "$bin"
  run || { echo "the self-check after another build failed:" >&2; cat "$work/selftest.err" >&2; exit 1; }
  [[ "$(stat -f %m "$app/Contents/MacOS/figaro")" != "$made" ]] || { echo "a newer program did not replace the one in Figaro.app" >&2; exit 1; }
  codesign --verify --deep --strict "$app" || { echo "Figaro.app's signature does not hold after the update" >&2; exit 1; }
  [[ "$(codesign -d -r- "$app" 2>&1 | grep designated)" == "$req" ]] || { echo "the signature changed: permissions would be lost" >&2; exit 1; }
  echo "   a newer program replaces the one in Figaro.app with the same signature: $req"
fi
