#!/bin/bash
# Donanım tanılama imajını üretir (kernel --features tanilama) ve ayrı bir hedef dizinine koyar.
# Çıktı: target_tani/konsey-tanilama-uefi.img  (gerçek donanım için DD kipinde bir USB'ye yazılır)
# Kullanım: ./tanilama_imaji.sh          -> yalnızca imajı üretir
#           ./tanilama_imaji.sh calistir -> ayrıca QEMU'da (UEFI + xHCI USB) açar, aralıklı ekran görüntüsü alır
set -e
. ~/.cargo/env
cd "$(dirname "$0")"
KOK="$(pwd)"
cargo build -p kullanici --release --target x86_64-unknown-none 2>&1 | tail -1
CARGO_TARGET_DIR=target_tani cargo build -p kernel --release --target x86_64-unknown-none --features tanilama 2>&1 | grep -E "^error|Finished" || true
CARGO_TARGET_DIR=target_tani cargo run -q -p boot --release -- target_tani/x86_64-unknown-none/release/kernel target_tani/konsey-tanilama-bios.img target_tani/konsey-tanilama-uefi.img
ls -la target_tani/konsey-tanilama-uefi.img
sha256sum target_tani/konsey-tanilama-uefi.img
if [ "$1" = "calistir" ]; then
  rm -f "$KOK/kmon.sock" "$KOK/seri.log" "$KOK"/tanilama_ekran_*.png
  cp /usr/share/OVMF/OVMF_VARS_4M.fd "$KOK/OVMF_VARS.fd"
  qemu-system-x86_64 \
    -machine q35,accel=kvm:tcg -cpu "${CPU:-max}" -m 512 \
    -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
    -drive if=pflash,format=raw,file="$KOK/OVMF_VARS.fd" \
    -device qemu-xhci,id=xhci \
    -drive if=none,id=usbbellek,format=raw,file="$KOK/target_tani/konsey-tanilama-uefi.img" \
    -device usb-storage,bus=xhci.0,drive=usbbellek,bootindex=0 \
    -netdev user,id=n0 -device virtio-net-pci,netdev=n0,disable-modern=on \
    -serial file:"$KOK/seri.log" -display none -no-reboot \
    -monitor unix:"$KOK/kmon.sock",server,nowait &
  QPID=$!
  for n in 1 2 3 4 5 6; do
    python3 -c "import time;time.sleep(${ARALIK:-10})"
    VM_SOCK="$KOK/kmon.sock" python3 ~/vmtest/vm.py shot "$KOK/tanilama_ekran_$n.png" || true
  done
  VM_SOCK="$KOK/kmon.sock" python3 ~/vmtest/vm.py quit || true
  wait $QPID || true
  ls -la "$KOK"/tanilama_ekran_*.png
fi
