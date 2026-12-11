#!/bin/bash
# Çalışan kabuk sanal makinesinde etkileşimleri dener (Tor'a bağlıyken).
KOK="$(cd "$(dirname "$0")" && pwd)"
export VM_SOCK="$KOK/kmon.sock"
VM="python3 $HOME/vmtest/vm.py"
bekle() { python3 -c "import time;time.sleep($1)"; }
ekran() { $VM shot "$KOK/kabuk_ekran_$1.png" || true; }
# Tab tamamlama: "ge" + Tab -> "getir "
$VM typetr "ge"; $VM key tab; $VM typetr "tpo"; $VM key backspace; $VM key backspace; $VM key backspace
$VM typetr "www.eff.org
"; bekle 40; ekran 11
$VM key pgdn; bekle 2; ekran 12
$VM key q; bekle 2
$VM typetr "baglantilar
"; bekle 2; ekran 13
$VM typetr "ac 3
"; bekle 40; ekran 14
$VM key q; bekle 2
# geçmiş: yukarı ok son komutu getirir
$VM key up; bekle 1; ekran 15
