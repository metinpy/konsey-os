#!/bin/bash
# Açılış sınamalarının hepsinin geçtiğini kontrol eder (kabuk açılana kadar bekler, sonra sanal makineyi kapatır).
KOK="$(cd "$(dirname "$0")" && pwd)"
cd "$KOK"
rm -f seri.log
(./calistir.sh > /dev/null 2>&1 &)
for i in $(seq 1 90); do
  grep -a -q "Başlamak için" seri.log 2>/dev/null && break
  python3 -c "import time;time.sleep(2)"
done
echo "--- sınama satırları:"
grep -a "^  \[" seri.log
echo "--- BAŞARISIZ sayısı: $(grep -a -c 'BAŞARISIZ' seri.log)"
VM_SOCK="$KOK/kmon.sock" python3 ~/vmtest/vm.py quit > /dev/null 2>&1
python3 -c "import time;time.sleep(2)"
pkill -f "[q]emu-system-x86_64"
