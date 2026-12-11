#!/usr/bin/env python3
"""Tor'un sabit güven köklerini (dizin otoriteleri ve açılış/fallback röleleri) Debian'ın `tor` paketindeki
ikiliden çıkarıp kernel/src/tor_guven.rs dosyasını üretir. Kaynak: Tor projesinin kendi sabit listesi
(auth_dirs.inc / fallback_dirs.inc), Debian paket imzasıyla dağıtılır. Bu liste ÇEKİRDEĞE SABİTLENİR; ağdan
gelen hiçbir şey güven kökü olamaz. Liste güncellenmesi için paket yenilenip bu betik yeniden çalıştırılmalıdır."""
import re
import subprocess
import sys

cikti = subprocess.run(["strings", "-n", "8", "/usr/bin/tor"], capture_output=True, text=True, check=True).stdout.splitlines()

yetkililer = []
for s in cikti:
    m = re.match(r"^(\w+) orport=(\d+) v3ident=([0-9A-F]{40})(?: ipv6=\S+)? ([\d.]+):(\d+) ((?:[0-9A-F]{4} ?){10})$", s)
    if m:
        ad, orport, v3, ip, dirport, rsa = m.groups()
        yetkililer.append((ad, int(orport), v3, ip, rsa.replace(" ", "")))
if len(yetkililer) != 9:
    sys.exit(f"9 otorite bekleniyordu, {len(yetkililer)} bulundu")

yedekler = []
for s in cikti:
    m = re.match(r"^([\d.]+) orport=(\d+) id=([0-9A-F]{40})", s)
    if m:
        yedekler.append((m.group(1), int(m.group(2)), m.group(3)))
if len(yedekler) < 40:
    sys.exit(f"yeterli yedek yok: {len(yedekler)}")
secilen = yedekler[::5][:40]


def baytlar(h):
    return "[" + ", ".join(str(int(h[i:i + 2], 16)) for i in range(0, len(h), 2)) + "]"


o = [
    "// OTOMATİK ÜRETİLDİ (guven_uret.py). Tor'un sabit güven kökleri: bunlar çekirdeğe SABİTLENMİŞTİR.",
    "// Kaynak: Debian `tor` paketi (auth_dirs.inc / fallback_dirs.inc).",
    "pub struct Otorite { pub ad: &'static str, pub ip: [u8; 4], pub orport: u16, pub v3_kimlik: [u8; 20], pub rsa: [u8; 20] }",
    "pub struct Yedek { pub ip: [u8; 4], pub orport: u16, pub rsa: [u8; 20] }",
    f"pub const OTORITELER: [Otorite; {len(yetkililer)}] = [",
]
for ad, orport, v3, ip, rsa in yetkililer:
    ipb = "[" + ", ".join(ip.split(".")) + "]"
    o.append(f'    Otorite {{ ad: "{ad}", ip: {ipb}, orport: {orport}, v3_kimlik: {baytlar(v3)}, rsa: {baytlar(rsa)} }},')
o.append("];")
o.append(f"pub const YEDEKLER: [Yedek; {len(secilen)}] = [")
for ip, orport, rsa in secilen:
    ipb = "[" + ", ".join(ip.split(".")) + "]"
    o.append(f"    Yedek {{ ip: {ipb}, orport: {orport}, rsa: {baytlar(rsa)} }},")
o.append("];")
open("kernel/src/tor_guven.rs", "w", encoding="utf8").write("\n".join(o) + "\n")
print(f"{len(yetkililer)} otorite, {len(secilen)} yedek röle yazıldı")
for a in yetkililer:
    print(" ", a[0], a[2])
