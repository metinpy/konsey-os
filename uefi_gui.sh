#!/bin/bash
# UEFI (OVMF) + masaüstü + USB klavye/fare (PS/2 KAPALI) + USB'den önyükleme düzeni. Ekran görüntüleri uefi_*.png.
KOK="$(cd "$(dirname "$0")" && pwd)"
cd "$KOK"
. ~/.cargo/env
export VM_SOCK="$KOK/kmon.sock"
VM="python3 $HOME/vmtest/vm.py"
MON() { python3 "$KOK/mon_komut.py" "$KOK/kmon.sock" "$1" "${2:-0.3}" >/dev/null; }
bekle() { python3 -c "import time;time.sleep($1)"; }
cargo build -p kullanici --release --target x86_64-unknown-none 2>&1 | tail -1
cargo build -p kernel --release --target x86_64-unknown-none 2>&1 | grep -E "^error|Finished"
cargo run -q -p boot --release -- target/x86_64-unknown-none/release/kernel target/konsey-bios.img target/konsey-uefi.img
rm -f kmon.sock seri.log uefi_*.png
cp /usr/share/OVMF/OVMF_VARS_4M.fd OVMF_VARS.fd
setsid qemu-system-x86_64 \
  -machine q35,accel=kvm:tcg,i8042=off -cpu max -m 512 \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
  -drive if=pflash,format=raw,file=OVMF_VARS.fd \
  -device qemu-xhci,id=xhci \
  -drive if=none,id=usbbellek,format=raw,file=target/konsey-uefi.img \
  -device usb-storage,bus=xhci.0,drive=usbbellek,bootindex=0 \
  -device usb-kbd,bus=xhci.0 -device usb-mouse,bus=xhci.0 \
  -netdev user,id=n0 -device virtio-net-pci,netdev=n0,disable-modern=on \
  -object rng-random,id=rng0,filename=/dev/urandom -device virtio-rng-pci,rng=rng0,disable-modern=on \
  -serial file:seri.log -display none -no-reboot \
  -monitor unix:kmon.sock,server,nowait > /dev/null 2>&1 &
for i in $(seq 1 60); do [ -S kmon.sock ] && break; bekle 1; done
for i in $(seq 1 120); do grep -aq "Başlamak için\|PANİK" seri.log 2>/dev/null && break; bekle 1; done
bekle 3
echo "--- seri:"; grep -a "USB\|usb\]\|CPU korumaları\|BAŞARISIZ\|PANİK\|ağ aygıtı" seri.log | head
$VM shot uefi_1_masaustu.png
$VM typetr "ag
"; bekle 2
for i in 1 2 3 4 5 6; do MON "mouse_move -400 -400" 0.1; done; MON "mouse_move 300 100" 0.3
$VM shot uefi_2_klavye_fare.png
$VM quit
