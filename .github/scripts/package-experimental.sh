#!/usr/bin/env bash
# Monta o pacote experimental: o binário e o marketplace do plugin, com a mesma versão.
# Uso: package-experimental.sh <binário> <versão> <pasta de saída>
set -euo pipefail

binary=$1 version=$2 out=$3
repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
work=$(mktemp -d)
package=$work/package
mkdir "$package"
trap '(cd "$work" && rm -r ./package) && rmdir "$work"' EXIT

mkdir -p "$package/marketplace/.claude-plugin" "$out"
install -m 755 "$binary" "$package/omhl"
printf '%s\n' "$version" >"$package/VERSION"
cp -R "$repo/plugin" "$package/marketplace/plugin"
# O nome próprio deixa os dois marketplaces registrados ao mesmo tempo.
jq '.name = "oh-my-hexflow-e"' "$repo/.claude-plugin/marketplace.json" \
  >"$package/marketplace/.claude-plugin/marketplace.json"
jq --arg version "$version" '.version = $version' "$repo/plugin/.claude-plugin/plugin.json" \
  >"$package/marketplace/plugin/.claude-plugin/plugin.json"

tar -czf "$out/omhl-experimental.tar.gz" -C "$work" package
(cd "$out" && sha256sum omhl-experimental.tar.gz >omhl-experimental.tar.gz.sha256)
cp "$repo/scripts/omhl-experimental.sh" "$out/"
