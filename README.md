# KonseyOS

**Sıfırdan Rust ile yazılmış, yalnızca Tor üzerinden ağa çıkan, Türkçe arayüzlü bir işletim sistemi.**

Linux değil, bir dağıtım değil: çekirdek, sürücüler, Tor istemcisi, masaüstü ve tarayıcı bu depoda.

![KonseyOS masaüstünde tarayıcı, Tor üzerinden açılmış bir site](docs/tarayici.png)

> [!WARNING]
> **Bu bir araştırma projesidir. Gerçek anonimlik ihtiyacı için kullanmayın.** Güvenlik denetiminden geçmedi ve
> gerçek donanımda henüz denenmedi; tüm sınamalar sanal makinede (QEMU) yapıldı. Ölçülen ve ölçülmeyen her şey
> [T7_RAPOR.md](T7_RAPOR.md) içinde yazılı.

## Neler var

| Alan | İçerik |
|------|--------|
| **Çekirdek** | x86_64, `no_std` Rust. Kullanıcı modu (ring 3), süreç başına adres uzayı, W^X, NX/SMEP, serbest bırakılan belleği sıfırlama |
| **Tor** | Kendi istemcisi: sabitlenmiş otoriteler, imzalı uzlaşı doğrulaması, ntor, 3 atlamalı devre. DNS çıkış rölesinde çözülür |
| **Ağ kısıtı** | Çıkış filtresi yalnızca ARP, DHCP ve onaylı Tor rölesine TCP geçirir. MAC her açılışta rastgele |
| **Masaüstü** | Üst panel, dock, sürüklenebilir pencereler, Türkçe Q klavye, kabuk |
| **Tarayıcı** | Sekmeler, sade bir CSS motoru, yan yana sütunlar, JPEG/PNG, H.264 + AAC video |
| **JavaScript** | QuickJS, ağa erişimi olmayan ayrı bir süreçte. **Varsayılan olarak kapalı**, `JS` düğmesiyle açılır |
| **Sürücüler** | virtio-net, Intel e1000 ailesi, xHCI (USB klavye/fare), PS/2, Intel HD Audio |

![Hacker News, JavaScript açıkken](docs/haber.png)

## Derleme ve çalıştırma

Gerekenler (Debian/Ubuntu ya da Windows'ta WSL2):

```bash
sudo apt install build-essential qemu-system-x86 ovmf
# rustup: https://rustup.rs  (doğru nightly sürümü rust-toolchain.toml'dan kendiliğinden kurulur)
```

Derle ve imajı üret:

```bash
git clone https://github.com/metinpy/konsey-os.git
cd konsey-os
cargo build -p kullanici --release --target x86_64-unknown-none
cargo build -p kernel --release --target x86_64-unknown-none
cargo run -q -p boot --release -- target/x86_64-unknown-none/release/kernel target/konsey-bios.img target/konsey-uefi.img
```

Pencerede aç:

```bash
qemu-system-x86_64 -machine accel=kvm:tcg -cpu max -m 2048 \
  -drive format=raw,file=target/konsey-bios.img \
  -netdev user,id=n0 -device virtio-net-pci,netdev=n0,disable-modern=on \
  -serial file:seri.log
```

Açılınca alttaki **Bağlan** simgesiyle Tor'a bağlan (yaklaşık 1 dakika), sonra **Tarayıcı**'yı aç.
`./calistir.sh` aynı derlemeyi ekransız (test için) çalıştırır.

## Sınırlar

- Gerçek donanımda **hiçbir parça denenmedi**. Wi-Fi ve Realtek ağ kartı sürücüsü yok.
- Tarayıcı Chrome değildir: YouTube, Gmail gibi uygulamalar, kaydırdıkça yüklenen içerik ve fareyle açılan menüler çalışmaz.
- Disk sürücüsü yok; açılışlar arasında hiçbir şey saklanmaz (bilinçli).
- Tor Browser ile aynı parmak izine sahip değildir; web tarafındaki TLS ayırt edilebilir.
- Kripto ve TLS kütüphaneleri dahil hiçbir parça denetlenmedi.

## Depoda ne nerede

| Yol | İçerik |
|-----|--------|
| `kernel/` | Çekirdek, Tor, TLS, tarayıcı, masaüstü |
| `user/` | Kullanıcı modu programı ve izolasyon sınamaları |
| `js/` | QuickJS bağlayıcısı (`motor.c`) ve küçük DOM (`dom.js`) |
| `vendor/` | Üçüncü taraf kod (QuickJS, AAC çözücü) |
| `boot/` | BIOS/UEFI imajı üreten araç |
| `*.sh`, `*.py` | Deneme ve ölçüm betikleri (bazıları yazarın makinesindeki yardımcı araçlara bağlıdır) |

Belgeler: [Kullanım kılavuzu](KULLANIM_KILAVUZU.md) · [Ölçüm raporu](T7_RAPOR.md) · [Tor yol haritası](TOR_YOLHARITASI.md) ·
[Gerçek donanım](GERCEK_DONANIM.md) · [Yama takibi](YAMA_TAKIBI.md)

## Katkı

Yardıma en çok ihtiyaç olan yerler:

1. **Gerçek donanımda deneme** ve açılış fotoğrafları / hata raporu
2. Ağ kartı sürücüleri (Realtek, Wi-Fi)
3. Güvenlik incelemesi: çıkış filtresi, Tor istemcisi, süreç yalıtımı
4. Tarayıcıda CSS ve DOM kapsamı

Değişiklik göndermeden önce `./acilis_dene.sh` sınamalarının geçtiğinden emin ol.

## Lisans

[GPL-3.0](LICENSE). `vendor/` altındaki kod kendi lisansını korur: QuickJS (MIT), AAC çözücü (Apache-2.0).
Ek harf bit eşlemleri Noto Sans Mono (SIL OFL) yazı tipinden üretilmiştir.
