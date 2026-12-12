#!/bin/bash
# Pencere yöneticisi sınaması (1280x720): Sistem, Yardım, Hakkında açılır; öne getirme, sürükleme, X ile kapatma,
# kabuğun üstteki pencerelerin altına yazmaması. Ekran görüntüleri pen_*.png.
KOK="$(cd "$(dirname "$0")" && pwd)"
cd "$KOK"
export VM_SOCK="$KOK/kmon.sock"
VM="python3 $HOME/vmtest/vm.py"
MON() { python3 "$KOK/mon_komut.py" "$KOK/kmon.sock" "$1" "${2:-0.3}" >/dev/null; }
bekle() { python3 -c "import time;time.sleep($1)"; }
git() { for i in 1 2 3 4 5 6; do MON "mouse_move -300 -300" 0.1; done; MON "mouse_move $1 $2" 0.3; }
tikla() { MON "mouse_button 1" 0.2; MON "mouse_button 0" 0.3; bekle 1; }
surukle() { git $1 $2; MON "mouse_button 1" 0.3; MON "mouse_move $3 $4" 0.5; MON "mouse_button 0" 0.3; bekle 1; }
rm -f kmon.sock seri.log pen_*.png
setsid ./calistir.sh > /tmp/pen_calistir.log 2>&1 &
for i in $(seq 1 300); do [ -S kmon.sock ] && break; bekle 1; done
for i in $(seq 1 120); do grep -aq "Başlamak için" seri.log 2>/dev/null && break; bekle 1; done
bekle 2
git 675 693; tikla                         # Sistem
git 753 693; tikla                         # Yardım
git 267 692; tikla; $VM shot pen_1_uc_pencere.png   # Hakkında (logo)
git 640 693; tikla
source ./pencere_adimlar.sh
$VM quit
