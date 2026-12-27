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
# A package's app.elf must be ET_EXEC (MeoOS kernel/pkg_format.c, pkg_check_elf), so a fixed-address program is
# made for it, linked at MeoOS's USER_BASE (arch/*/arch.h); PIE=1 makes a static-PIE program instead, for a test
# disk.
# musl's crt1.o reaches _DYNAMIC (unused when static) PC-relative; 0 is too far from 4 GB, so it is named there.
case $arch in aarch64) base=0x100000000 extra=--defsym=_DYNAMIC=$base;; *) base=0x400000 extra=-static;; esac
if [ "${PIE:-}" = 1 ]; then
    CARGO_ENCODED_RUSTFLAGS=$(printf '%s\037' -C linker=rust-lld -C relocation-model=pie -C link-self-contained=no \
        -C link-arg=-pie -C link-arg=--no-dynamic-linker -C "link-arg=$crt/rcrt1.o" -C "link-arg=$crt/crti.o" \
        -C "link-arg=$crt/crtn.o" -L "$crt")
else
    CARGO_ENCODED_RUSTFLAGS=$(printf '%s\037' -C linker=rust-lld -C relocation-model=static -C link-self-contained=no \
        -C link-arg=-static -C link-arg=-no-pie -C "link-arg=--image-base=$base" -C "link-arg=$extra" -C "link-arg=$crt/crt1.o" -C "link-arg=$crt/crti.o" \
        -C "link-arg=$crt/crtn.o" -L "$crt")
fi
export CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS%?}"
mkdir -p "$out"
features=senos
[ "${GPU:-}" = 1 ] && features=senos,gpu
CARGO_TARGET_DIR="$(cd "$out" && pwd)" nice cargo build -j2 --release --features "$features" --target $target \
    --manifest-path "$root/rust/browser/Cargo.toml"
ls -l "$out/$target/release/lara"
