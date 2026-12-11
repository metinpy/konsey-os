#!/usr/bin/env python3
"""Çekirdeğin TCP sınaması için ana makinede çalışan basit sunucu (QEMU içinden 10.0.2.2:7777).
Gelen satırı sunucu.log'a yazar ve 'ALINDI: <veri>' yanıtını gönderip bağlantıyı kapatır."""
import socket
import sys

PORT = 7777
s = socket.socket()
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind(("127.0.0.1", PORT))
s.listen(1)
s.settimeout(300)
print(f"dinleniyor 127.0.0.1:{PORT}", flush=True)
try:
    c, adres = s.accept()
except socket.timeout:
    print("zaman aşımı: bağlantı gelmedi", flush=True)
    sys.exit(1)
c.settimeout(10)
veri = c.recv(1024)
print(f"bağlantı geldi: {adres}  veri: {veri!r}", flush=True)
c.sendall(b"ALINDI: " + veri)
c.close()
