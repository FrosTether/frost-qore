#!/usr/bin/env bash
set -euo pipefail
umask 077
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
[[ -r /etc/os-release ]] || { echo "Cannot detect Linux distribution"; exit 1; }
. /etc/os-release
ram=$(awk '/^MemTotal:/{print int($2/1024)}' /proc/meminfo)
available=$(awk '/^MemAvailable:/{print int($2/1024)}' /proc/meminfo)
disk=$(df -Pm .|awk 'END{print $4}')
printf '%s  %s  RAM %s MiB (%s available)  disk free %s MiB\n' "$PRETTY_NAME" "$(uname -m)" "$ram" "$available" "$disk"
[[ -f Cargo.toml && -f Cargo.lock && -f vendor/RandomX-2.0.1/LICENSE ]] || { echo 'Extract the entire local source ZIP before running this script.'; exit 1; }
if [[ -f SOURCE-SHA256 ]]; then sha256sum -c --quiet SOURCE-SHA256; fi
if [[ $ram -lt 3600 ]]; then echo "Below the 4 GB hardware target. Use light mode."; fi
if [[ "$disk" -lt 4096 ]]; then echo "Free at least 4 GiB for build files"; exit 1; fi
export CARGO_BUILD_JOBS=1
if ((available>5000)); then export CARGO_BUILD_JOBS=2; fi
if [[ ${1:-} == --check ]]; then
  echo 'Local source check only. No package changes.'
  exit 0
fi
mkdir -p logs
log=$(mktemp "$root/logs/bootstrap.XXXXXXXX")
exec > >(tee -a "$log") 2>&1
echo "Build log $log"
if [[ ${1:-} != --existing-tools ]]; then
  case "$ID" in ubuntu|linuxmint|debian) ;; *) echo "Use --existing-tools with preinstalled tools on $ID"; exit 1;; esac
  admin=()
  if ((EUID!=0)); then admin=(sudo); fi
  aptlog=$(mktemp "$root/logs/apt.XXXXXXXX")
  if ! LC_ALL=C "${admin[@]}" apt-get -o APT::Update::Error-Mode=any update 2>&1 | tee "$aptlog"; then
    if grep -Ei '(Err:|failed|error|^E:|^W:).*microsoft|microsoft.*(failed|error|Release file)' "$aptlog"; then
      echo 'Microsoft package source failed validation. Review the URL, release name and signing key above.'
    fi
    echo 'APT failed. No source files or trust settings were changed. Fix the reported repository and retry.'
    exit 1
  fi
  "${admin[@]}" apt-get install -y build-essential cmake pkg-config ca-certificates curl git python3 python3-venv libx11-dev libxkbcommon-dev libwayland-dev libegl1-mesa-dev libvulkan1 mesa-vulkan-drivers alsa-utils
  export PATH="$HOME/.cargo/bin:$PATH"
  if ! command -v rustup >/dev/null; then
    installer=$(mktemp "$root/logs/rustup.XXXXXXXX")
    curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs -o "$installer"
    sh "$installer" -y --profile minimal --default-toolchain none --no-modify-path
  fi
  rustup toolchain install 1.88.0 --profile minimal --component rustfmt,clippy
  export RUSTUP_TOOLCHAIN=1.88.0
fi
for tool in rustc cargo cmake c++ python3; do command -v "$tool"; done
echo "Using owner-authorized local source at $root"
bash scripts/build-linux.sh
bash scripts/test-workspace.sh
echo 'Built QDEV and private QTST. Run bash scripts/test-transfer.sh to mine and spend isolated test funds.'
