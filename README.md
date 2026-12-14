<div align="center">

# KonseyOS

**Rust ile sıfırdan yazılan, ağa yalnızca Tor üzerinden çıkan, Türkçe bir işletim sistemi.**

Linux dağıtımı değil: kendi çekirdeği, sürücüleri, Tor istemcisi, masaüstü ve tarayıcısı var.

![KonseyOS açılış ekranı](docs/acilis.png)

</div>

> [!WARNING]
> **Bu bir araştırma projesidir. Hayatın, işin ya da özgürlüğün anonimliğe bağlıysa bunu kullanma;
> [Tails](https://tails.net) ya da [Whonix](https://www.whonix.org) kullan.** KonseyOS güvenlik denetiminden geçmedi.

## İçindekiler

- [Ekran görüntüleri](#ekran-görüntüleri)
- [Neden?](#neden)
- [Neden Rust?](#neden-rust)
- [Neler var](#neler-var)
- [Nasıl çalışıyor](#nasıl-çalışıyor)
- [Gerçek donanım](#gerçek-donanım)
- [Derleme ve çalıştırma](#derleme-ve-çalıştırma)
- [Sınırlar](#sınırlar)
- [Katkı](#katkı)

## Ekran görüntüleri

| Masaüstü ve kabuk | Tarayıcı |
|:---:|:---:|
| ![Masaüstü](docs/masaustu.png) | ![Tarayıcı](docs/tarayici.png) |

![Hacker News, JavaScript açıkken](docs/haber.png)

*Görüntüler sanal makineden (QEMU) alındı; web sayfaları gerçek Tor ağı üzerinden açıldı.*

## Neden?

Bir sayfa açmak için çalışan genel amaçlı bir sistemde milyonlarca satır kod, onlarca servis ve diske yazan sayısız parça vardır.
Anonimlik araçları bunu yapılandırmayla kısıtlar. KonseyOS soruyu tersinden soruyor:

> **Sistemde baştan yalnızca gerekenler olsaydı?**

- **Tor dışında yol yok.** Çıkış filtresi ARP, DHCP ve onaylı Tor rölelerine TCP dışında hiçbir şeyi ağa bırakmaz. DNS sorgusu, NTP, ICMP, IPv6 yok.
- **Disk yok.** Disk sürücüsü yazılmadı; sistem RAM'de çalışır, kapanınca geriye bir şey kalmaz.
- **Kimlik yok.** MAC adresi her açılışta rastgele. Kamera ve mikrofon desteği bilerek yok.
- **Anlaşılır boyut.** Projenin kendi Rust kodu yaklaşık 19 bin satır: bir kişinin baştan sona okuyabileceği ölçek.
- **Türkçe.** Arayüz, kabuk, hata iletileri, belgeler.

Küçük olmak tek başına güvenli olmak demek değildir: olgun sistemler yıllardır saldırı altında sınanıyor, bu proje sınanmadı.
Burası o fikrin denendiği ve ölçüldüğü yer.

## Neden Rust?

| Sorun | Rust'ın katkısı |
|-------|-----------------|
| Ağdan gelen her bayt düşmanca olabilir (Tor hücresi, TLS, HTML, resim, video) | Sınır denetimi ve sahiplik kuralları, tampon taşması ve serbest bırakılmış belleği kullanma hatalarının çoğunu derlemede ya da panikle durdurur |
| İşletim sistemi yazılırken altta kütüphane yok | `no_std` ile çalışma zamanı ve çöp toplayıcı olmadan doğrudan donanımın üstünde çalışır |
| Donanıma dokunmak kaçınılmaz | `unsafe` gereken yerler işaretlidir; incelemede nereye bakılacağı bellidir |
| Anahtarlar RAM'de kalmamalı | Belleğin ne zaman bırakıldığı belirlidir; bırakılan bellek sıfırlanır |
| Olgun parçalar lazım | rustls, RustCrypto, smoltcp gibi `no_std` kütüphaneler kullanılabiliyor |

Rust sihir değil: mantık hatalarını yakalamaz, `unsafe` bloklar yine dikkat ister ve JavaScript motoru (QuickJS) **C** ile
yazılmıştır. Bu yüzden o motor, ağa erişimi olmayan ayrı bir süreçte çalışır.

## Neler var

| Alan | İçerik |
|------|--------|
| **Çekirdek** | x86_64, kullanıcı modu (ring 3), süreç başına adres uzayı, W^X, NX/SMEP/SMAP (işlemci destekliyorsa) |
| **Tor** | Kendi istemcisi: sabitlenmiş otoriteler, imzalı uzlaşı doğrulaması, ntor, 3 atlamalı devre; DNS çıkışta |
| **Masaüstü** | Açılış ekranı, üst panel, dock, sürüklenebilir pencereler, Türkçe Q klavye, kabuk |
| **Tarayıcı** | Sekmeler, sade bir CSS motoru, yan yana sütunlar, JPEG/PNG, H.264 + AAC video, "Yeni kimlik" |
| **JavaScript** | QuickJS, yalıtılmış süreçte. **Varsayılan kapalı**, `JS` düğmesiyle açılır |
| **Sürücüler** | Intel e1000 ailesi, virtio-net, xHCI (USB klavye/fare), PS/2, Intel HD Audio |

## Nasıl çalışıyor

```mermaid
flowchart TB
    subgraph U["Kullanıcı modu (ring 3)"]
        JS["QuickJS + küçük DOM<br/>ağ erişimi yok"]
    end
    subgraph K["Çekirdek (Rust, no_std)"]
        UI["Masaüstü ve tarayıcı"] --> TOR["Tor istemcisi ve TLS"]
        TOR --> NET["TCP/IP"]
        NET --> F["Çıkış filtresi"]
        F --> DRV["Ağ sürücüsü"]
    end
    UI <--> JS
    DRV --> G["Giriş rölesi"] --> M["Orta röle"] --> E["Çıkış rölesi"] --> W["Site"]
```

Açılışta sırasıyla: kesmeler ve bellek, kripto bilinen-cevap sınamaları, rastgelelik kaynakları, süreç yalıtımı sınamaları,
ağ ve USB. Sınamalardan biri geçmezse masaüstü açılmaz.

## Gerçek donanım

**Fujitsu E751** üzerinde denendi:

| Parça | Sonuç |
|-------|-------|
| USB'den açılış, açılış ekranı, masaüstü | çalıştı |
| Dahili klavye ve touchpad | çalıştı |
| Kablolu ağ ve Tor bağlantısı | çalıştı |
| Tarayıcı, ses, video, kapatma | bu makinede henüz doğrulanmadı |

Başka bir bilgisayarda denemedik. Wi-Fi ve Realtek ağ kartı sürücüsü yok. Ayrıntı: [GERCEK_DONANIM.md](GERCEK_DONANIM.md).

## Derleme ve çalıştırma

Debian/Ubuntu ya da Windows'ta WSL2:

```bash
sudo apt install build-essential qemu-system-x86 ovmf
# rustup: https://rustup.rs  (doğru nightly sürümü rust-toolchain.toml'dan kendiliğinden kurulur)
```

```bash
git clone https://github.com/metinpy/konsey-os.git
cd konsey-os
cargo build -p kullanici --release --target x86_64-unknown-none
cargo build -p kernel --release --target x86_64-unknown-none
cargo run -q -p boot --release -- target/x86_64-unknown-none/release/kernel target/konsey-bios.img target/konsey-uefi.img
```

Sanal makinede aç:

```bash
qemu-system-x86_64 -machine accel=kvm:tcg -cpu max -m 2048 \
  -drive format=raw,file=target/konsey-bios.img \
  -netdev user,id=n0 -device virtio-net-pci,netdev=n0,disable-modern=on \
  -serial file:seri.log
```

Açılınca **Bağlan** ile Tor'a bağlan (yaklaşık 1 dakika), sonra **Tarayıcı**'yı aç.

**USB'den gerçek bilgisayarda:** `konsey-uefi.img` (ya da eski BIOS için `konsey-bios.img`) dosyasını Rufus'ta **DD kipiyle**
ya da balenaEtcher ile belleğe yaz. **Bellekteki her şey silinir.** UEFI makinede Secure Boot kapalı olmalı.

## Sınırlar

- Güvenlik denetimi yapılmadı; kripto ve TLS kütüphaneleri dahil hiçbir parça bu kullanım için denetlenmedi.
- Tor Browser ile aynı parmak izine sahip değil; siteler KonseyOS'u ayırt edebilir.
- Tarayıcı Chrome değil: YouTube ve Gmail gibi uygulamalar, kaydırdıkça yüklenen içerik, fareyle açılan menüler çalışmaz.
- Açılışlar arasında hiçbir şey saklanmaz (bilinçli).

Ölçülen ve ölçülmeyen her şey: [T7_RAPOR.md](T7_RAPOR.md).

## Depoda ne nerede

| Yol | İçerik |
|-----|--------|
| `kernel/` | Çekirdek, Tor, TLS, tarayıcı, masaüstü |
| `user/` | Kullanıcı modu programı ve yalıtım sınamaları |
| `js/` | QuickJS bağlayıcısı ve küçük DOM |
| `vendor/` | Üçüncü taraf kod (QuickJS, AAC çözücü) |
| `boot/` | BIOS/UEFI imajı üreten araç |
| `*.sh`, `*.py` | Deneme ve ölçüm betikleri (bazıları yazarın makinesindeki yardımcı araçlara bağlıdır) |

Belgeler: [Kullanım kılavuzu](KULLANIM_KILAVUZU.md) · [Tor yol haritası](TOR_YOLHARITASI.md) · [Yama takibi](YAMA_TAKIBI.md)

## Katkı

En çok yardım gereken yerler:

1. Farklı bilgisayarlarda deneme ve açılış fotoğraflarıyla hata raporu
2. Ağ kartı sürücüleri (Realtek, Wi-Fi)
3. Güvenlik incelemesi: çıkış filtresi, Tor istemcisi, süreç yalıtımı
4. Tarayıcıda CSS ve DOM kapsamı

Değişiklik göndermeden önce `./acilis_dene.sh` sınamaları geçmeli.

## Lisans

[GPL-3.0](LICENSE). `vendor/` altındaki kod kendi lisansını korur: QuickJS (MIT), AAC çözücü (Apache-2.0).
Ek harf bit eşlemleri Noto Sans Mono (SIL OFL) yazı tipinden üretilmiştir.
