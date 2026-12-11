#!/usr/bin/env python3
"""GELİŞTİRME YARDIMCISI: yerel Debian Tor'unun önbelleğindeki uzlaşıdan sınama için birkaç röle seçer.
UYARI: Buradaki röle listesi DOĞRULANMAMIŞTIR; yalnızca T1/T2 sınamalarında 'şu adrese TLS kurulabiliyor mu' diye kullanılır.
Çekirdeğe sabit güvenilir liste olarak girmez (T4: imza doğrulamalı uzlaşı)."""
import subprocess
import sys

try:
    veri = subprocess.run(
        ["sudo", "-n", "cat", "/var/lib/tor/cached-microdesc-consensus"], capture_output=True, text=True, check=True
    ).stdout
except Exception as e:
    sys.exit(f"uzlaşı okunamadı: {e}")

roleler, son = [], None
for satir in veri.splitlines():
    if satir.startswith("r "):
        p = satir.split()
        # r ad kimlik tarih saat ip orport dirport
        import base64
        kimlik = base64.b64decode(p[2] + "=" * (-len(p[2]) % 4)).hex()
        son = {"ad": p[1], "ip": p[5], "orport": int(p[6]), "kimlik": kimlik}
    elif satir.startswith("s ") and son:
        bayraklar = set(satir.split()[1:])
        son["b"] = bayraklar
        if {"Running", "Valid", "Fast", "Stable"} <= bayraklar and "Exit" not in bayraklar:
            roleler.append(son)
        son = None

sec = [r for r in roleler if r["orport"] == 443][:5] or roleler[:5]
print(f"toplam uygun röle: {len(roleler)}")
for r in sec:
    print(f"{r['ip']}:{r['orport']} {r['kimlik']} {r['ad']}")
