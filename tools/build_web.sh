#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

HARDEN=0
OPT=0
CHROMEBOOK=0
APPLE=0
HEARTBEAT=
kept=()
for arg in "$@"; do
  case "$arg" in
    --harden) HARDEN=1 ;;
    --opt) OPT=1 ;;
    --chromebook) CHROMEBOOK=1 ;;
    --apple) APPLE=1 ;;
    --heartbeat) HEARTBEAT=web ;;
    --heartbeat=*) HEARTBEAT=${arg#*=} ;;
    *) kept+=("$arg") ;;
  esac
done
set -- ${kept[@]+"${kept[@]}"}

TIMINGS=()
now_ms() {
  local t=${EPOCHREALTIME/[.,]/}
  echo $((t / 1000))
}
STEP_AT=$(now_ms)
mark() {
  local now elapsed
  now=$(now_ms)
  elapsed=$((now - STEP_AT))
  TIMINGS+=("$(printf '%4d.%03ds  %s' $((elapsed / 1000)) $((elapsed % 1000)) "$1")")
  STEP_AT=$now
}

OUT="${OUT:-web-output}"
if (( HARDEN )); then
  NAME="${NAME:-hardened}"
else
  NAME="${NAME:-default}"
fi
SITE="$OUT/$NAME/site"
SYMBOLS="$OUT/$NAME/symbols.txt"
RELEASE_NAME="$OUT/$NAME/release-name.txt"
RELEASE="$(python3 tools/artifact_name.py name web "$@")"

DIST="$OUT/$NAME/.build"
STAGED_SYMBOLS="$OUT/$NAME/.symbols.txt"
rm -rf "$DIST"
mkdir -p "$DIST"
trap 'status=$?; if (( status )); then echo; echo "build failed; $SITE is untouched" >&2; fi' EXIT

TARGET=wasm32-unknown-unknown
PROFILE=web
WASM="target/$TARGET/$PROFILE/torch_client.wasm"

CARGO_DIR="${CARGO_HOME:-$HOME/.cargo}"
REMAP="--remap-path-prefix=$CARGO_DIR=/cargo --remap-path-prefix=$HOME=/home/user"
RUSTC_COMMIT="$(rustc -vV | sed -n 's/^commit-hash: //p')"
if [[ -n "$RUSTC_COMMIT" ]]; then
  REMAP="$REMAP --remap-path-prefix=/rustc/$RUSTC_COMMIT=/rust"
fi
export RUSTFLAGS="${RUSTFLAGS:-} $REMAP"

RING_CC=0
if python3 tools/artifact_name.py has microsoft_web "$@" \
    && [[ -z "${CC_wasm32_unknown_unknown:-}${TARGET_CC:-}" ]]; then
  RING_CC=1
fi
WORLD=0
if python3 tools/artifact_name.py has singleplayer "$@"; then
  WORLD=1
fi
WORLD_CC=
WORLD_AR=
if (( RING_CC || WORLD )); then
  wasm_cc=
  if [[ -n "${WASM_CLANG:-}" ]]; then
    wasm_cc=$(command -v "$WASM_CLANG" || echo "$WASM_CLANG")
    if [[ "${wasm_cc##*/}" == clang++* ]]; then
      wasm_cc="$(dirname "$wasm_cc")/clang${wasm_cc##*/clang++}"
    fi
  elif [[ -n "${WASI_SDK_PATH:-}" ]]; then
    wasm_cc="$WASI_SDK_PATH/bin/clang"
  else
    for name in clang clang-20 clang-19 clang-18 clang-17 clang-16 clang-15; do
      if command -v "$name" >/dev/null 2>&1; then
        wasm_cc=$(command -v "$name")
        break
      fi
    done
    if [[ -z "$wasm_cc" ]]; then
      ndk="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
      if [[ -z "$ndk" ]]; then
        sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
        ndk=$(ls -d "$sdk"/ndk/*/ 2>/dev/null | sort -V | tail -1 || true)
      fi
      if [[ -n "$ndk" ]]; then
        wasm_cc="${ndk%/}/toolchains/llvm/prebuilt/linux-x86_64/bin/clang"
      fi
    fi
  fi
  if [[ -z "$wasm_cc" || ! -x "$wasm_cc" ]] \
      || ! "$wasm_cc" --print-targets 2>/dev/null | grep wasm32 >/dev/null; then
    echo "this build needs a clang with the wasm32 backend for C code (ring, zstd), and none was found${wasm_cc:+ ($wasm_cc is missing or has no wasm32 target)}; set WASM_CLANG to one" >&2
    exit 1
  fi
  wasm_ar="$(dirname "$wasm_cc")/llvm-ar${wasm_cc##*/clang}"
  [[ -x "$wasm_ar" ]] || wasm_ar="$(dirname "$wasm_cc")/llvm-ar"
  [[ -x "$wasm_ar" ]] || wasm_ar=$(command -v llvm-ar || true)
  if [[ -z "$wasm_ar" ]]; then
    echo "this build needs llvm-ar for C code on wasm32, and there is none beside $wasm_cc or on PATH" >&2
    exit 1
  fi
  if (( RING_CC )); then
    export CC_wasm32_unknown_unknown="$wasm_cc" AR_wasm32_unknown_unknown="$wasm_ar"
    echo "==> ring's C for wasm32: $wasm_cc, $wasm_ar"
  fi
  if (( WORLD )); then
    WORLD_CC="$wasm_cc"
    WORLD_AR="$wasm_ar"
  fi
fi

echo "==> cargo rustc --lib --crate-type cdylib --profile $PROFILE --target $TARGET $*"
cargo rustc --lib --crate-type cdylib --profile "$PROFILE" --target "$TARGET" "$@"
mark "cargo"

SEED=0
if python3 tools/artifact_name.py has seed_cracker "$@"; then
  SEED=1
  SEED_LIB=$(cargo metadata --format-version 1 --all-features | python3 -c '
import json, os, sys
pkgs = [p for p in json.load(sys.stdin)["packages"] if p["name"] == "seedcrack"]
if len(pkgs) != 1:
    sys.exit("expected one seedcrack package in cargo metadata, found %d" % len(pkgs))
print(os.path.dirname(pkgs[0]["manifest_path"]))
')
  SEED_CRATE="$SEED_LIB/seedcrack-wasm"
  [ -f "$SEED_CRATE/Cargo.toml" ] || { echo "no seedcrack-wasm in $SEED_LIB" >&2; exit 1; }
  SEED_TARGET="$PWD/target/seedcrack-wasm"
  echo "==> seedcrack-wasm ($SEED_CRATE)"
  cargo build --release --target "$TARGET" --manifest-path "$SEED_CRATE/Cargo.toml" --target-dir "$SEED_TARGET"
  SEED_WASM_OUT="$DIST/seedcrack_wasm.wasm"
  cp "$SEED_TARGET/$TARGET/release/seedcrack_wasm.wasm" "$SEED_WASM_OUT"
  mark "seedcrack-wasm"
fi

WORLD_SHA=
WORLD_GZ=
WORLD_WORKER=
if (( WORLD )); then
  . tools/torch_world.sh
  TORCH_WORLD_DIR="${TORCH_WORLD:-${TORCH_WORLD_DIR:-}}"
  find_torch_world wasm32-wasip1-threads
  WORLD_CRATE="$TW_DIR"
  [ -f "$WORLD_CRATE/Cargo.toml" ] || { echo "no torch-world crate at $WORLD_CRATE; set TORCH_WORLD to its directory" >&2; exit 1; }
  WORLD_TARGET="$PWD/target/torch-world-wasm"
  WORLD_CHANNEL=$(sed -n 's/^channel *= *"\([^"]*\)".*/\1/p' "$WORLD_CRATE/rust-toolchain.toml" 2>/dev/null | head -n1)
  if [[ -z "$WORLD_CHANNEL" ]]; then
    echo "$WORLD_CRATE/rust-toolchain.toml names no channel" >&2
    exit 1
  fi
  WORLD_SYSROOT=$(rustc "+$WORLD_CHANNEL" --print sysroot 2>/dev/null || true)
  if [[ -z "$WORLD_SYSROOT" || ! -d "$WORLD_SYSROOT/lib/rustlib/wasm32-wasip1-threads" ]]; then
    echo "the $WORLD_CHANNEL toolchain has no wasm32-wasip1-threads target; install it with:" >&2
    echo "  rustup target add wasm32-wasip1-threads --toolchain $WORLD_CHANNEL" >&2
    exit 1
  fi
  world_env=(
    "RUSTFLAGS=$RUSTFLAGS --cfg tokio_unstable -C target-feature=+simd128 -C link-arg=--max-memory=2147483648"
    "CC_wasm32_wasip1_threads=$WORLD_CC"
    "CFLAGS_wasm32_wasip1_threads=-matomics -mbulk-memory -mmutable-globals -nostdlibinc"
  )
  if [[ -x "$(dirname "$WORLD_CC")/llvm-ar" ]]; then
    world_env+=("AR_wasm32_wasip1_threads=$(dirname "$WORLD_CC")/llvm-ar")
  else
    world_env+=("AR_wasm32_wasip1_threads=$WORLD_AR")
  fi
  WORLD_SIMDNBT="$PWD/vendor/simdnbt"
  mkdir -p "$WORLD_TARGET"
  cp "$WORLD_CRATE/Cargo.lock" "$WORLD_TARGET/Cargo.lock.kept"
  echo "==> torch-world ($WORLD_CRATE, toolchain $WORLD_CHANNEL)"
  world_status=0
  ( cd "$WORLD_CRATE" && env "${world_env[@]}" cargo build --release --target wasm32-wasip1-threads --target-dir "$WORLD_TARGET" \
      --config "patch.crates-io.simdnbt.path='$WORLD_SIMDNBT'" ) || world_status=$?
  cp "$WORLD_TARGET/Cargo.lock.kept" "$WORLD_CRATE/Cargo.lock"
  if (( world_status )); then
    echo "the torch-world build failed" >&2
    exit "$world_status"
  fi
  cp "$WORLD_TARGET/wasm32-wasip1-threads/release/torch_world.wasm" "$DIST/torch_world.wasm"
  mark "torch-world"
fi

echo "==> wasm-bindgen"
wasm-bindgen --target web --out-dir "$DIST" --out-name torch-client --no-typescript "$WASM"
mark "wasm-bindgen"

if python3 tools/artifact_name.py has asset_download "$@"; then
  echo "==> assets: skipped, this build downloads its own"
else
  echo "==> assets"
  pack_args=(--out "$DIST/assets.bin")
  # Singleplayer sets are keyed by their own version in the archive, so a bundled
  # build packs them from the 26.3 tree; without that tree they stay absent and
  # packed() reports them missing instead of using the 26.4 sets.
  if (( WORLD )) && [[ -d reference/minecraft-26.3/data/minecraft ]]; then
    pack_args+=(--singleplayer-data reference/minecraft-26.3/data/minecraft --singleplayer-version 26.3)
  fi
  python3 tools/pack_assets.py "${pack_args[@]}"
fi

WASM_OUT="$DIST/torch-client_bg.wasm"

WASM_OPT="${WASM_OPT:-wasm-opt}"
if (( ! OPT )); then
  echo "==> wasm-opt: skipped, pass --opt to run it"
elif ! command -v "$WASM_OPT" >/dev/null 2>&1; then
  echo "==> wasm-opt not found; skipping (install binaryen to run it)"
else
  echo "==> $("$WASM_OPT" --version) -O3 -g, from $(command -v "$WASM_OPT")"
  if "$WASM_OPT" -O3 -g "$WASM_OUT" -o "$WASM_OUT.opt"; then
    mv "$WASM_OUT.opt" "$WASM_OUT"
    python3 tools/wasm_repair.py "$WASM_OUT"
  else
    rm -f "$WASM_OUT.opt"
    echo "    wasm-opt failed; shipping the module as cargo left it"
  fi
  if (( SEED )); then
    if "$WASM_OPT" -O3 "$SEED_WASM_OUT" -o "$SEED_WASM_OUT.opt"; then
      mv "$SEED_WASM_OUT.opt" "$SEED_WASM_OUT"
    else
      rm -f "$SEED_WASM_OUT.opt"
      echo "    wasm-opt failed on seedcrack-wasm; shipping it as cargo left it"
    fi
  fi
fi
mark "wasm-opt"

echo "==> shaders"
python3 tools/wgsl_strip.py "$WASM_OUT"
mark "shaders"

echo "==> symbols"
python3 tools/wasm_symbols.py dump "$WASM_OUT" "$STAGED_SYMBOLS"
python3 tools/wasm_symbols.py strip "$WASM_OUT"
if (( SEED )); then
  python3 tools/wasm_symbols.py strip "$SEED_WASM_OUT"
fi
mark "symbols + strip"

if (( HARDEN )); then
  echo "==> scrub"
  python3 tools/wasm_scrub.py "$WASM_OUT"
else
  echo "==> scrub: skipped, pass --harden for a build to publish"
fi
mark "scrub"

echo "==> verify"
python3 tools/wasm_verify.py "$WASM_OUT"
mark "verify"

echo "==> js"
python3 tools/js_strip.py "$DIST/torch-client.js" $(find "$DIST/snippets" -name '*.js' 2>/dev/null)

if [[ -d "$DIST/snippets" ]]; then
  SNIPPET_HASH="$(cd "$DIST/snippets" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -c1-12)"
  mv "$DIST/snippets" "$DIST/.snippets"
  mkdir "$DIST/snippets"
  mv "$DIST/.snippets" "$DIST/snippets/$SNIPPET_HASH"
  sed -i -E "/^import /s#(['\"])\./snippets/#\1./snippets/$SNIPPET_HASH/#g" "$DIST/torch-client.js"
  while IFS= read -r ref; do
    if [[ ! -f "$DIST/$ref" ]]; then
      echo "the glue imports $ref, which is not in the build" >&2
      exit 1
    fi
  done < <(grep -E '^import ' "$DIST/torch-client.js" | grep -oE "\./snippets/[^'\"]+")
fi

GLUE_HASH="$(sha256sum "$DIST/torch-client.js" | cut -c1-12)"
GLUE="torch-client.$GLUE_HASH.js"
mv "$DIST/torch-client.js" "$DIST/$GLUE"
echo "    $GLUE"
mark "js"

echo "==> gzip"
gzip -9 -f "$WASM_OUT"
for f in "$DIST/$GLUE" "$DIST/assets.bin"; do
  if [[ -f "$f" ]]; then
    gzip -9 -k -f "$f"
  fi
done
mark "gzip"

echo "==> name"
MODULE_HASH="$(sha256sum "$WASM_OUT.gz" | cut -c1-12)"
MODULE="torch-client_bg.$MODULE_HASH.wasm.gz"
mv "$WASM_OUT.gz" "$DIST/$MODULE"
echo "    $MODULE"
mark "name"

echo "==> page"
page_args=()
if (( CHROMEBOOK )); then
  page_args+=(--chromebook)
fi
if (( APPLE )); then
  page_args+=(--apple)
fi
if [[ -n "$HEARTBEAT" ]]; then
  page_args+=("--heartbeat=$HEARTBEAT")
fi
python3 tools/minify_page.py ${page_args[@]+"${page_args[@]}"} web/index.html "$DIST/index.html"

sed -i "s/torch-client_bg\.wasm\.gz/$MODULE/" "$DIST/index.html"

if ! grep -q "$MODULE" "$DIST/index.html"; then
  echo "the page does not name $MODULE; the MODULE literal in web/index.html moved" >&2
  exit 1
fi

sed -i "s|\./torch-client\.js|./$GLUE|g" "$DIST/index.html"

if grep -q '\./torch-client\.js' "$DIST/index.html" || ! grep -q "$GLUE" "$DIST/index.html"; then
  echo "the page does not import $GLUE; the glue imports in web/index.html changed" >&2
  exit 1
fi

sed "s|\./torch-client\.js|./$GLUE|" web/worker.js > "$DIST/worker.js"

if ! grep -q "$GLUE" "$DIST/worker.js"; then
  echo "the worker does not import $GLUE; the glue import in web/worker.js changed" >&2
  exit 1
fi

WORKER="worker.$(sha256sum "$DIST/worker.js" | cut -c1-12).js"
mv "$DIST/worker.js" "$DIST/$WORKER"
sed -i "s|\./worker\.js|./$WORKER|g" "$DIST/index.html"

if grep -q '\./worker\.js' "$DIST/index.html" || ! grep -q "$WORKER" "$DIST/index.html"; then
  echo "the page does not name $WORKER; the torchWorker line in web/index.html changed" >&2
  exit 1
fi

if (( SEED )); then
  SEED_WASM="seedcrack_wasm.$(sha256sum "$SEED_WASM_OUT" | cut -c1-12).wasm"
  mv "$SEED_WASM_OUT" "$DIST/$SEED_WASM"
  SEED_WORKER="seed_worker.$(sha256sum web/seed_worker.js | cut -c1-12).js"
  cp web/seed_worker.js "$DIST/$SEED_WORKER"
  sed -i -e "s|\./seedcrack_wasm\.wasm|./$SEED_WASM|g" -e "s|\./seed_worker\.js|./$SEED_WORKER|g" "$DIST/index.html"
  if ! grep -q "$SEED_WASM" "$DIST/index.html" || ! grep -q "$SEED_WORKER" "$DIST/index.html"; then
    echo "the page does not name $SEED_WASM and $SEED_WORKER; the torchSeed lines in web/index.html changed" >&2
    exit 1
  fi
  echo "    $SEED_WORKER, $SEED_WASM"
fi

if (( WORLD )); then
  WORLD_SHA=$(sha256sum "$DIST/torch_world.wasm" | cut -d' ' -f1)
  gzip -9 -f "$DIST/torch_world.wasm"
  WORLD_GZ="torch_world.$(sha256sum "$DIST/torch_world.wasm.gz" | cut -c1-12).wasm.gz"
  mv "$DIST/torch_world.wasm.gz" "$DIST/$WORLD_GZ"
  [[ -f web/world_worker.js ]] || { echo "web/world_worker.js is missing" >&2; exit 1; }
  WORLD_WORKER="world_worker.$(sha256sum web/world_worker.js | cut -c1-12).js"
  cp web/world_worker.js "$DIST/$WORLD_WORKER"
  sed -i -E \
    -e "s#\./world_worker\.js#./$WORLD_WORKER#g" \
    -e "s#\./torch_world\.wasm\.gz#./$WORLD_GZ#g" \
    -e "s#(torchWorldSha256 ?= ?)\"\"#\1\"$WORLD_SHA\"#" \
    "$DIST/index.html"
  if ! grep -q "$WORLD_WORKER" "$DIST/index.html" || ! grep -q "$WORLD_GZ" "$DIST/index.html" || ! grep -q "$WORLD_SHA" "$DIST/index.html"; then
    echo "the page does not name $WORLD_WORKER, $WORLD_GZ and the module hash; the torchWorld lines in web/index.html changed" >&2
    exit 1
  fi
  echo "    $WORLD_WORKER, $WORLD_GZ"
fi

if (( CHROMEBOOK || APPLE )); then
  cp web/chromebook/manifest.webmanifest web/chromebook/icon-*.png "$DIST/"
fi
if (( CHROMEBOOK )); then
  cached=(index.html "$GLUE" "$MODULE" "$WORKER" manifest.webmanifest icon-192.png icon-512.png icon-maskable-512.png)
  if [[ -f "$DIST/assets.bin" ]]; then
    cached+=(assets.bin)
  fi
  if (( SEED )); then
    cached+=("$SEED_WORKER" "$SEED_WASM")
  fi
  if (( WORLD )); then
    cached+=("$WORLD_WORKER")
  fi
  while IFS= read -r f; do
    cached+=("${f#"$DIST/"}")
  done < <(find "$DIST/snippets" -name '*.js' 2>/dev/null | sort)
  cache_name="torch-$( (cd "$DIST" && cat "${cached[@]}") | sha256sum | cut -c1-12)"
  files_list=""
  for f in "${cached[@]}"; do
    [[ "$f" == index.html ]] && f=""
    files_list+="${files_list:+, }\"./$f\""
  done
  sed -e "s|\"@CACHE@\"|\"$cache_name\"|" -e "s|\"@FILES@\"|$files_list|" web/chromebook/sw.js > "$DIST/sw.js"
  if grep -q '@CACHE@\|@FILES@' "$DIST/sw.js"; then
    echo "a placeholder survived in sw.js; the CACHE or FILES line in web/chromebook/sw.js changed" >&2
    exit 1
  fi
  echo "    sw.js caches ${#cached[@]} files as $cache_name"
fi

mark "page"

echo "==> headers"
cat > "$DIST/_headers" <<HEADERS
/*
  Cross-Origin-Opener-Policy: same-origin
  Cross-Origin-Embedder-Policy: credentialless

/$MODULE
  Cache-Control: public, max-age=31536000, immutable

/$GLUE
  Cache-Control: public, max-age=31536000, immutable

/$WORKER
  Cache-Control: public, max-age=31536000, immutable

/index.html
  Cache-Control: no-cache

/snippets/*
  Cache-Control: no-cache

/
  Cache-Control: no-cache
HEADERS
if (( SEED )); then
  cat >> "$DIST/_headers" <<HEADERS

/$SEED_WORKER
  Cache-Control: public, max-age=31536000, immutable

/$SEED_WASM
  Cache-Control: public, max-age=31536000, immutable
HEADERS
fi
if (( WORLD )); then
  cat >> "$DIST/_headers" <<HEADERS

/$WORLD_WORKER
  Cache-Control: public, max-age=31536000, immutable

/$WORLD_GZ
  Cache-Control: public, max-age=31536000, immutable
HEADERS
fi
if (( CHROMEBOOK )); then
  cat >> "$DIST/_headers" <<'HEADERS'

/sw.js
  Cache-Control: no-cache
HEADERS
fi
if (( CHROMEBOOK || APPLE )); then
  cat >> "$DIST/_headers" <<'HEADERS'

/manifest.webmanifest
  Cache-Control: no-cache
HEADERS
fi
mark "headers"

rm -rf "$SITE.previous"
if [[ -d "$SITE" ]]; then
  mv "$SITE" "$SITE.previous"
fi
mv "$DIST" "$SITE"
mv "$STAGED_SYMBOLS" "$SYMBOLS"
echo "$RELEASE" > "$RELEASE_NAME"
rm -rf "$SITE.previous"
DIST="$SITE"

LIMIT=$((25 * 1024 * 1024))
oversize=()
while IFS= read -r -d '' f; do
  (( $(stat -c%s "$f") > LIMIT )) && oversize+=("$f")
done < <(find "$DIST" -type f -print0)
if (( ${#oversize[@]} )); then
  echo
  echo "WARNING: over the 25 MiB per-file limit, this will not deploy to Pages:"
  for f in "${oversize[@]}"; do
    echo "  $(du -h "$f" | cut -f1)  $f"
  done
fi

echo
du -h "$DIST"/* | sort -k2
echo
echo "time:"
printf '  %s\n' "${TIMINGS[@]}"
echo
echo "symbols:   $SYMBOLS   (keep it, do not upload it)"
echo "serve it:  python3 tools/serve_web.py $DIST 8080"
echo "deploy it: upload $DIST as the site root; index.html needs nothing else"
echo "pack it:   python3 tools/pack_single_html.py $DIST   (writes dist/$RELEASE)"
if (( ! HARDEN )); then
  echo "publish:   rebuild with --harden first"
fi
