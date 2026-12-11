#!/bin/bash
# KonseyOS çekirdeğini derler, önyükleme imajını üretir ve QEMU'da açar.
# Seri çıktı: seri.log. Ekran görüntüsü / tuş göndermek için monitör soketi: kmon.sock
set -e
cd "$(dirname "$0")"
cargo build -p kernel --release --target x86_64-unknown-none
cargo run -q -p boot --release -- target/x86_64-unknown-none/release/kernel target/konsey-bios.img
rm -f kmon.sock seri.log
exec qemu-system-x86_64 \
  -machine accel=kvm:tcg -m 256 \
  -drive format=raw,file=target/konsey-bios.img \
  -serial file:seri.log \
  -display none \
  -no-reboot \
  -monitor unix:kmon.sock,server,nowait
