#!/usr/bin/env bash
# Build a local reference/minecraft-<version> tree for the code generators
# (tools/protogen.py, gen_items.py, gen_sound_types.py, ...).
#
# The tree is gitignored: version.json, assets/, data/ from the client jar,
# decompiled net/minecraft sources, and the server's --reports output.
# Nothing from Mojang is committed; everything is downloaded at runtime.
#
# Usage: tools/build_reference.sh [--vf-jar <path>] <version> [<version>...]   e.g. 26.4 26.3
# Env:   TORCH_REF_WORK  scratch dir for jars/decompiler (default /tmp/torch-reference)
#        TORCH_REF_FORCE=1  rebuild even if the tree already exists
#        VINEFLOWER_JAR  path to a Vineflower jar (required unless --vf-jar is given)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="${TORCH_REF_WORK:-/tmp/torch-reference}"
VF_JAR="${VINEFLOWER_JAR:-${VF_JAR:-}}"
MANIFEST_URL="https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"

while [ "$#" -gt 0 ]; do
  case "$1" in
    --vf-jar)
      [ "$#" -ge 2 ] || { echo "error: --vf-jar requires a path" >&2; exit 1; }
      VF_JAR="$2"
      shift 2
      ;;
    --vf-jar=*) VF_JAR="${1#--vf-jar=}"; shift ;;
    *) break ;;
  esac
done

if [ ! -f "$VF_JAR" ]; then
  echo "error: Vineflower jar not found (VINEFLOWER_JAR='${VF_JAR:-}'): set VINEFLOWER_JAR or pass --vf-jar <path>" >&2
  echo "get a Vineflower jar from https://github.com/Vineflower/vineflower/releases" >&2
  exit 1
fi

mkdir -p "$WORK"

resolve() {
  python3 "$ROOT/tools/mc_assets.py" resolve "$1" "$MANIFEST_URL"
}

fetch() { # url dest sha1
  if [ -f "$2" ] && [ "$(sha1sum "$2" | cut -d' ' -f1)" = "$3" ]; then
    return
  fi
  echo "==> downloading $2"
  curl -fL --retry 5 -o "$2.tmp" "$1"
  [ "$(sha1sum "$2.tmp" | cut -d' ' -f1)" = "$3" ] || { echo "sha1 mismatch for $2" >&2; exit 1; }
  mv "$2.tmp" "$2"
}

for ver in "$@"; do
  dest="$ROOT/reference/minecraft-$ver"
  if [ -f "$dest/version.json" ] && [ -f "$dest/generated/reports/registries.json" ] \
     && [ -z "${TORCH_REF_FORCE:-}" ]; then
    echo "==> $dest already built (TORCH_REF_FORCE=1 to rebuild)"
    continue
  fi
  read -r client_url client_sha server_url server_sha vid <<<"$(resolve "$ver")"
  [ "$vid" = "$ver" ]
  vwork="$WORK/$ver"
  mkdir -p "$vwork/classes" "$dest/generated/reports"

  fetch "$client_url" "$vwork/client.jar" "$client_sha"
  fetch "$server_url" "$vwork/server.jar" "$server_sha"

  echo "==> $ver: assets/data/version.json from client jar"
  unzip -q -o "$vwork/client.jar" -d "$dest" -x 'net/*' 'com/*' 'META-INF/*'

  echo "==> $ver: decompiling net/minecraft"
  rm -rf "$vwork/classes" "$vwork/dec"
  mkdir -p "$vwork/classes"
  unzip -q -o "$vwork/client.jar" 'net/minecraft/*' -d "$vwork/classes"
  java -Xmx5G -jar "$VF_JAR" --folder --thread-count="$(nproc)" --log-level=warn \
    "$vwork/classes" "$vwork/dec"
  rm -rf "$dest/net"
  mv "$vwork/dec/net" "$dest/net"

  echo "==> $ver: server reports"
  rm -rf "$vwork/gen"
  (cd "$vwork" && java -DbundlerMainClass=net.minecraft.data.Main -jar "$vwork/server.jar" \
    --reports --output "$vwork/gen" >/dev/null 2>&1)
  cp "$vwork/gen/reports"/{registries,blocks,packets,commands}.json "$dest/generated/reports/"

  proto="$(python3 -c "import json;print(json.load(open('$dest/version.json'))['protocol_version'])")"
  njava="$(find "$dest/net" -name '*.java' | wc -l)"
  echo "==> $ver done: protocol $proto, $njava java files -> $dest"
done
