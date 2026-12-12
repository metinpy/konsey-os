#!/bin/bash
# Masaüstü sınaması: açılış ekranı, masaüstü, fare, düğme tıklama, pencere taşıma, Sistem/Hakkında/Kapat pencereleri.
# Ekran görüntüleri gui_*.png. Fare konumu çözünürlüğe bağlıdır: 1280x720 (QEMU varsayılanı) için yazılmıştır.
KOK="$(cd "$(dirname "$0")" && pwd)"
cd "$KOK"
export VM_SOCK="$KOK/kmon.sock"
VM="python3 $HOME/vmtest/vm.py"
MON() { python3 "$KOK/mon_komut.py" "$KOK/kmon.sock" "$1" "${2:-0.3}" >/dev/null; }
bekle() { python3 -c "import time;time.sleep($1)"; }
# fareyi (x,y)'ye götür: önce köşeye (0,0) sürükle, sonra göreli git
git() { for i in 1 2 3 4 5 6; do MON "mouse_move -300 -300" 0.1; done; MON "mouse_move $1 $2" 0.3; }
tikla() { MON "mouse_button 1" 0.2; MON "mouse_button 0" 0.3; }
rm -f kmon.sock seri.log gui_*.png
setsid ./calistir.sh > /tmp/gui_calistir.log 2>&1 &
for i in $(seq 1 300); do [ -S kmon.sock ] && break; bekle 1; done
echo "soket $i sn"
bekle 0.5; $VM shot gui_0_acilis.png
bekle 1.5; $VM shot gui_1_acilis.png
for i in $(seq 1 120); do grep -aq "Başlamak için" seri.log 2>/dev/null && break; bekle 1; done
bekle 2; $VM shot gui_2_masaustu.png
echo "--- seri:"; grep -a "CPU korumaları\|tamam\] kullanıcı\|BAŞARISIZ\|PANİK" seri.log | head
git 100 100;  $VM shot gui_3_fare.png
# Sistem düğmesi: dock'ta (638,693) civarı
git 638 693; tikla; bekle 1; $VM shot gui_4_sistem.png
$VM key esc; bekle 1
# başlığı sürükle: başlık çubuğu (y~58), x~400 -> (300, 200)
git 400 140; MON "mouse_button 1" 0.3; MON "mouse_move -100 120" 0.4; MON "mouse_move -60 60" 0.4; MON "mouse_button 0" 0.3; bekle 1; $VM shot gui_5_tasima.png
# dock: Yardım (717,693)
git 717 693; tikla; bekle 2; $VM shot gui_6_yardim.png
# logo (dock solu, 302,690) -> Hakkında
git 302 690; tikla; bekle 1; $VM shot gui_7_hakkinda.png
$VM key esc; bekle 1
# Kapat -> onay penceresi, vazgeç
git 961 693; tikla; bekle 1; $VM shot gui_8_kapat_onay.png
$VM key esc; bekle 1; $VM shot gui_9_sonra.png
$VM quit
ls -la gui_*.png
