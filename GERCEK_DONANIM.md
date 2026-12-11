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
| Klavye | **kısmen** | Yalnızca PS/2 (çoğu dizüstünün dahili klavyesi). **USB klavye çalışmaz** (xHCI + HID sürücüsü yok). |
| Ağ | **YOK** | Çekirdekte yalnızca `virtio-net` var (sanal makine kartı). Gerçek kartlar (Intel e1000e/I219, Realtek r8169...) için sürücü yazılmadı. **Wi-Fi ayrıca çok büyük iş** (firmware, WPA). Ağ olmadan Tor da çalışmaz. |
| Rastgelelik | beklenen: çalışır | Gerçek işlemcilerde RDRAND/RDSEED vardır. Yoksa çekirdek ağı hiç açmaz. |
| Kapatma | eksik | ACPI kapatma ve kapanışta RAM silme yok; güç düğmesiyle kapatılır. RAM kendiliğinden boşalır ama bu bir "silme" garantisi değildir. |

**Sonuç:** Şu an imajı USB'ye yazıp açarsan çekirdeği, kripto ve izolasyon sınamalarını ve kullanıcı modu çıktısını görürsün;
fakat **ağ ve Tor gerçek donanımda çalışmaz**. Gerçek ağ için sıradaki iş bir USB-Ethernet veya yaygın bir PCIe kartı sürücüsüdür.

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
