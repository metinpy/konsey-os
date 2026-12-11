#!/bin/bash
# Tanılama imajını klasik BIOS (SeaBIOS) + eski tip PC (i440fx, PS/2, PIC/PIT) düzeninde dener; ekran görüntüleri alır.
# Önce ./tanilama_imaji.sh ile imaj üretilmiş olmalı. E751 gibi eski dizüstüleri taklit eder.
KOK="$(cd "$(dirname "$0")" && pwd)"
rm -f "$KOK/kmon.sock" "$KOK/seri.log" "$KOK"/bios_ekran_*.png
qemu-system-x86_64 \
  -machine pc,accel=kvm:tcg -cpu "${CPU:-max}" -m 512 \
  -drive file="$KOK/target_tani/konsey-tanilama-bios.img",format=raw,if=ide \
  -vga std -display none -no-reboot \
  -netdev user,id=n0 -device e1000e,netdev=n0 \
  -serial file:"$KOK/seri.log" \
  -monitor unix:"$KOK/kmon.sock",server,nowait &
QPID=$!
for n in 1 2 3 4 5; do
  python3 -c "import time;time.sleep(${ARALIK:-10})"
  VM_SOCK="$KOK/kmon.sock" python3 ~/vmtest/vm.py shot "$KOK/bios_ekran_$n.png" || true
done
VM_SOCK="$KOK/kmon.sock" python3 ~/vmtest/vm.py quit || true
wait $QPID || true
ls -la "$KOK"/bios_ekran_*.png
