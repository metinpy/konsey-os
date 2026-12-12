#!/usr/bin/env python3
# Ek harf bit eşlemleri (Yunan, Kiril, Vietnamca, noktalama): kurulu Noto Sans Mono (OFL) yazı tipinden 7x16 gri.
# Biçim: u32 adet, adet x u32 kod noktası (sıralı), adet x 112 bayt.
import struct, subprocess, unicodedata, os
FONT = "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf"
ARALIKLAR = [(0x0370, 0x03FF), (0x0400, 0x04FF), (0x1E00, 0x1EFF), (0x2010, 0x2027), (0x20AC, 0x20BD), (0x2116, 0x2116), (0x2122, 0x2122), (0x2190, 0x2193)]
kodlar, veriler = [], []
def ciz(c):
    return subprocess.check_output(["convert", "-size", "7x16", "xc:black", "-font", FONT, "-pointsize", "12", "-fill", "white",
                                    "-annotate", "+0+12", c, "-depth", "8", "gray:-"])
yok = ciz("\U000E0000")  # yazı tipinde olmayan karakterin görüntüsü
for bas, son in ARALIKLAR:
    for k in range(bas, son + 1):
        c = chr(k)
        if not unicodedata.name(c, "") or unicodedata.combining(c):
            continue
        v = ciz(c)
        assert len(v) == 112
        if v == yok or not any(v):
            continue
        kodlar.append(k); veriler.append(v)
hedef = os.path.join(os.path.dirname(os.path.abspath(__file__)), "kernel/varlik/ek_yazi.bin")
with open(hedef, "wb") as f:
    f.write(struct.pack("<I", len(kodlar)))
    f.write(b"".join(struct.pack("<I", k) for k in kodlar))
    f.write(b"".join(veriler))
print(len(kodlar), "harf")
