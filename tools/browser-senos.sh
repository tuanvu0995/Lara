#!/bin/sh
# Builds Lara, the browser window, as a program that MeoOS runs: a static-PIE Linux program for ARM64 or x86-64
# (docs/browser.md). Needs rustup's target <arch>-unknown-linux-musl and the <arch>-elf cross compiler.
# Usage: tools/browser-senos.sh <output directory> [aarch64|x86_64]
set -e
out=${1:?usage: tools/browser-senos.sh <output directory> [aarch64|x86_64]}
arch=${2:-aarch64}
root=$(cd "$(dirname "$0")/.." && pwd)
target=$arch-unknown-linux-musl
export CC="${CC:-$arch-elf-gcc}" AR="${AR:-$arch-elf-ar}"
PATH="$HOME/.cargo/bin:$PATH"
crt=$(rustc --print target-libdir --target $target)/self-contained
# Rust does not make static-PIE programs for this target by itself, so musl's start file for them is named
# (as tools/proc-test.py does).
CARGO_ENCODED_RUSTFLAGS=$(printf '%s\037' -C linker=rust-lld -C relocation-model=pie -C link-self-contained=no \
    -C link-arg=-pie -C link-arg=--no-dynamic-linker -C "link-arg=$crt/rcrt1.o" -C "link-arg=$crt/crti.o" \
    -C "link-arg=$crt/crtn.o" -L "$crt")
export CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS%?}"
mkdir -p "$out"
CARGO_TARGET_DIR="$(cd "$out" && pwd)" nice cargo build -j2 --release --features senos --target $target \
    --manifest-path "$root/rust/browser/Cargo.toml"
ls -l "$out/$target/release/lara"
