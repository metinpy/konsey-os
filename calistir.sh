#!/bin/bash
# KonseyOS çekirdeğini derler, önyükleme imajını üretir ve QEMU'da açar.
# Seri çıktı: seri.log. Ekran görüntüsü / tuş göndermek için monitör soketi: kmon.sock
# Ağ: virtio-net (eski arayüz), kullanıcı ağı; sanal kartın tüm trafiği ag.pcap dosyasına yakalanır.
#
# Ortam değişkenleri (rastgelelik senaryolarını denemek için):
#   CPU=max        (varsayılan) RDRAND/RDSEED var;  CPU=qemu64  RDRAND/RDSEED yok
#   VRNG=evet      (varsayılan) virtio-rng aygıtı var;  VRNG=hayir  yok
set -e
cd "$(dirname "$0")"
CPU=${CPU:-max}
VRNG=${VRNG:-evet}
cargo build -p kullanici --release --target x86_64-unknown-none
cargo build -p kernel --release --target x86_64-unknown-none
cargo run -q -p boot --release -- target/x86_64-unknown-none/release/kernel target/konsey-bios.img
rm -f kmon.sock seri.log ag.pcap
NIC=${NIC:-virtio}   # virtio (varsayılan) | e1000e | e1000: sürücü sınaması için taklit edilen ağ kartı
USB_ARG=()
if [ "${USB:-hayir}" = "evet" ]; then
  USB_ARG=(-device qemu-xhci,id=xhci -device usb-kbd,bus=xhci.0 -device usb-mouse,bus=xhci.0)
fi
if [ "${USB:-hayir}" = "hub" ]; then
  # klavye iki hub arkasında, fare bir hub arkasında
  USB_ARG=(-device qemu-xhci,id=xhci -device usb-hub,bus=xhci.0,port=1 -device usb-hub,bus=xhci.0,port=1.2 -device usb-kbd,bus=xhci.0,port=1.2.1 -device usb-mouse,bus=xhci.0,port=1.3)
fi
case "$NIC" in
  e1000e) NIC_ARG=(-device e1000e,netdev=n0) ;;
  e1000) NIC_ARG=(-device e1000,netdev=n0) ;;
  *) NIC_ARG=(-device virtio-net-pci,netdev=n0,disable-modern=on) ;;
esac
RNG_ARG=()
if [ "$VRNG" = "evet" ]; then
  RNG_ARG=(-object rng-random,id=rng0,filename=/dev/urandom -device virtio-rng-pci,rng=rng0,disable-modern=on)
fi
exec qemu-system-x86_64 \
  -machine accel=kvm:tcg${MAKINE_EK:-} -cpu "$CPU" -m 256 \
  -drive format=raw,file=target/konsey-bios.img \
  -netdev user,id=n0 \
  "${NIC_ARG[@]}" \
  "${RNG_ARG[@]}" \
  "${USB_ARG[@]}" \
  -object filter-dump,id=f0,netdev=n0,file=ag.pcap \
  -serial file:seri.log \
  -display none \
  -no-reboot \
  -monitor unix:kmon.sock,server,nowait
