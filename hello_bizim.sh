#!/bin/bash
# Çekirdeğin Tor bağlantısı için gönderdiği TLS ClientHello'yu yakalar (baglan komutu; ag.pcap'ten ayrıştırılır).
KOK="$(cd "$(dirname "$0")" && pwd)"
cd "$KOK"
export VM_SOCK="$KOK/kmon.sock"
rm -f seri.log
(./calistir.sh > /dev/null 2>&1 &)
for i in $(seq 1 90); do
  grep -a -q "Başlamak için" seri.log 2>/dev/null && break
  python3 -c "import time;time.sleep(2)"
done
python3 -c "import time;time.sleep(3)"
python3 ~/vmtest/vm.py typetr "baglan
"
python3 -c "import time;time.sleep(${BEKLE:-100})"
python3 ~/vmtest/vm.py quit > /dev/null 2>&1
python3 -c "import time;time.sleep(2)"
pkill -f "[q]emu-system-x86_64"
cp ag.pcap /tmp/bizim_hello.pcap
echo "== çekirdeğin ClientHello'ları (benzersiz):"
python3 ~/anonimlik/ja3.py pcap /tmp/bizim_hello.pcap | head -12
