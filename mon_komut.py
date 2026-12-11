#!/usr/bin/env python3
"""QEMU monitörüne bir komut gönderir ve yanıtı yazdırır. Kullanım: mon_komut.py soket 'komut' [bekleme_sn]"""
import socket
import sys
import time

yol, komut = sys.argv[1], sys.argv[2]
bekleme = float(sys.argv[3]) if len(sys.argv) > 3 else 1.0
s = socket.socket(socket.AF_UNIX)
s.connect(yol)
s.settimeout(0.5)
try:
    s.recv(65536)
except Exception:
    pass
s.sendall((komut + "\n").encode())
bitis = time.time() + bekleme
cikti = b""
while time.time() < bitis:
    try:
        d = s.recv(65536)
        if not d:
            break
        cikti += d
    except Exception:
        time.sleep(0.2)
print(cikti.decode(errors="replace").strip()[-400:])
