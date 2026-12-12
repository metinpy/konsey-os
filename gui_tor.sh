#!/bin/bash
# Masaüstü + Tor sınaması: pencereyi sürükle, Bağlan ve IP'm düğmelerine fareyle tıkla, panelin Tor durumunu gör.
KOK="$(cd "$(dirname "$0")" && pwd)"
cd "$KOK"
export VM_SOCK="$KOK/kmon.sock"
VM="python3 $HOME/vmtest/vm.py"
MON() { python3 "$KOK/mon_komut.py" "$KOK/kmon.sock" "$1" "${2:-0.3}" >/dev/null; }
bekle() { python3 -c "import time;time.sleep($1)"; }
git() { for i in 1 2 3 4 5 6; do MON "mouse_move -300 -300" 0.1; done; MON "mouse_move $1 $2" 0.3; }
tikla() { MON "mouse_button 1" 0.2; MON "mouse_button 0" 0.3; }
rm -f kmon.sock seri.log gor_*.png
setsid ./calistir.sh > /tmp/gui_calistir.log 2>&1 &
for i in $(seq 1 300); do [ -S kmon.sock ] && break; bekle 1; done
for i in $(seq 1 120); do grep -aq "Başlamak için" seri.log 2>/dev/null && break; bekle 1; done
bekle 2
git 400 140; MON "mouse_button 1" 0.3; MON "mouse_move -100 120" 0.4; MON "mouse_move -60 60" 0.4; MON "mouse_button 0" 0.3; bekle 1; $VM shot gor_1_tasima.png
git 437 668; tikla; bekle 6; $VM shot gor_2_baglaniyor.png
for i in $(seq 1 60); do grep -aq "Tor'a bağlandı\|açılış başarısız" seri.log 2>/dev/null && break; bekle 5; done
bekle 2; $VM shot gor_3_bagli.png
git 559 668; tikla
for i in $(seq 1 30); do grep -aq "Tor ağı:" seri.log 2>/dev/null && break; bekle 3; done
bekle 2; $VM shot gor_4_ip.png
grep -a "Tor'a bağlandı\|Görünen IP\|Tor ağı\|hata" seri.log | tail -5
$VM quit
