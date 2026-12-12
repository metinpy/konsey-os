#!/bin/bash
# Ağ kartı sürücüsünü QEMU'nun taklit ettiği karta karşı dener: kabuk açılır, baglan + ip çalıştırılır.
# Kullanım: NIC=e1000e ./nic_dene.sh   (NIC: virtio | e1000e | e1000)
KOK="$(cd "$(dirname "$0")" && pwd)"
cd "$KOK"
export VM_SOCK="$KOK/kmon.sock"
VM="python3 $HOME/vmtest/vm.py"
bekle() { python3 -c "import time;time.sleep($1)"; }
rm -f seri.log nic_ekran_*.png
(NIC=${NIC:-e1000e} ./calistir.sh > /dev/null 2>&1 &)
for i in $(seq 1 120); do
  grep -a -q "Başlamak için" seri.log 2>/dev/null && break
  bekle 2
done
echo "--- açılışta ağ satırları:"
grep -a "ağ aygıtı\|bağlantı (link)\|desteklenen ağ" seri.log
bekle 3
$VM typetr "ag
"; bekle 12; $VM shot "$KOK/nic_ekran_1.png"
$VM typetr "baglan
"; bekle 100; $VM shot "$KOK/nic_ekran_2.png"
$VM typetr "ip
"; bekle 35; $VM shot "$KOK/nic_ekran_3.png"
$VM quit > /dev/null 2>&1
bekle 2
pkill -f "[q]emu-system-x86_64"
echo "--- PCI: $(grep -a -c '8086' seri.log) satır"
