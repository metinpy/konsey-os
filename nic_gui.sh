#!/bin/bash
# e1000e ağ kartı + masaüstü: Sistem penceresindeki ağ tanılamasını ve 'ag' komutunu gösterir.
KOK="$(cd "$(dirname "$0")" && pwd)"
cd "$KOK"
export VM_SOCK="$KOK/kmon.sock"
VM="python3 $HOME/vmtest/vm.py"
MON() { python3 "$KOK/mon_komut.py" "$KOK/kmon.sock" "$1" "${2:-0.3}" >/dev/null; }
bekle() { python3 -c "import time;time.sleep($1)"; }
rm -f kmon.sock seri.log nic_*.png
NIC=${NIC:-e1000e} setsid ./calistir.sh > /tmp/nic_calistir.log 2>&1 &
for i in $(seq 1 300); do [ -S kmon.sock ] && break; bekle 1; done
for i in $(seq 1 90); do grep -aq "Başlamak için\|PANİK" seri.log 2>/dev/null && break; bekle 1; done
bekle 4
$VM typetr "ag
"; bekle 2; $VM shot nic_1_ag.png
for i in 1 2 3 4 5 6; do MON "mouse_move -300 -300" 0.1; done; MON "mouse_move 638 693" 0.3
MON "mouse_button 1" 0.2; MON "mouse_button 0" 0.3; bekle 1; $VM shot nic_2_sistem.png
$VM quit
grep -a "ağ aygıtı\|uyarı" seri.log | head -3
