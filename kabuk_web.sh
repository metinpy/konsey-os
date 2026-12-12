#!/bin/bash
# Arama (POST), çerez kavanozu (httpbin çerez atar ve yönlendirmede geri gönderilmesi gerekir).
KOK="$(cd "$(dirname "$0")" && pwd)"
export VM_SOCK="$KOK/kmon.sock"
VM="python3 $HOME/vmtest/vm.py"
bekle() { python3 -c "import time;time.sleep($1)"; }
ekran() { $VM shot "$KOK/web_ekran_$1.png" || true; }
rm -f "$KOK"/web_ekran_*.png
for i in $(seq 1 120); do
  grep -a -q "Başlamak için" "$KOK/seri.log" 2>/dev/null && break
  bekle 2
done
bekle 3
$VM typetr "baglan
"; bekle 100
$VM typetr "ara tor project
"; bekle 50; ekran 1
$VM key q; bekle 2
$VM typetr "getir httpbin.org/cookies/set?foo=bar
"; bekle 50; ekran 2
$VM key q; bekle 2
$VM typetr "cerezler
"; bekle 2; ekran 3
$VM typetr "getir httpbin.org/cookies
"; bekle 45; ekran 4
$VM key q; bekle 2
$VM typetr "cerezler sil
"; $VM typetr "cerezler
"; bekle 2; ekran 5
