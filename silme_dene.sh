#!/bin/bash
# Kapatma sırasında bilinen gizli verilerin RAM'den silindiğini ÖLÇER: kabuğa işaret metni yazılır, kapat öncesi ve
# sonrası fiziksel RAM dökümünde aranır. QEMU -no-shutdown ile kapanma sonrası durur, monitörle döküm alınabilir.
KOK="$(cd "$(dirname "$0")" && pwd)"
. ~/.cargo/env
cd "$KOK"
export VM_SOCK="$KOK/kmon.sock"
VM="python3 $HOME/vmtest/vm.py"
MON="python3 $KOK/mon_komut.py $KOK/kmon.sock"
bekle() { python3 -c "import time;time.sleep($1)"; }
KOMUT=${1:-kapat}
cargo build -p kullanici --release --target x86_64-unknown-none 2>&1 | tail -1
cargo build -p kernel --release --target x86_64-unknown-none 2>&1 | grep -E "^error|Finished"
cargo run -q -p boot --release -- target/x86_64-unknown-none/release/kernel target/konsey-bios.img
rm -f kmon.sock seri.log /tmp/ram_once.bin /tmp/ram_sonra.bin
qemu-system-x86_64 -machine accel=kvm:tcg -cpu max -m 256 \
  -drive format=raw,file=target/konsey-bios.img \
  -netdev user,id=n0 -device virtio-net-pci,netdev=n0,disable-modern=on \
  -object rng-random,id=rng0,filename=/dev/urandom -device virtio-rng-pci,rng=rng0,disable-modern=on \
  -serial file:seri.log -display none -no-reboot -no-shutdown \
  -monitor unix:kmon.sock,server,nowait &
QPID=$!
bekle 14
ISARET=QXZMARKERZXQ
$VM typetr "$ISARET
"; bekle 2
$VM shot "$KOK/silme_once.png"
$MON 'pmemsave 0 268435456 "/tmp/ram_once.bin"' 30 > /dev/null
echo "ONCE (komut öncesi, işaret kabukta duruyor):"
python3 ara_ram.py /tmp/ram_once.bin "$ISARET"
$VM typetr "$KOMUT
"; bekle 6
$VM shot "$KOK/silme_sonra.png"
echo "QEMU durumu: $($MON 'info status' 2 | tail -2 | tr '\n' ' ')"
$MON 'pmemsave 0 268435456 "/tmp/ram_sonra.bin"' 30 > /dev/null
echo "SONRA ($KOMUT sonrası):"
python3 ara_ram.py /tmp/ram_sonra.bin "$ISARET"
$MON quit 1 > /dev/null
wait $QPID 2>/dev/null
