#!/bin/bash
# Aynı kaynaktan, iki ayrı derleyici adıyla (eski "nightly" ve sabitlenmiş nightly-2026-12-11) iki temiz derleme yapar
# ve çekirdek ELF'lerinin SHA-256'sını karşılaştırır.
. ~/.cargo/env
cd "$(dirname "$0")"
cargo build -p kullanici --release --target x86_64-unknown-none 2>&1 | tail -1
rm -rf /tmp/hedef_a /tmp/hedef_b
echo "A: +nightly (eski ad)"
CARGO_TARGET_DIR=/tmp/hedef_a cargo +nightly build -p kernel --release --target x86_64-unknown-none 2>&1 | tail -1
echo "B: sabit (rust-toolchain.toml)"
CARGO_TARGET_DIR=/tmp/hedef_b cargo build -p kernel --release --target x86_64-unknown-none 2>&1 | tail -1
A=/tmp/hedef_a/x86_64-unknown-none/release/kernel
B=/tmp/hedef_b/x86_64-unknown-none/release/kernel
echo "A $(sha256sum $A | cut -c1-64)  $(stat -c %s $A) bayt"
echo "B $(sha256sum $B | cut -c1-64)  $(stat -c %s $B) bayt"
if cmp -s $A $B; then echo "SONUÇ: BİREBİR AYNI"; else echo "SONUÇ: FARKLI"; fi
