#!/usr/bin/env bash
# Package the Rust cdylibs and Wasm from a single crate version.
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
native=$(cd "${1:?pass the directory containing runtimes/}" && pwd)
wasm=${2:?pass a path to links_fs.wasm}
mkdir -p "${3:?pass a package output directory}"
output=$(cd "$3" && pwd)
version=$(cargo metadata --manifest-path "$root/Cargo.toml" --locked --no-deps --format-version 1 |
  node -e 'console.log(JSON.parse(require("node:fs").readFileSync(0)).packages[0].version)')

if [[ -n ${RELEASE_VERSION:-} && $version != "$RELEASE_VERSION" ]]; then
  echo "Release version $RELEASE_VERSION does not match Cargo version $version" >&2
  exit 1
fi

for runtime in linux-x64 linux-arm64 osx-x64 osx-arm64 win-x64; do
  case $runtime in
    linux-*) library=liblinks_fs.so ;;
    osx-*) library=liblinks_fs.dylib ;;
    win-*) library=links_fs.dll ;;
  esac
  path="$native/runtimes/$runtime/native/$library"
  if [[ ! -s $path ]]; then
    echo "Missing native runtime $path" >&2
    exit 1
  fi
done

staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
cp "$root/bindings/js/"{index.mjs,node.mjs,package.json} "$staging/"
cp "$root/bindings/"{README.md,abi.md,links_fs.h} "$staging/"
cp "$root/LICENSE" "$staging/LICENSE"
cp "$wasm" "$staging/links_fs.wasm"
cp -R "$native/runtimes" "$staging/runtimes"
(
  cd "$staging"
  npm pkg set "version=$version"
  npm pack --pack-destination "$output"
)
dotnet pack "$root/bindings/dotnet/LinksFs" --configuration Release \
  -p:PackageVersion="$version" -p:NativeRoot="$native" --output "$output"
