#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

WINDOWS=0
OBJDUMP=
kept=()
for arg in "$@"; do
  case "$arg" in
    --windows) WINDOWS=1 ;;
    *) kept+=("$arg") ;;
  esac
done
set -- ${kept[@]+"${kept[@]}"}

if (( WINDOWS )); then
  PLATFORM=windows
  TARGET=x86_64-pc-windows-gnu
  EXE=torch-client.exe
  STRIP=x86_64-w64-mingw32-strip
  OBJDUMP=x86_64-w64-mingw32-objdump
  BUILT="target/$TARGET/release/$EXE"
  target_args=(--target "$TARGET")
  TW_FILE=torch_world.dll
elif [ "$(uname -s)" = Darwin ]; then
  case "$(uname -m)" in
    x86_64) PLATFORM=macos-x86_64 ;;
    arm64) PLATFORM=macos-aarch64 ;;
    *) echo "this Mac is $(uname -m); macOS zips are named for x86_64 and arm64" >&2; exit 1 ;;
  esac
  EXE=torch-client
  STRIP=strip
  BUILT="target/release/$EXE"
  target_args=()
  TARGET=
  TW_FILE=libtorch_world.dylib
else
  case "$(uname -m)" in
    x86_64) PLATFORM=linux ;;
    aarch64) PLATFORM=linux-aarch64 ;;
    *) echo "this machine is $(uname -m); Linux zips are named for x86_64 and aarch64" >&2; exit 1 ;;
  esac
  EXE=torch-client
  STRIP=strip
  BUILT="target/release/$EXE"
  target_args=()
  TARGET=
  TW_FILE=libtorch_world.so
fi

SINGLEPLAYER=0
for arg in "$@"; do
  case "$arg" in *singleplayer*) SINGLEPLAYER=1 ;; esac
  case ",${arg// /,}," in *,desktop,*|*,desktop_clickgui,*) SINGLEPLAYER=1 ;; esac
done

for tool in zip "$STRIP" ${OBJDUMP:+"$OBJDUMP"}; do
  command -v "$tool" >/dev/null || { echo "no $tool on PATH" >&2; exit 1; }
done

NAME="$(python3 tools/artifact_name.py name "$PLATFORM" "$@")"

echo "==> cargo build --release --bin torch-client ${target_args[*]+"${target_args[*]}"} $*"
cargo build --release --bin torch-client ${target_args[@]+"${target_args[@]}"} "$@"
[ -f "$BUILT" ] || { echo "cargo produced no $BUILT" >&2; exit 1; }

STAGE="target/package/$PLATFORM"
rm -rf "$STAGE"
mkdir -p "$STAGE" dist
cp "$BUILT" "$STAGE/$EXE"
echo "==> $STRIP"
"$STRIP" "$STAGE/$EXE"
files=("$EXE")
# SteelMC has no 26.4 branch yet; the bundled world library stays opt-in
# (WITH_TORCH_WORLD=1) until it does. Without it the client builds fine and
# singleplayer reports the library missing at runtime.
if [ "$SINGLEPLAYER" = 1 ] && [ -n "${WITH_TORCH_WORLD:-}" ]; then
  . tools/torch_world.sh
  build_torch_world "$TARGET" "$TW_FILE"
  cp "$TW_LIB" "$STAGE/$TW_FILE"
  files+=("$TW_FILE")
fi
if (( WINDOWS )); then
  for f in "${files[@]}"; do
    imports="$("$OBJDUMP" -p "$STAGE/$f")"
    if bad="$(grep -iE 'DLL Name: (libstdc\+\+|libgcc_s|libwinpthread)' <<<"$imports")"; then
      echo "$f imports mingw runtime DLLs that Windows does not have:" >&2
      echo "$bad" >&2
      exit 1
    fi
  done
fi
if [ "$(uname -s)" = Darwin ]; then for f in "${files[@]}"; do codesign -f -s - "$STAGE/$f"; done; fi

OUTPUT="$PWD/dist/$NAME"
rm -f "$OUTPUT"
echo "==> zip"
( cd "$STAGE" && zip -q -9 -X "$OUTPUT" "${files[@]}" )
rm -rf "$STAGE"

echo
ls -lh "dist/$NAME"
if command -v sha256sum >/dev/null; then
  sha256sum "dist/$NAME"
else
  shasum -a 256 "dist/$NAME"
fi
