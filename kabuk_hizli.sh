#!/bin/bash
# Hızlı kontrol: açılış sınamaları + Tor'a bağlanıp eff.org'un ilk sayfasını görüntüle.
KOK="$(cd "$(dirname "$0")" && pwd)"
export VM_SOCK="$KOK/kmon.sock"
VM="python3 $HOME/vmtest/vm.py"
bekle() { python3 -c "import time;time.sleep($1)"; }
rm -f "$KOK"/kabuk_ekran_*.png
bekle 14
$VM typetr "acilis
"; bekle 3; $VM shot "$KOK/kabuk_ekran_1.png"
$VM typetr "baglan
"; bekle 95
$VM typetr "getir www.eff.org
"; bekle 50; $VM shot "$KOK/kabuk_ekran_2.png"
$VM key q; bekle 2
$VM typetr "ip
"; bekle 30; $VM shot "$KOK/kabuk_ekran_3.png"
