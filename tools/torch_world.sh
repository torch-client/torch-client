TORCH_WORLD_URL="https://github.com/torch-client/torch-world"
TORCH_WORLD_REV="89f64af49ccd69afcda94113225918a4ddf72259"

find_torch_world() {
  local target="$1"
  local dir="${TORCH_WORLD_DIR:-../torch-world}"
  if [ ! -f "$dir/Cargo.toml" ] && [ -z "${TORCH_WORLD_DIR:-}" ]; then
    dir="target/torch-world"
    if [ "$(git -C "$dir" rev-parse HEAD 2>/dev/null)" != "$TORCH_WORLD_REV" ]; then
      echo "==> fetching the world server library at $TORCH_WORLD_REV"
      rm -rf "$dir"
      mkdir -p "$dir"
      git -C "$dir" init -q
      git -C "$dir" fetch -q --depth 1 "$TORCH_WORLD_URL" "$TORCH_WORLD_REV"
      git -C "$dir" checkout -q FETCH_HEAD
    fi
  elif [ "$(git -C "$dir" rev-parse HEAD 2>/dev/null)" != "$TORCH_WORLD_REV" ] \
    || [ -n "$(git -C "$dir" status --porcelain 2>/dev/null)" ]; then
    echo "note: $dir is not the pinned revision $TORCH_WORLD_REV, or has local changes" >&2
  fi
  [ -f "$dir/Cargo.toml" ] || { echo "singleplayer: no world server library at $dir" >&2; exit 1; }

  local toolchain
  toolchain=$(sed -n -E 's/^channel = "(.*)"/\1/p' "$dir/rust-toolchain.toml")
  if [ -n "${CI:-}" ]; then
    rustup toolchain install --profile minimal "$toolchain" ${target:+--target "$target"}
  fi
  TW_DIR="$dir"
  TW_TOOLCHAIN="$toolchain"
}

build_torch_world() {
  local target="$1" file="$2"
  shift 2
  find_torch_world "$target"
  local dir="$TW_DIR" toolchain="$TW_TOOLCHAIN"
  rustup run "$toolchain" rustc --version >/dev/null 2>&1 || {
    echo "singleplayer: toolchain $toolchain is missing; run: rustup toolchain install $toolchain" >&2
    exit 1
  }
  local target_args=() out="$dir/target/release"
  if [ -n "$target" ]; then
    rustup target list --installed --toolchain "$toolchain" 2>/dev/null | grep -qx "$target" || {
      echo "singleplayer: the $target target is missing; run: rustup target add $target --toolchain $toolchain" >&2
      exit 1
    }
    target_args=(--target "$target")
    out="$dir/target/$target/release"
  fi

  echo "==> cargo +$toolchain -Z trim-paths build --release ${target_args[*]+"${target_args[*]}"} --manifest-path $dir/Cargo.toml"
  CARGO_PROFILE_RELEASE_TRIM_PATHS=all CARGO_PROFILE_RELEASE_STRIP=symbols \
    cargo "+$toolchain" -Z trim-paths build --release ${target_args[@]+"${target_args[@]}"} \
    --manifest-path "$dir/Cargo.toml" "$@"
  TW_LIB="$out/$file"
  [ -f "$TW_LIB" ] || { echo "cargo produced no $TW_LIB" >&2; exit 1; }
}
