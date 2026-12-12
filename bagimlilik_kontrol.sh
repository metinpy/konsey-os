#!/bin/bash
# Bağımlılık güvenlik/yama denetimi (SARTNAME G12): RustSec güvenlik duyuruları ve güncel olmayan paketler.
# Kullanım: ./bagimlilik_kontrol.sh   (cargo-audit gerekir: cargo +nightly install cargo-audit --locked)
. ~/.cargo/env
cd "$(dirname "$0")"
echo "== RustSec güvenlik duyuruları (Cargo.lock)"
cargo +nightly audit 2>&1 | tail -40
echo
echo "== Derleyici"
rustc -vV | grep -E "^(release|commit-hash|commit-date)"
echo
echo "== Sabitlenmiş araç zinciri"
grep channel rust-toolchain.toml
