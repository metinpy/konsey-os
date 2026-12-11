#!/bin/bash
# Giriş rölesi kalıcılığı: aynı oturumda birkaç devre kur, her devrenin girişini seri günlükten oku.
KOK="$(cd "$(dirname "$0")" && pwd)"
export VM_SOCK="$KOK/kmon.sock"
VM="python3 $HOME/vmtest/vm.py"
bekle() { python3 -c "import time;time.sleep($1)"; }
bekle 14
$VM typetr "baglan
"; bekle 95
for n in 1 2 3 4; do
  $VM typetr "ip
"; bekle 28
done
$VM typetr "tor
"; bekle 3; $VM shot "$KOK/kabuk_ekran_guard.png"
echo "--- seçilen yollar (giriş -> orta -> son):"
grep -a "seçilen yol" "$KOK/seri.log" | sed 's/(mikro.*//' | cut -c1-120
echo "--- farklı giriş sayısı:"
grep -a "seçilen yol" "$KOK/seri.log" | sed 's/.*giriş \([0-9.]*\) .*/\1/' | sort -u | wc -l
