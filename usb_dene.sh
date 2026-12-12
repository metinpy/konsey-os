#!/bin/bash
# USB sınaması: qemu-xhci + usb-kbd + usb-mouse. PS/2 (i8042) KAPALI: klavye ve fare yalnızca USB'den gelebilir.
KOK="$(cd "$(dirname "$0")" && pwd)"
cd "$KOK"
export VM_SOCK="$KOK/kmon.sock"
VM="python3 $HOME/vmtest/vm.py"
MON() { python3 "$KOK/mon_komut.py" "$KOK/kmon.sock" "$1" "${2:-0.3}" >/dev/null; }
bekle() { python3 -c "import time;time.sleep($1)"; }
rm -f kmon.sock seri.log usb_*.png
USB=${USB_KIPI:-evet} MAKINE_EK=",i8042=off" setsid ./calistir.sh > /tmp/usb_calistir.log 2>&1 &
for i in $(seq 1 300); do [ -S kmon.sock ] && break; bekle 1; done
for i in $(seq 1 90); do grep -aq "Başlamak için\|PANİK" seri.log 2>/dev/null && break; bekle 1; done
bekle 2
echo "--- USB satırları:"; grep -a "USB\|usb\]" seri.log | head
$VM shot usb_1_masaustu.png
# klavye: Türkçe Q fiziksel tuşlarla 'yardim' + Enter (yalnızca USB klavye alıyorsa görünür)
$VM typetr "zaman
"; bekle 2
$VM shot usb_2_klavye.png
# fare: Sistem penceresi için dock'a git ve tıkla
for i in 1 2 3 4 5 6; do MON "mouse_move -300 -300" 0.1; done; MON "mouse_move 638 693" 0.3
MON "mouse_button 1" 0.2; MON "mouse_button 0" 0.3; bekle 1
$VM shot usb_3_fare.png
$VM quit
tail -3 /tmp/usb_calistir.log
