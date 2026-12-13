#!/bin/bash
# Gerçek Tor üzerinden video: açılış, Bağlan, tarayıcıda MP4 adresi (ilk parametre). Gerçek ağa çıkar. Görüntüler t_*.png.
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
rm -f kmon.sock seri.log t_*.png
cp /usr/share/OVMF/OVMF_VARS_4M.fd OVMF_VARS.fd
# Lifebook E754'e benzetim: Haswell (RDSEED/SMAP yok, virtio-rng yok), 5 GB bellek, 1920x1080, PS/2 klavye/fare,
# Intel e1000e ağ kartı, UEFI, USB bellekten açılış.
setsid qemu-system-x86_64 \
  -machine q35,accel=kvm:tcg -cpu Haswell-noTSX,-rdseed,-smap -m 5120 \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
  -drive if=pflash,format=raw,file=OVMF_VARS.fd \
  -vga none -device VGA,edid=on,xres=1920,yres=1080 \
  -audiodev wav,id=a0,path=/tmp/konsey_ses.wav -device intel-hda -device hda-output,audiodev=a0 \
  -device qemu-xhci,id=xhci \
  -drive if=none,id=usbbellek,format=raw,file=target/konsey-uefi.img \
  -device usb-storage,bus=xhci.0,drive=usbbellek,bootindex=0 \
  -netdev user,id=n0 -device e1000e,netdev=n0 \
  -serial file:seri.log -display none -no-reboot \
  -monitor unix:kmon.sock,server,nowait > /tmp/e754_qemu.log 2>&1 &
for i in $(seq 1 60); do [ -S kmon.sock ] && break; bekle 1; done
for i in $(seq 1 120); do grep -aq "Başlamak için\|PANİK" seri.log 2>/dev/null && break; bekle 1; done
bekle 3
echo "--- seri:"; grep -a "USB\|usb\]\|CPU korumaları\|BAŞARISIZ\|PANİK\|ağ aygıtı\|astgele\|uyarı" seri.log | head -20
ADRES="${1:-https://www.w3schools.com/html/mov_bbb.mp4}"
tikla() { for i in 1 2 3 4 5 6; do MON "mouse_move -400 -400" 0.1; done; for i in 1 2 3 4 5 6 7 8; do MON "mouse_move $1 97" 0.15; done; bekle 1; MON "mouse_button 1" 0.3; MON "mouse_button 0" 0.5; bekle 2; }
tikla 67; bekle 90; $VM shot t_tor.png
tikla 71
# JS düğmesi
for i in 1 2 3 4 5 6; do MON "mouse_move -400 -400" 0.1; done; for i in 1 2 3 4 5 6 7 8; do MON "mouse_move 70 7" 0.15; done; for i in 1 2 3 4 5 6 7 8; do MON "mouse_move 70 0" 0.15; done; bekle 1; MON "mouse_button 1" 0.3; MON "mouse_button 0" 0.5; bekle 3
$VM typetr "$ADRES
"
for n in 1 2 3 4 5 6; do bekle 25; $VM shot t_$n.png; done
echo "--- seri son:"; tail -8 seri.log
$VM quit
