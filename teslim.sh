#!/bin/bash
# Son imajları üretir ve Windows klasörüne kopyalar (kullanıcı USB'ye KENDİSİ yazar). SHA-256 değerlerini basar.
set -e
. ~/.cargo/env
cd "$(dirname "$0")"
cargo build -p kullanici --release --target x86_64-unknown-none 2>&1 | tail -1 | cut -c1-80
cargo build -p kernel --release --target x86_64-unknown-none 2>&1 | grep -E "^error|Finished"
echo "çekirdek SHA-256: $(sha256sum target/x86_64-unknown-none/release/kernel | cut -c1-64)"
cargo run -q -p boot --release -- target/x86_64-unknown-none/release/kernel target/konsey-bios.img target/konsey-uefi.img
W="${KONSEY_CIKTI:-$HOME/konseyos-cikti}"; mkdir -p "$W"
cp target/konsey-bios.img "$W/konseyos-gui-bios.img"
cp target/konsey-uefi.img "$W/konseyos-gui-uefi.img"
cp KULLANIM_KILAVUZU.md "$W/KONSEYOS_KULLANIM_KILAVUZU.md"
ls -la "$W"/konseyos-gui-*.img
sha256sum "$W"/konseyos-gui-bios.img "$W"/konseyos-gui-uefi.img | cut -c1-64
