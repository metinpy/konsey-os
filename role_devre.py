#!/usr/bin/env python3
"""GELİŞTİRME YARDIMCISI (T3): yerel Debian Tor önbelleğinden 3 sınama rölesi (ntor anahtarı, Ed25519 kimliği dahil)
ve bir dizin isteği için mikro-tanımlayıcı özetleri seçip kernel/src/sinama_roleleri.rs dosyasını üretir.
UYARI: bu listenin hiçbir güvenilirliği YOKTUR (imza doğrulanmadı). Yalnızca devre sınaması içindir; gerçek istemcide
röle seçimi T4'teki imzalı uzlaşıdan gelecektir."""
import base64
import hashlib
import re
import subprocess
import sys


def oku(yol):
    return subprocess.run(["sudo", "-n", "cat", yol], capture_output=True, check=True).stdout.decode("latin-1")


def b64(s):
    return base64.b64decode(s + "=" * (-len(s) % 4))


uzlasi = oku("/var/lib/tor/cached-microdesc-consensus")
mikro = oku("/var/lib/tor/cached-microdescs") + oku("/var/lib/tor/cached-microdescs.new")

# mikro-tanımlayıcılar: "onion-key" ile başlar; özet = SHA-256(gövde)
tanim = {}
for parca in re.split(r"(?m)^(?=@last-listed)", mikro):
    if "onion-key" not in parca:
        continue
    govde = parca[parca.index("onion-key"):]
    ozet = base64.b64encode(hashlib.sha256(govde.encode("latin-1")).digest()).decode().rstrip("=")
    n = re.search(r"^ntor-onion-key (\S+)", govde, re.M)
    e = re.search(r"^id ed25519 (\S+)", govde, re.M)
    if n and e:
        tanim[ozet] = (b64(n.group(1)), b64(e.group(1)))

roleler = []
son = None
for satir in uzlasi.splitlines():
    if satir.startswith("r "):
        p = satir.split()
        son = {"ad": p[1], "rsa": b64(p[2]), "ip": p[5], "port": int(p[6])}
    elif satir.startswith("m ") and son:
        son["m"] = satir.split()[1]
    elif satir.startswith("s ") and son:
        bayrak = set(satir.split()[1:])
        if {"Running", "Valid", "Fast", "Stable", "V2Dir"} <= bayrak and "BadExit" not in bayrak:
            if son.get("m") in tanim and ":" not in son["ip"]:
                son["b"] = bayrak
                son["ntor"], son["ed"] = tanim[son["m"]]
                roleler.append(son)
        son = None

if len(roleler) < 20:
    sys.exit(f"yeterli röle yok: {len(roleler)}")

rehber = [r for r in roleler if "Guard" in r["b"] and r["port"] == 443][:1]
orta = [r for r in roleler if r["port"] == 443 and r not in rehber][1:2]
cikis = [r for r in roleler if r["port"] == 443 and r not in rehber + orta][5:6]
secilen = rehber + orta + cikis
if len(secilen) != 3:
    sys.exit("3 röle seçilemedi")

# dizin sınaması için: uzlaşıdaki 100 mikro-tanımlayıcı özeti
ozetler = [r["m"] for r in roleler[30:130]]


def baytlar(b):
    return "[" + ", ".join(str(x) for x in b) + "]"


cikti = [
    "// OTOMATİK ÜRETİLDİ (role_devre.py). GELİŞTİRME SINAMASI: bu röleler yerel Tor önbelleğinden alındı,",
    "// imzaları DOĞRULANMADI; güvenilir liste DEĞİLDİR (bkz. T4).",
    "pub struct SinamaRolesi { pub ip: [u8; 4], pub port: u16, pub rsa: [u8; 20], pub ed: [u8; 32], pub ntor: [u8; 32] }",
    f"pub const SINAMA_DEVRESI: [SinamaRolesi; {len(secilen)}] = [",
]
for r in secilen:
    ip = [int(x) for x in r["ip"].split(".")]
    cikti.append(
        f"    SinamaRolesi {{ ip: {baytlar(ip)}, port: {r['port']}, rsa: {baytlar(r['rsa'])}, ed: {baytlar(r['ed'])}, ntor: {baytlar(r['ntor'])} }},"
    )
cikti.append("];")
cikti.append(f"pub const SINAMA_MIKRO_OZETLERI: [&str; {len(ozetler)}] = [")
for o in ozetler:
    cikti.append(f'    "{o}",')
cikti.append("];")
open("kernel/src/sinama_roleleri.rs", "w", encoding="utf8").write("\n".join(cikti) + "\n")
for r in secilen:
    print(r["ip"], r["port"], r["ad"], sorted(r["b"] & {"Guard", "Exit"}))
print("özet sayısı:", len(ozetler))
