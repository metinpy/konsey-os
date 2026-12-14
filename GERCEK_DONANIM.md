# KonseyOS: USB bellekten, gerçek donanımda çalıştırma

## Ne yapıldı, ne denendi

- `./calistir_usb.sh`: UEFI (OVMF) üretici yazılımı + xHCI USB denetleyicisi + **USB depolama aygıtı** olarak
  `target/konsey-uefi.img`. UEFI üretici yazılımı USB'den okuyup çekirdeği RAM'e yükler (çekirdekte USB sürücüsü gerekmez).
  Bu düzende: zamanlayıcı, kripto sınamaları, rastgelelik, kullanıcı modu + 7 izolasyon testi, ağ ve TCP **geçti** (QEMU'da).
- İmaj GPT + EFI sistem bölümünden oluşan standart bir UEFI diskidir (`efi/boot/bootx64.efi`).
- Çekirdek **RAM'de çalışır ve hiçbir diske dokunmaz**: çekirdekte disk/NVMe/SATA sürücüsü yoktur. Bilgisayardaki dahili
  disklere yazma ihtimali bu yüzden yoktur (Tails'in "disk izi bırakma" ilkesiyle uyumlu).

## Gerçek bir bilgisayarda bugün ne olur (dürüst)

| Parça | Durum | Açıklama |
|-------|-------|----------|
| UEFI ile açılış | beklenen: çalışır | Secure Boot KAPALI olmalı (imaj imzasız). CSM gerekmez. |
| Ekran | beklenen: çalışır | UEFI GOP çerçeve tamponu kullanılır. |
| Zamanlayıcı kesmesi | **belirsiz** | PIC "sanal kablo" köprüsü QEMU'da çalışıyor. Birçok gerçek yonga setinde IOAPIC/APIC zamanlayıcısı gerekir. Çalışmazsa çekirdek `zamanlayıcı kesmesi gelmiyor` hata mesajıyla durur (sessizce takılmaz). |
| Klavye | **PS/2 + USB (xHCI)** | PS/2: dizüstü dahili klavyeler. USB: `usb.rs` xHCI + HID boot sürücüsü QEMU'da (PS/2 kapalıyken) ölçüldü. **Gerçek xHCI'larda (ör. HP OmniStudio Intel) DENENMEDİ**; hub arkası QEMU'da çalışır (gerçek hub'da DENENMEDİ); sıcak takma çalışmaz. |
| Fare | **PS/2 + USB (xHCI)** | Dizüstü touchpad/trackpoint çoğunlukla PS/2 uyumludur. QEMU'da ölçüldü; gerçek donanımda DENENMEDİ. Fare olmasa da klavye yeterlidir. |
| Arayüz | QEMU'da ölçüldü | Açılış ekranı + masaüstü (1280x720, 1280x800 denendi; 4K'da yazı 2x ölçeklenir, DENENMEDİ). Sorun varsa metin kipine döner. |
| Ağ (Intel e1000 ailesi) | **sürücü var, gerçek donanımda DENENMEDİ** | `e1000.rs`: 82540EM, 82574L, 82577/78/79 (Fujitsu Lifebook E751'deki 82579LM), I217/I218. QEMU'nun taklit ettiği e1000 ve e1000e kartlarıyla uçtan uca sınandı (DHCP, imzalı uzlaşı, Tor). **Gerçek 82579LM için Linux'un yaptığı ULP/ME çözümlerinin çoğu YOK**; bağlantı kurulmayabilir. Eklendi: bağlantı yoksa PHY güç kapatması temizlenip otomatik anlaşma yeniden başlatılır; `ag` komutu ve Sistem penceresi STATUS/CTRL/PHY kayıtlarını yazar (fotoğrafla teşhis için). |
| Ağ (Realtek RTL8125, ör. HP OmniStudio) | **YOK** | Sürücü yazılmadı (taklit edilemediği için sınanamaz, belgeleri açık değil). |
| Ağ (Wi-Fi) | **YOK, planlanmıyor** | Üretici yazılımı (firmware) ve WPA yığını gerekir; Intel BE200 için gerçekçi değil. |
| Rastgelelik | beklenen: çalışır | Gerçek işlemcilerde RDRAND/RDSEED vardır. Yoksa çekirdek ağı hiç açmaz. |
| Kapatma | var, gerçek donanımda DENENMEDİ | `kapat`: ACPI S5 (FADT PM1a_CNT + DSDT \_S5) ve öncesinde bilinen gizli verilerin silinmesi (QEMU'da RAM dökümüyle ölçüldü: işaret metni 0 kopya). `yenidenbaslat`: 8042 / ACPI sıfırlama. Gerçek üretici yazılımı farklı davranabilir. Silinmeyenler: çekirdek imajı, stack, sayfa tabloları, DMA tamponları. |
| BIOS (eski tip) önyükleme | QEMU'da sınandı | `tanilama_imaji.sh` ve `calistir.sh` BIOS imajı üretir (Lifebook E751 gibi eski dizüstüler). Gerçek BIOS'ta USB'den açılış denenmedi. |
| Tanılama imajı | hazır | `tanilama_imaji.sh`: gerçek makinede ne bulunduğunu (CPU, PCI, ACPI, kesme yolu) sayfa sayfa ekrana yazar; hiçbir şeyi ağa/diske yazmaz. |

**Sonuç (güncel):** Masaüstü, USB klavye/fare ve ağ tanılaması eklendi (QEMU'da ölçüldü). İmajı USB'ye yazıp açarsan çekirdeği, kabuğu ve (Intel e1000 ailesi kartlı bir makinede, şanslıysan) ağı
görürsün. **Fujitsu E751 üzerinde açılış, masaüstü, klavye, touchpad, kablolu ağ ve Tor çalıştı; diğer parçalar ve diğer makineler denenmedi.** Aşağıdaki tablonun "denenmedi" notları bu denemeden önce yazıldı. İlk adım olarak `tanilama_imaji.sh` imajını açıp raporu görmek
doğru yoldur; hangi sürücünün gerektiği orada çıkar.

## Gerçek donanıma gitmeden önce QEMU/VM'de deneme

- `./calistir_usb.sh` (QEMU + OVMF) zaten bu düzeni taklit eder.
- VirtualBox/VMware gibi bir sanal makinede denemek için: UEFI açık, ağ kartı olarak **virtio-net** (VirtualBox'ta
  "Paravirtualized Network (virtio-net)") seçilmeli, imaj sanal diske çevrilmeli. Bu denenmedi.

## USB belleğe yazma (SEN yaparsın: veri kaybı riski)

`target/konsey-uefi.img` (yaklaşık 2 MB) USB belleğe **ham disk imajı** olarak yazılır; bellekteki her şey silinir.
Yanlış diski seçmek, dahili diskin silinmesine yol açabilir.

- Windows'ta güvenli yol: **Rufus** ("Önyükleme seçimi → Seç" ile imajı seç, yazma kipi olarak **DD Görüntüsü** seç)
  veya **balenaEtcher**. İkisi de sistem diskini seçmenize izin vermez ve yazdıktan sonra doğrular.
- Yazmadan önce bellek harflerini ve boyutunu Dosya Gezgini'nden kontrol et. Önemli dosyaların varsa yedekle.
- Bilgisayarı USB'den açmak için önyükleme menüsüne gir (genellikle F12/F10/Esc) ve **UEFI: <USB belleğin adı>** seçeneğini seç.
  **Secure Boot kapalı** olmalıdır.
- Bu imaj güvenlik açısından denetlenmemiş bir araştırma çekirdeğidir; hayati önem taşıyan iş için kullanma.
