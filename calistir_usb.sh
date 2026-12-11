#!/bin/bash
# KonseyOS'u GERÇEK bir USB bellekten açılıyormuş gibi dener: UEFI (OVMF) üretici yazılımı + xHCI USB denetleyicisi
# + USB depolama aygıtı olarak UEFI imajı. Çekirdeğin kendisinde USB sürücüsü gerekmez: UEFI üretici yazılımı
# USB'den okuyup çekirdeği RAM'e yükler. Çekirdek bundan sonra tamamen RAM'de çalışır ve disklere dokunmaz.
# Seri çıktı: seri.log. Monitör soketi: kmon.sock. Ağ trafiği: ag.pcap
set -e
cd "$(dirname "$0")"
CPU=${CPU:-max}
cargo build -p kullanici --release --target x86_64-unknown-none
cargo build -p kernel --release --target x86_64-unknown-none
cargo run -q -p boot --release -- target/x86_64-unknown-none/release/kernel target/konsey-bios.img target/konsey-uefi.img
rm -f kmon.sock seri.log ag.pcap
cp /usr/share/OVMF/OVMF_VARS_4M.fd OVMF_VARS.fd
exec qemu-system-x86_64 \
  -machine q35,accel=kvm:tcg -cpu "$CPU" -m 512 \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
  -drive if=pflash,format=raw,file=OVMF_VARS.fd \
  -device qemu-xhci,id=xhci \
  -drive if=none,id=usbbellek,format=raw,file=target/konsey-uefi.img \
  -device usb-storage,bus=xhci.0,drive=usbbellek,bootindex=0 \
  -netdev user,id=n0 \
  -device virtio-net-pci,netdev=n0,disable-modern=on \
  -object rng-random,id=rng0,filename=/dev/urandom -device virtio-rng-pci,rng=rng0,disable-modern=on \
  -object filter-dump,id=f0,netdev=n0,file=ag.pcap \
  -serial file:seri.log \
  -display none \
  -no-reboot \
  -monitor unix:kmon.sock,server,nowait
