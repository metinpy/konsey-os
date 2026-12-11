#!/usr/bin/env python3
"""RAM dökümünde bir işaret metnini ASCII/UTF-8 ve UTF-32LE olarak sayar (kapat sonrası silme ölçümü).
Kullanım: ara_ram.py dosya ISARET"""
import sys

dosya, isaret = sys.argv[1], sys.argv[2]
desenler = {"ASCII/UTF-8": isaret.encode(), "UTF-32LE": isaret.encode("utf-32-le")}
sayac = {k: 0 for k in desenler}
parca = 8 * 1024 * 1024
tutma = 256
onceki = b""
with open(dosya, "rb") as f:
    while True:
        veri = f.read(parca)
        if not veri:
            break
        blok = onceki + veri
        for k, d in desenler.items():
            sayac[k] += blok.count(d)
        # sınırda kalan eşleşmeleri iki kez saymamak için kuyruğu kısa tut; desen uzunluğundan kısa kuyruk
        onceki = blok[-(len(isaret) * 4):]
        # kuyrukta tam eşleşme varsa blok.count'ta sayıldı; onceki ile yeniden sayılmasın diye eşleşmeleri çıkar
        for k, d in desenler.items():
            sayac[k] -= onceki.count(d)
print(sayac)
