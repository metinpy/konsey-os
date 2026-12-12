#!/bin/bash
# Özel TLS'in çeşitli gerçek rölelerle dayanıklılığı: baglan + birkaç 'ip' (her biri yeni devre); seri günlükten
# TLS hatalarını ve başarıları sayar.
KOK="$(cd "$(dirname "$0")" && pwd)"
cd "$KOK"
export VM_SOCK="$KOK/kmon.sock"
VM="python3 $HOME/vmtest/vm.py"
bekle() { python3 -c "import time;time.sleep($1)"; }
rm -f seri.log
(./calistir.sh > /dev/null 2>&1 &)
for i in $(seq 1 120); do
  grep -a -q "Başlamak için" seri.log 2>/dev/null && break
  bekle 2
done
bekle 3
$VM typetr "baglan
"; bekle 105
for n in 1 2 3 4 5 6; do
  $VM typetr "ip
"; bekle 40
done
$VM shot "$KOK/tls_ekran.png"
$VM quit > /dev/null 2>&1
bekle 2
pkill -f "[q]emu-system-x86_64"
echo "== başarılı 'ip' sonuçları: $(grep -a -c 'Tor ağı: evet' seri.log)"
echo "== TLS/bağlantı hataları:"
grep -a "başarısız\|TLS:" seri.log | grep -av "BaglantiKurulamadi" | cut -c1-200 | sort | uniq -c | sort -rn | head -12
echo "== TCP bağlanamayan (kapalı yedek röleler): $(grep -a -c 'BaglantiKurulamadi' seri.log)"
