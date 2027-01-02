#!/usr/bin/env bash
# Developer/release dependency audit. Never reads project cargo-audit config.
set -euo pipefail
umask 077
lock="${1:?absolute Cargo.lock path required}"
[[ "$lock" == /* && -f "$lock" && ! -L "$lock" && "$lock" == "$(realpath -e -- "$lock")" ]] || {
  echo 'Audit requires an existing absolute non-symlink lockfile' >&2
  exit 2
}
tmp="$(mktemp -d)"
trap 'rm -rf -- "$tmp"' EXIT
cd "$tmp"
export CARGO_HOME="$tmp/cargo"
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
mkdir "$CARGO_HOME"
archive=cargo-audit-x86_64-unknown-linux-gnu-v0.23.0.tgz
sha=b77993532b253fcbf550996d7716465ec3d734d4e74e7f87bfb65a19add0fb59
start="$(date +%s)"
curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --max-time 60 --max-filesize 15000000 \
  "https://github.com/rustsec/rustsec/releases/download/cargo-audit/v0.23.0/$archive" -o "$archive"
printf '%s  %s\n' "$sha" "$archive" | sha256sum -c -
tar -xOzf "$archive" cargo-audit-x86_64-unknown-linux-gnu-v0.23.0/cargo-audit > cargo-audit
chmod 700 cargo-audit
version="$(./cargo-audit audit --version)"
[[ "$version" == 'cargo-audit-audit 0.23.0' ]]
printf 'Scanner: %s\nLock SHA-256: ' "$version"
sha256sum "$lock"
printf 'Acquisition: %ss\n' "$(( $(date +%s) - start ))"
set +e
timeout 120 ./cargo-audit audit --file "$lock" --db "$tmp/advisory-db" \
  --url https://github.com/RustSec/advisory-db.git --no-yanked
status=$?
set -e
if [[ -d "$tmp/advisory-db/.git" ]]; then
  git -C "$tmp/advisory-db" log -1 --format='Advisory DB: %H %cI'
fi
printf 'Audit exit: %s; elapsed: %ss\n' "$status" "$(( $(date +%s) - start ))"
exit "$status"
