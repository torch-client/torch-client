#!/usr/bin/env bash
# Build a local reference/minecraft-<version> tree for the code generators
# (tools/protogen.py, gen_items.py, gen_sound_types.py, ...).
#
# The tree is gitignored: version.json, assets/, data/ from the client jar,
# decompiled net/minecraft sources, and the server's --reports output.
# Nothing from Mojang is committed; everything is downloaded at runtime.
#
# Usage: tools/build_reference.sh <version> [<version>...]   e.g. 26.4 26.3
# Env:   TORCH_REF_WORK  scratch dir for jars/decompiler (default /tmp/torch-reference)
#        TORCH_REF_FORCE=1  rebuild even if the tree already exists
#        VF_JAR          path to a Vineflower jar (default: downloaded 1.12.0)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="${TORCH_REF_WORK:-/tmp/torch-reference}"
VF_VERSION="1.12.0"
VF_JAR="${VF_JAR:-$WORK/vineflower-$VF_VERSION.jar}"
MANIFEST_URL="https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"

mkdir -p "$WORK"
if [ ! -f "$VF_JAR" ]; then
  echo "==> downloading Vineflower $VF_VERSION"
  curl -fL --retry 5 -o "$VF_JAR" \
    "https://github.com/Vineflower/vineflower/releases/download/$VF_VERSION/vineflower-$VF_VERSION.jar"
fi

# Print "<client_url> <client_sha1> <server_url> <server_sha1>" for a version id.
resolve() {
  python3 - "$MANIFEST_URL" "$1" <<'PY'
import json, sys, urllib.request
manifest = json.load(urllib.request.urlopen(sys.argv[1]))
entry = next((v for v in manifest["versions"] if v["id"] == sys.argv[2]), None)
if entry is None:
    sys.exit(f"version {sys.argv[2]} not in Mojang manifest")
data = json.load(urllib.request.urlopen(entry["url"]))
c, s = data["downloads"]["client"], data["downloads"]["server"]
print(c["url"], c["sha1"], s["url"], s["sha1"], data["id"])
PY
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
