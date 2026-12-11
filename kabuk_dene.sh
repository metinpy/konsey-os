#!/bin/bash
# Kabuğu QEMU'da tuş göndererek dener ve ekran görüntüleri alır (kabuk_ekran_N.png). calistir.sh arka planda çalışmalı.
KOK="$(cd "$(dirname "$0")" && pwd)"
export VM_SOCK="$KOK/kmon.sock"
VM="python3 $HOME/vmtest/vm.py"
bekle() { python3 -c "import time;time.sleep($1)"; }
ekran() { $VM shot "$KOK/kabuk_ekran_$1.png" || true; }
rm -f "$KOK"/kabuk_ekran_*.png
bekle ${ILK:-14}
ekran 1
$VM typetr "yardim
"; bekle 2; ekran 2
$VM typetr "pci
"; bekle 2
$VM key pgup; bekle 2; ekran 3            # geri kaydırma
$VM key pgdn; bekle 1
$VM typetr "tor
"; bekle 2; ekran 4
$VM typetr "baglan
"; bekle ${BAGLAN:-95}; ekran 5
$VM typetr "zaman
"; bekle 2; ekran 6
$VM typetr "getir www.eff.org
"; bekle 45; ekran 7
$VM key pgdn; bekle 2; ekran 8
$VM key q; bekle 2
$VM typetr "baglantilar
"; bekle 3; ekran 9                         # hızlı kaydırma: 3 sn'de bitmiş olmalı
$VM typetr "ac 5
"; bekle 45; ekran 10
$VM key q; bekle 2; ekran 11
