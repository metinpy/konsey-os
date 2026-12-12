# KonseyOS gece planı (2026-12-12)

Kural: soru sormadan çalışılır. Her adımın bir BİTİŞ ÖLÇÜTÜ vardır; ölçülmeden "yapıldı" yazılmaz. Yapılamayanlar sonda gerekçesiyle listelenir.

## 0. Hazırlık (yapıldı)
- NX/SMEP/SMAP açma ve kullanıcı belleği erişiminin `stac`/`clac` ile sarılması yazıldı ve derlendi. **Bitiş ölçütü:** açılışta
  "CPU korumaları (geri okundu)" satırı + 7 izolasyon saldırısı ve `hello` hâlâ geçiyor.

## 1. Görsel arayüz (masaüstü) — ana iş
Hedef: tek bir ekranda, KonseyOS logolarıyla, farenin/klavyenin kullanılabildiği bir masaüstü. Her şey çerçeve tamponunda, kendi yazdığımız
küçük bir pencere sistemiyle (tarayıcı/GPU yok).
1. **Logo hazırlığı:** `~/tails-fork/konseyos/` içindeki `konseyos-logo.svg`, `konseyos-splash.svg`, `konseyos-wallpaper.svg` dosyaları
   derleme adımında (`rsvg-convert`) ham bit eşlemlere çevrilir ve çekirdeğe gömülür (logo: şeffaf, duvar kâğıdı: yeşil tema).
   Bitiş ölçütü: üç görsel QEMU ekran görüntüsünde doğru görünür.
2. **Çizim katmanı (`grafik.rs`):** piksel/dikdörtgen/bit eşlem/alfa karışımı, çözünürlüğe göre ölçekleme (duvar kâğıdı ve logo
   ekrana uydurulur), yazı çizimi (mevcut Noto bitmap yazı tipi).
3. **Açılış ekranı:** logo + ilerleme çubuğu + "Kripto sınamaları / Rastgelelik / Ağ aygıtı" adımları (kısa), sonra masaüstü.
4. **Masaüstü:** üst panel (logo, "KonseyOS", Tor durumu: bağlı/değil + giriş rölesi, ağ: IP/MAC, saat), alt dock (düğmeler: Kabuk,
   Tor'a Bağlan, IP'm, Ara, Sayfa Aç, Sistem Bilgisi, Kapat, Yeniden Başlat).
5. **Pencereler:** kabuk penceresi (mevcut terminal motoru pencerenin içine alınır), sayfa görüntüleyici penceresi (HTML→metin),
   bilgi penceresi (sürüm, güvenlik durumu: SMEP/SMAP/NX, kapat). Başlık çubuğu, odak, taşıma (sürükle), kapatma.
6. **Fare (PS/2):** IRQ12, 3 bayt paketler, yazılım imleci (altındaki pikselleri kaydedip geri koyar), tıklama ile düğmeler/pencereler.
   Klavye kısayolları fareye gerek bırakmaz (Alt+Tab pencere değiştir, F1 yardım).
7. **Bitiş ölçütü:** QEMU'da (fare olayları ve tuşlar `sendkey`/monitör ile) masaüstü açılır, düğmeye tıklanınca `baglan`/`ip` çalışır ve
   sonuç penceresi görünür; ekran görüntüleri kaydedilir. Gerçek donanım: DENENMEDİ (kullanıcı yarın dener).

## 2. Dayanıklılık (fuzz) ve hata temizliği
- Ayrıştırıcılar (TLS ServerHello/CERTS/uzlaşı/HTML/URL/ikili hücre) rastgele ve bozuk girdiyle açılışta sınanır; **panik = hata**.
- Bitiş ölçütü: N bin rastgele girdide panik yok; bulunan her hata düzeltilir ve test olarak kalır.

## 3. USB klavye (xHCI + HID)
- xHCI başlatma (halkalar, komut/olay kuyruğu, port tarama, cihaz sayma, HID önyükleme protokolü klavye), yoklamalı.
- Bitiş ölçütü: QEMU'da `qemu-xhci` + `usb-kbd` ile tuşlar kabuğa ulaşır (HP OmniStudio gibi PS/2'siz makineler için).
- Sınır: gerçek xHCI denetleyicilerinde (Intel Meteor Lake) denenmeden çalışması garanti DEĞİLDİR.

## 4. Ağ kartı tanılaması (gerçek donanım için)
- e1000e: PHY kayıtları (MDIC), STATUS/CTRL, bağlantı hızı/dupleks `ag` komutunda ve açılışta görünür; link yoksa nedenini ipucuyla yazar.
- Bitiş ölçütü: QEMU'da değerler doğru okunur. Gerçek 82579LM'de çalışacağı GARANTİ EDİLMEZ.

## 5. Web kipi TLS parmak izi
- Tor Browser/Firefox'a yakın ClientHello (özel TLS istemcisini profil olarak yeniden kullanma) — yalnızca gerçek bir Firefox
  yakalaması elde edilebilirse yapılır; elde edilemezse "yapılamadı" yazılır (tahminle taklit edilmez).

## 6. Teslim
- BIOS (Lifebook E751 gibi eski makineler) ve UEFI imajları üretilir, Windows klasörüne konur, SHA-256 yazılır, `SendUserFile` ile gönderilir.
- Dokümanlar (README, T7 raporu, GERCEK_DONANIM, kullanım kılavuzu) güncellenir; hepsi commit edilir.
- **Kullanıcı için "yarın deneme" kılavuzu:** USB'ye yazma (Rufus DD), önyükleme anahtarları, ilk 5 dakikada ne beklenir, sorun olursa hangi
  fotoğrafı göndermeli.

## 7. EN SONDA: diğer işletim sistemleriyle karşılaştırma
Redox, Asterinas, Theseus, Tock, Hermit, Hubris/Embassy (Rust OS'ler) ve Tails, Whonix, Qubes OS (anonimlik odaklı). Eksenler: hedef,
olgunluk, donanım desteği, ağ/anonimlik tasarımı, güvenlik denetimi, uygulama ekosistemi, gerçek kullanıma hazırlık. Dürüst sonuç:
KonseyOS'un nerede farklı olduğu ve nerede geride kaldığı, kanıtlarıyla.

## Yapılamayacaklar (baştan açık)
- Gerçek donanımda deneme (makinelere erişimim yok).
- Üçüncü taraf güvenlik denetimi.
- JavaScript/CSS/görsel yükleyen tam tarayıcı (bilinçli olarak yok).
- Wi-Fi sürücüsü, Realtek RTL8125 sürücüsü (belge/taklit yok → sınanamaz).
- Açılışlar arası kalıcı giriş rölesi (yazılabilir depolama yok).


## SONUÇ (sabaha doğru)

Yapıldı ve ÖLÇÜLDÜ (QEMU): NX/SMEP/SMAP; masaüstü + açılış ekranı + logolar; PS/2 ve USB fare/klavye; dock düğmeleriyle Tor bağlantısı;
fuzz sınaması; ağ kartı PHY tanılaması; BIOS ve UEFI imajları; tekrarlanabilir derleme.
Yapılamadı: gerçek donanım denemesi, üçüncü taraf denetimi, Wi-Fi/RTL8125, web kipi TLS parmak izi (gerçek tarayıcı yakalaması yok),
USB hub/sıcak takma. Ayrıntı: T7_RAPOR.md "Güncelleme 3", KULLANIM_KILAVUZU.md, KARSILASTIRMA.md.
