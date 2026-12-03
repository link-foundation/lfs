#!/usr/bin/env bash
# Each reader opens the host-file and memory images produced by every writer.
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$root"
rust_example=${1:?pass the Rust bindings_conformance example binary}
cli=${2:?pass the lfs binary}
dotnet_dll=${3:?pass the .NET Conformance.dll}
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
fixture=bindings/conformance/fixture.json

run() {
  local language=$1
  shift
  case $language in
    rust) "$rust_example" "$fixture" "$@" ;;
    node) node bindings/conformance/node.mjs "$@" ;;
    dotnet) dotnet "$dotnet_dll" "$fixture" "$@" ;;
  esac
}

for writer in rust node dotnet; do
  run "$writer" write "$temp/$writer.img" "$temp/$writer-memory.img"
  for image in "$temp/$writer.img" "$temp/$writer-memory.img"; do
    "$cli" fsck "$image"
    for reader in rust node dotnet; do
      printf '%s reads %s\n' "$reader" "${image##*/}"
      run "$reader" read "$image"
    done
  done
done
