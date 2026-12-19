#!/usr/bin/env bash
# From the prebuilt archive only. Install to a fresh per-user directory.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
[[ $(uname -sm) == 'Linux x86_64' ]] || { echo 'Requires x86-64 Linux'; exit 1; }
sha256sum --quiet -c SHA256SUMS
base="${XDG_DATA_HOME:-$HOME/.local/share}/finux-qoin"
mkdir -p "$base"
dest=$(mktemp -d "$base/qoin.XXXXXXXX")
cp -a start.sh bin scripts docs README.md LICENSE-* NOTICE* SHA256SUMS "$dest/"
cd "$dest"
sha256sum --quiet -c SHA256SUMS
echo "Installed in $dest"
printf 'Desktop launch command\ncd %q && bash start.sh\n' "$dest"
if [[ ${1:-} == --test ]]; then
  bash scripts/test-transfer.sh
fi
