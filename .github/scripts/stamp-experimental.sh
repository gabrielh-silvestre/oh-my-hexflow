#!/usr/bin/env bash
# Troca a versão do workspace por X.Y.Z-e+<commit curto>, no Cargo.toml e no Cargo.lock, e a imprime.
# Só para o build experimental: ninguém commita o resultado.
set -euo pipefail

current=$(awk '/^\[/ { s = ($0 == "[workspace.package]") } s && /^version = "/ { gsub(/^version = "|"$/, ""); print; exit }' Cargo.toml)
if ! [[ "$current" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "::error::Cargo.toml workspace version is not semver: $current" >&2
  exit 1
fi
version="${current}-e+$(git rev-parse --short=7 HEAD)"

awk -v new="$version" '/^\[/ { s = ($0 == "[workspace.package]") } s && /^version = "/ { print "version = \"" new "\""; next } { print }' Cargo.toml >Cargo.toml.tmp
mv Cargo.toml.tmp Cargo.toml
# No lock, só os membros do workspace não têm `source`.
awk -v old="version = \"$current\"" -v new="version = \"$version\"" \
  'BEGIN { RS = ""; ORS = "\n\n" } !/\nsource = / { sub(old, new) } { print }' Cargo.lock >Cargo.lock.tmp
mv Cargo.lock.tmp Cargo.lock

echo "$version"
