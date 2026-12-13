# T7 raporu: anonimlik şartnamesinin yeniden ölçümü

Tarih: 2026-12-11. Ölçüm ortamı: **yalnızca QEMU** (virtio-net, kullanıcı-kipi ağ, gerçek internet). Gerçek donanımda
**hiçbir şey ölçülmedi**. Şartname Tails dönemi için yazılmıştı; her madde burada Rust çekirdeği için yorumlandı,
karşılığı olmayanlar "uygulanamaz" diye açıkça yazıldı. Kanıt dosyaları (`t7/`, git dışı): `kosu1.pcap`
(SHA-256 `754fbe8d…ee256`, 5679 paket), `kosu1.seri.log` (SHA-256 `146889fe…87327`).

## Sonuç tablosu

| No | Madde | Sonuç | Kanıt ve kapsam |
|----|-------|-------|-----------------|
| G1 | Tüm trafik Tor'a giden TCP | **geçti** (QEMU, tek koşu) | 5679 paket: 5671 TCP, 4 DHCP, 4 ARP. DNS, ICMP, IPv6, NTP, başka UDP: 0. 12 dış TCP hedefinin 10'u güncel uzlaşıdaki Tor röleleri, 2'si çekirdeğe sabitlenmiş ama artık kapalı yedek röleler (bağlantı kurulamadı). Hiçbiri "röle olmayan" değil. |
| G2 | Tor dışı doğrudan bağlantı başarısız | **geçti** | `1.1.1.1:443` ve `10.0.2.2:7777` doğrudan TCP denemeleri engellendi; 8 ham sızıntı çerçevesi (DNS×2, NTP, ICMP, izinsiz TCP×2, IP parçası, IPv6) cihaz katmanında düşürüldü; yakalamada bu hedeflere 0 paket. |
| G3 | Yerelde DNS yok, ad çözümleme Tor içinde | **geçti** | Yakalamada UDP/53 yok; 53. porta tek TCP bağlantısı, o portu OR portu yapan bir Tor rölesine TLS el sıkışması (analizör düzeltildi, bkz. aşağıda). Çıkış rölesi `icanhazip.com`'u çözüp bağlandı; geçersiz ad çıkışta `RESOLVEFAILED` döndü. |
| G4 | Her açılışta rastgele MAC | **geçti** (virtio-net) | Koşu 1: `92:a7:2b:83:a8:00`, koşu 2: `16:86:96:98:d6:64`. İkisinde de yerel yönetilen bit açık, çoklu yayın biti kapalı. Gerçek ağ kartı sürücüsü yok, orada ölçülemez. |
| G5 | Saat dilimi UTC, genel ana makine adı | **kısmen / büyük ölçüde geçti** | DHCP paketlerinde ana makine adı (12), satıcı sınıfı (60), FQDN (81), UUID (97) seçeneği yok. İstemci kimliği (61) yalnızca rastgele MAC. Çekirdekte saat dilimi ve ana makine adı kavramı yok; RTC UTC varsayılır. Tor NETINFO'da saat 0 gönderilir, TLS SNI rastgele. |
| G6 | RAM'de çalışma, disk yok, kapanışta silme | **kısmen** | Çekirdekte depolama aygıtı sürücüsü yok (kaynak taraması: virtio-blk/AHCI/NVMe/ATA yok), yani oturum diske yazamaz. Serbest bırakılan yığın ve süreç kareleri sıfırlanıyor (açılış sınaması). **Kapanışta RAM silme yok** (kapatma kodu da yok); bellek dökümü sınaması yapılmadı. |
| G7 | Kendiliğinden dış bağlantı yok | **geçti** (çekirdek kapsamında) | `tcpip::baglan` yalnızca `tor_dizin.rs`'ten (2 yer) ve bilerek engellenen G2 sınamasından çağrılıyor. Güncelleme, telemetri, hata raporu kodu yok. Çıkış filtresi başka her şeyi düşürür. Not: açılışta yedek röle IP'mizi görür (Tor'da da öyle). |
| G8 | Tor Browser parmak izi | **uygulanamaz** | Çekirdekte tarayıcı yok. |
| G9 | Ek araçlar yalnızca Tor üzerinden | **uygulanamaz** | Araçlar (torkit) Tails tabanlıydı ve çekirdeğe entegre değil. |
| G10 | Önceki sürümle fark belgeli | **uygulanamaz** | Çekirdek sıfırdan yazıldı, fork değil. Bağımlılıkların lisans denetimi **yapılmadı**. |
| G11 | Yeniden üretilebilir derleme | **kısmen geçti** | Aynı kaynaktan, temiz ve farklı hedef dizininde ikinci derleme: çekirdek ELF'i **birebir aynı** (SHA-256 `2c3b0225a86c63f719a4bfc206f17cd2f4befc54a3d6c02bc59fd62b018e683f`, 1 329 584 bayt). Kapsam: aynı makine, aynı yol, aynı derleyici. **Derleyici tarihe sabitli değil** (`channel = "nightly"`; kullanılan `rustc 1.102.0-nightly e25a27c33 2026-12-10`); başka bir makinede/zamanda aynı sonuç garanti değil. Önyükleme imajı (bootloader) ayrıca ölçülmedi. |
| G12 | Güvenlik yamaları izlenir | **açık** | Süreç yok. 173 bağımlılık, kilitli (`Cargo.lock` izleniyor) ama güncelleme izleyen biri/süreci yok. |

## Ölçüm sırasında bulunan ve düzeltilenler

- **Analizör yanlış alarmı:** 53. portlu bir Tor rölesi DNS sanıldı. `pcap_analiz.py` artık akış TLS ile başlıyorsa DNS saymıyor.
- **Hedef doğrulaması:** `role_dogrula.py` eklendi: yakalamadaki her TCP hedefini uzlaşıyla ve çekirdeğe sabit listeyle karşılaştırır.
  İlk çalışmada 2 hedef uzlaşıda yok görünüyordu; bunların sabit listedeki kapalı yedekler olduğu kaynak ve yakalamadan doğrulandı
  (bağlantı kurulamadı), tahminle kabul edilmedi.
- **Önceki tuzaklar:** `grep` ile "1.1.1.1" aramasında noktalar joker olduğu için sahte eşleşme çıktı (`193.91.164.188`); tam eşleşmeyle 0 paket.
- **Temizlik:** Doğrulanmamış röle listesiyle çalışan eski sınama kodu çekirdekten silindi.

## Şartnamenin ölçmediği ama anonimliği doğrudan etkileyen açık konular

1. **TLS parmak izi (ARTIK RÖLE BAĞLANTISI İÇİN ÇÖZÜLDÜ, bkz. Güncelleme 2):** eskiden çekirdeğin TLS ClientHello'su (rustls) gerçek Tor istemcisininkine benzemiyordu; ağı izleyen taraf "Tor trafiği" olduğunu zaten bilir (relay IP'leri herkese açık), ama bu istemcinin *normal Tor kullanıcılarından ayırt edilebilir* olması anonimlik kümesini küçültür. **Ölçülmedi, giderilmedi.**
2. **Giriş rölesi kalıcılığı (guard) yok:** her açılışta yeni giriş rölesi seçiliyor; Tor'un asıl tasarımında bu bir güvenlik özelliği. USB'de kalıcı durum tasarlanmadı.
3. **Saat:** RTC güvenilmez; uzlaşı ±1 gün toleransla kabul ediliyor, en çok ~1 günlük imzalı uzlaşı yeniden oynatılabilir.
4. **Yol seçimi basit:** yalnızca bant genişliğiyle orantılı; Tor'un konum ağırlıkları, aile kuralları, aynı-/16 dışındaki kısıtlar yok.
5. **Devre yeniden kullanımı yok:** her `tor_baglan` yeni 3 atlamalı devre kurar (yalıtımlı ama yavaş), akış zaman aşımı yok.
6. **Uygulama yok:** çekirdekte tarayıcı/uygulama yok; HTTPS için TLS'in Tor akışının üzerine taşınması gerekiyor (şu an yalnızca düz HTTP denendi). Kullanıcı bugün bununla internette gezinemez.
7. **Kripto denetlenmemiş:** TLS ve RSA/Ed25519 için saf Rust paketleri; `rustls-rustcrypto 0.1.0-pre.0` ön sürüm. Zamanlama yan kanalları incelenmedi.
8. **Savunma derinliği:** KPTI/SMEP/SMAP yok; çekirdek (ring 0) kodu çıkış filtresini atlayabilir. Filtre hatalı uygulamaya karşı korur, ele geçirilmiş çekirdeğe karşı değil.
9. **Gerçek donanım:** gerçek ağ kartı sürücüsü (virtio-net dışında yok), USB klavye, IOAPIC/ACPI, gerçek donanımda zamanlayıcı ve rastgelelik kaynakları denenmedi. USB'den önyükleme yalnızca QEMU'da (OVMF) denendi.
10. **Kapatma:** ACPI kapatma ve RAM silme yok; cihaz fişten çekilirse RAM'in kalıntıları (soğuk önyükleme saldırısı) silinmez.
11. **Köprü/sansür:** Tor köprüleri (bridge) ve sansürlü ağ desteği yok.
12. **Tek koşu:** G1/G2/G3 ölçümü tek bir tam koşuya dayanıyor; tekrarlanabilirlik için farklı zamanlarda daha çok koşu gerekir.

## Genel hüküm

Çekirdek, QEMU içinde gerçek Tor ağıyla çalışıyor: imzalı uzlaşıyı doğruluyor, 3 atlamalı devre kuruyor, çıkıştan gerçek istek yapıyor ve
başka hiçbir yoldan paket çıkarmıyor. Bu, "anonimlik tabanının sağlam olması" yolunda ölçülebilir bir ilerlemedir. **Ancak şu an bir işletim
sistemi değil, bir Tor istemcisi taşıyan araştırma çekirdeğidir; gerçek donanımda denenmedi, denetlenmedi, kullanıcıya dönük uygulaması yok.
Gerçek bir anonimlik ihtiyacı için kullanılmamalıdır.**

## Güncelleme (sonraki iş): HTTPS Tor üzerinde

Madde 6'daki "HTTPS yok" kısmen giderildi: TLS artık Tor akışı üzerinde web kipinde çalışıyor (gerçek sertifika zinciri, ad ve süre
doğrulaması; kök sertifikalar `webpki-roots`/Mozilla). QEMU'da: check.torproject.org `IsTor:true`, example.com 200; sertifika sınamaları
(yanlış ad, süresi dolmuş, bilinmeyen yayıncı) 3/3 sertifika hatasıyla reddedildi, kontrol bağlantısı kabul edildi; yakalamada DNS yok, dış
hedeflerin hepsi Tor rölesi. Açık kalanlar: kullanıcıya dönük uygulama/kabuk yok; `webpki-roots` denetlenmemiş tedarik zinciri bağımlılığı;
yönlendirme/çerez/JavaScript yok; "güvenilir saat" RTC'nin imzalı uzlaşı penceresine sıkıştırılmışıdır (hâlâ pencere kadar belirsizlik).
(`badssl.com` süresi-dolmuş/kendinden imzalı sitelerine Tor çıkışlarından bağlanılamadı; bu nedenle o iki durum canlı siteyle değil,
yukarıdaki saat/kök sınamalarıyla ölçüldü.)

## Güncelleme 2 (2026-12-12): açık konuların durumu

Yukarıdaki "açık konular" listesindeki her madde için SONUÇ (ölçüm kanıtıyla; "çözüldü" yalnızca ölçülenler için yazıldı):

| Konu | Sonuç | Kanıt / neden |
|------|-------|---------------|
| Kapanışta RAM silme, `kapat` | **çözüldü (bilinen sırlar için)** | QEMU RAM dökümü: kabuğa yazılan işaret kapat/yenidenbaslat ÖNCESİ bulundu (ASCII 1, UTF-32 3), SONRASI 0. ACPI S5 ile sanal makine "paused (shutdown)". Silinmeyenler: çekirdek imajı, stack, sayfa tabloları, DMA tamponları. Gerçek donanımda DENENMEDİ. |
| Giriş rölesi (guard) kalıcılığı | **kısmen** | Oturum boyunca sabit (4 devrede 1 giriş, orta/çıkış farklı; hata veren elenir). Açılışlar ARASI kalıcılık için yazılabilir depolama gerekir; disk yok (tasarım gereği). |
| Derleyici sabit / tekrarlanabilir derleme (G11) | **çözüldü** | `nightly-2026-12-11` (aynı rustc commit karması) + `trim-paths`: farklı araç zinciri adı ve dizinle iki temiz derleme birebir aynı ELF (SHA-256 `35e5eb67…14b4`). Aynı makinede; farklı makinede denenmedi. |
| Kripto / bağımlılık denetimi | **kısmen** | `cargo audit`: 174 paket, bilinen güvenlik açığı 0, 2 bakımsız uyarı (çekirdek ikilisini etkilemiyor). İnsan/üçüncü taraf DENETİMİ yapılamaz ve yapılmadı. |
| G12 yama takibi | **süreç belgelendi** | `YAMA_TAKIBI.md` + `bagimlilik_kontrol.sh`. Otomasyon/bildirim yok; sorumlu proje sahibi. |
| JavaScript, CSS, görseller | **bilinçli olarak YOK** | Saldırı yüzeyini ve parmak izini büyütürler (Tor Browser'ın "en güvenli" kipi de JavaScript'i kapatır); JS motoru sıfırdan yazmak bu proje kapsamında gerçekçi değil. |
| Formlar, çerezler, arama | **çözüldü** | `form`/`gonder` (GET/POST), RAM'de çerez kavanozu (açılış sınaması), `ara` (DuckDuckGo, POST). QEMU'da gerçek sonuçlar alındı. Çerez canlı sınaması hız sınırına (HTTP 429) takıldı; yalnızca birim sınamayla doğrulandı. |
| TLS parmak izi | **büyük ölçüde çözüldü (röle bağlantısı için)** | Özel TLS 1.3 istemcisi (`tls_tor.rs`) gerçek Debian Tor 0.4.9'un (OpenSSL 3.5) ClientHello'sunu taklit eder. ÖLÇÜLDÜ: çekirdeğin ClientHello'su gerçek Tor'unkiyle **alan alan birebir aynı** (JA3 `f3ae171a…3f76` ikisinde de; 17 şifre, 12 uzantı aynı sırada ve gövdelerle, `key_share`: X25519MLKEM768 1216 bayt + secp256r1 65 bayt, kayıt uzunluğu = 1543 + SNI uzunluğu, Tor'un `www.<base32>.com` SNI kalıbı); `hello_karsilastir.py`. Gerçek ağda uçtan uca çalışır (otorite sertifikaları, 3,5 MB uzlaşı, 6/6 `ip`). **Limitler:** (1) yalnızca ilk uçuş (ClientHello) karşılaştırıldı, sonraki kayıt boyutları/zamanlama ve HelloRetryRequest sonrası ikinci hello doğrulanmadı; (2) taklit edilen TEK bir Tor yapısıdır (0.4.9/OpenSSL 3.5); başka sürümleri kullananlarla küme farklıdır; (3) yalnızca TLS 1.3 ve şifreler AES-128/256-GCM, ChaCha20 uygulanır; sunucu başka bir şey seçerse bağlantı HATAYLA biter, rustls'a düşülmez; (4) HTTPS (web) kipi hâlâ rustls: o trafik Tor içindedir, ağ gözlemcisi görmez ama hedef site Tor Browser'dan ayırt edebilir; (5) yeni bağımlılıklar `ml-kem`, `p256`, `aes-gcm`, `chacha20poly1305` (RustCrypto, denetlenmemiş), el sıkışma kodu fuzz edilmedi. |
| Gerçek ağ kartı | **kısmen** | Intel e1000 ailesi sürücüsü (82579LM dahil kimlikler) QEMU e1000/e1000e'de uçtan uca sınandı. Gerçek 82579LM'de DENENMEDİ; PHY/ULP/ME çözümleri yok. RTL8125 (HP OmniStudio) ve Wi-Fi: YOK. |
| USB klavye | **YOK** | xHCI + HID sürücüsü yazılmadı (PS/2 var). |
| Gerçek donanımda çalıştırma | **YAPILAMADI** | Bu ortamdan erişimim yok. Tanılama imajı hazır (`tanilama_imaji.sh`); sonuçlar kullanıcının makinesinden gelmeli. |


## Güncelleme 3 (2026-12-12 gecesi): arayüz, USB girişi, sertleştirme, dayanıklılık

| Konu | Durum | Kanıt / sınır |
|------|-------|---------------|
| CPU sertleştirme | NX, SMEP, SMAP açık; çekirdek kullanıcı belleğine yalnızca `stac`/`clac` penceresinde dokunur | Açılışta CR4/EFER geri okunur ("NX=true SMEP=true SMAP=true"); 7 izolasyon saldırısı ve `hello` geçiyor. KPTI yok. |
| Görsel arayüz | Açılış ekranı, masaüstü, PS/2 fare, dock, taşınabilir kabuk penceresi, Sistem/Hakkında/Kapat pencereleri | `gui_dene.sh`, `gui_tor.sh`, `uefi_gui.sh` (QEMU, BIOS ve UEFI). Düğmelerle Tor'a bağlanıp "Tor ağı: evet" görüldü. Gerçek donanımda DENENMEDİ. |
| USB klavye/fare | xHCI + HID boot sürücüsü (`usb.rs`) | QEMU'da PS/2 (i8042) KAPALIYKEN USB klavye ile komut yazıldı, USB fare ile düğmeye tıklandı (`usb_dene.sh`). Hub yok, sıcak takma yok, gerçek xHCI'da DENENMEDİ. |
| Dayanıklılık | Açılışta 30 bin bozuk girdiyle 17 ayrıştırıcı hedefi (HTML, URL, uzlaşı, mikro tanımlayıcı, CERTS, ServerHello) | Panik yok; farklı tohumla tek seferlik 500 bin girdi de panik üretmedi. Kapsama güdümlü fuzzer değildir; Tor hücre/akış ayrıştırıcıları ve TLS kayıt katmanı bu taramada YOK. |
| Ağ kartı tanılaması | `ag` komutu ve Sistem penceresi: STATUS/CTRL, PHY kimliği/durumu; bağlantı yoksa PHY uyandırılır | QEMU e1000e'de okunur ve doğru görünür. Gerçek 82579LM'de çalışması garanti DEĞİL. |
| Tekrarlanabilir derleme | Çekirdek SHA-256 `d882fac1d28b3fb38c5c17e964b4eddf3de1a634d4cff643f5192009ee256308` (iki ayrı derleyici adı, aynı sonuç) | `tekrar_derleme.sh`; aynı makinede doğrulandı. |

Hâlâ açık: gerçek donanım denemesi, üçüncü taraf denetimi, RTL8125/Wi-Fi sürücüsü, açılışlar arası kalıcı giriş rölesi, web kipi TLS parmak izi
(gerçek bir Firefox/Tor Browser yakalaması olmadan tahminle taklit edilmedi), USB hub/sıcak takma, tarayıcı (JS/CSS/resim bilinçli yok).

## Güncelleme 4

- **USB hub:** `usb.rs` hub'ları ve arkasındaki aygıtları açılışta tarar. QEMU'da klavye iki hub, fare bir hub arkasındayken PS/2 kapalı olarak ölçüldü (`USB_KIPI=hub ./usb_dene.sh`). Full speed aygıtlarda EP0 paket boyu artık aygıttan öğreniliyor (önceden 64 varsayılıyordu; 8 baytlık gerçek klavyelerde sorun çıkarabilirdi). Gerçek donanımda DENENMEDİ; hub'ın TT (LS/FS aygıt, HS hub) yolu QEMU'da sınanamadı.
- **Bulunan ve kapatılan açık:** özel TLS el sıkışmasında sunucunun gönderdiği veri sınırsız biriktiriliyordu; kötü niyetli bir sunucu belleği tüketip çekirdeği çökertebilirdi. Artık 128 KiB ve 128 kayıt sınırı var (sınırın kendisi kötü sunucuyla sınanmadı).
- **Fuzz:** Tor hücre ayrıştırıcısı ve TLS kayıt / Certificate / CertificateVerify eklendi (34.500 girdi, panik yok). Relay hücresi çözümü (şifre ve özet gerektirir) hâlâ kapsam dışı.
- Ayrıştırıcı değişikliklerinden sonra gerçek ağda Tor bağlantısı ve `ip` yeniden doğrulandı.

## Güncelleme 5: masaüstü ve tarayıcı penceresi

- Pencere yöneticisi, macOS'tan esinli görünüm ve tarayıcı penceresi (`tarayici.rs`). QEMU'da gerçek Tor ağında ölçüldü: başlangıç sayfasından bağlantı, torproject.org, kaydırma, Geri, DuckDuckGo araması.
- Kabuk ve tarayıcı ağ işlemleri tek kilitle sıraya sokuldu (TLS/Tor kodu eşzamanlı kullanım için yazılmadı).
- Sınır: tarayıcının TLS parmak izi Tor Browser'ınki DEĞİL (rustls); ziyaret edilen site bu istemciyi ayırt edebilir. Her sayfa için yeni devre kurulur; Tor Browser'ın site başına devre yalıtımı politikasının aynısı değildir. Gerçek donanımda DENENMEDİ.

## Güncelleme 6: hız ve formlar

- Devre yeniden kullanımı (site başına, 10 dk, en çok 3 devre). ÖLÇÜLDÜ (QEMU, gerçek ağ, tek seferlik): torproject.org ilk 4,0 sn, yenileme 1,4–1,6 sn. Bedeli: çıkış rölesi aynı siteye giden istekleri 10 dk boyunca birbirine bağlayabilir; farklı siteler devre paylaşmaz. `cerezler sil` saklı devreleri de unutur.
- Tarayıcıda metin kutuları ve gönder düğmeleri (GET/POST); DuckDuckGo formuyla sınandı. Onay kutusu, açılır liste, çok satırlı alan yok.
- Başlıklar (h1–h3) vurgulu.
- Bilinen yavaşlık: yol kurulurken erişilemeyen bir dizin rölesine denk gelinirse ek bekleme olur.

## Güncelleme 7: resimler

- Tarayıcıda isteğe bağlı (varsayılan KAPALI) JPEG/PNG. Yalnızca https ve Tor; çerez gönderilmez/kaydedilmez; sayfa başına 8 resim, resim başına 1 MB ve 1 milyon piksel; 1x1 izleme pikselleri indirilmez. QEMU'da torproject.org'da 8 resim görüntülendi.
- Yeni bağımlılıklar (kullanıcı onayıyla crates.io'dan): zune-jpeg 0.5.15, zune-png 0.5.2, zune-core 0.5.4 ve bağımlılığı zune-inflate. Üçüncü taraf kod; denetlenmedi. Açılış fuzz'ında küçük iki tohumla sınanıyor (sığ). zune-png için derleyici "gelecekteki Rust sürümü reddedecek" uyarısı veriyor.
- Bedeli: saldırı yüzeyi büyüdü (güvenilmeyen resim çekirdek içinde çözülüyor; çözücüde panik sistemi durdurur) ve resimleri açmak parmak izi/izlenme yüzeyini artırır. Resim sunucuları ayrı devre kullanır.

## Güncelleme 8: ek harfler

- Yunan, Kiril, Vietnamca ve yaygın noktalama için 676 harf (`kernel/varlik/ek_yazi.bin`), `ek_yazi_uret.py` ile kurulu Noto Sans Mono yazı tipinden üretildi (SIL Open Font License). QEMU'da torproject.org dil listesinde görüldü.

## Güncelleme 9: 82579LM hazırlığı (hiç çalıştırılmadı)

- PCH kartlarına PHY sıfırlama, SMBus kipinden çıkarma, LANPHYPC ve PHY adresi arama eklendi; `ag` çıktısına FWSM/CTRL_EXT geldi. QEMU bu yolu taklit etmediği için yalnızca ortak kod (PHY adresi arama dahil) sınandı.
- Anonimlik notu: Intel ME/AMT etkin makinelerde yönetim işlemcisi ağı işletim sisteminden bağımsız kullanabilir; bu çekirdeğin kapsamı dışındadır, BIOS'tan kapatılmalıdır.

## Güncelleme 10: ağ sürücüsü gerçek donanımda

- ÖLÇÜLDÜ: `e1000.rs` (çekirdektekiyle aynı dosya) Lifebook E754'ün Intel I217-LM kartında `nicsina` programıyla çalıştırıldı: kurulum 1,7 sn, bağlantı var, DHCP teklifi alındı. PHY adresi 2 (1 değil): adres arama gerekliymiş.
- Bağlantı 10 Mbit kuruldu; aynı kabloda Linux sürücüsü de 10 Mbit kuruyordu (kablo ya da port).
- Sınırlar: kart önceden Linux tarafından başlatılmıştı; çekirdeğin kendisi bu makinede soğuk açılışla henüz denenmedi. Yalnızca birkaç çerçeve alındı; yük altında sınanmadı.

## Güncelleme 11: Lifebook E754 uyumluluğu

- Gerçek makineden okunan: i5-4210M (SMEP var, SMAP ve RDSEED yok), UEFI, Secure Boot kapalı, eDP 1920x1080, PS/2 klavye + Synaptics dokunmatik, Intel 8 serisi xHCI, I217-LM. VT-d yok.
- ÖLÇÜLDÜ (gerçek ACPI tabloları, ana makinede): kapatma ayrıştırıcısı S5=(7,7), PM1a=0x1804 okudu; sıfırlama yazmacı destekli. Kapatmanın kendisi makinede denenmedi.
- ÖLÇÜLDÜ (QEMU, benzer profil: Haswell, RDSEED/SMAP yok, virtio-rng yok, 5 GB, 1920x1080, UEFI, PS/2, e1000e): açılış, masaüstü, klavye, fare, ağ, Tor bağlantısı ve `ip`.
- Eklendi: Intel xHCI port yönlendirmesi (XUSB2PR); QEMU'da etkisiz, gerçek donanımda sınanmadı.
- Rastgelelik bu makinede tek kaynağa (RDRAND) dayanır; RDSEED ve virtio-rng yoktur.

## Güncelleme 12: çift tamponlama

- Gerçek makinede ekran titremesi bildirildi. Neden: çizim doğrudan görünen belleğe, birkaç adımda yapılıyordu. Artık RAM'deki arka tampona çizilip yalnızca değişen alan kopyalanıyor. QEMU'da görüntü doğrulandı; titremenin gerçek makinede geçtiği HENÜZ doğrulanmadı.

## Güncelleme 13: çerçeve belleğine yazma birleştirme

- Çerçeve belleği PAT ile yazma birleştirme kipine alındı (yalnızca ekran eşlemesi). Açılışta tam kare kopyası önce ve sonra ölçülüp günlüğe yazılır. QEMU'da açılış sınaması geçti (1920x1080: 2345 -> 1558 bin çevrim); gerçek donanımdaki kazanç HENÜZ ölçülmedi.

## Güncelleme 14: görüntü netliği

- Önyükleyiciden en az 1920x1080 istenir (istenmezse donanım yazılımının düşük kipi kalıp panele geriliyordu). Duvar kâğıdı 1920x1080; logo, resim, büyütülmüş yazı, halka/çapraz ikon şekilleri ve fare imleci yumuşatmalı çizilir. QEMU'da (2560x1600 kipi) görsel olarak denetlendi; gerçek makinede hangi kipin seçildiği HENÜZ görülmedi.

## Güncelleme 15: sessiz video

- Yeni bağımlılık (kullanıcı onayıyla): `rusty_h264-decoder` ve `rusty_h264-common` 0.17.4 (BSD-2), std ve montaj özellikleri kapalı. Yeni, az denetlenmiş bir kütüphanedir; kodu satır satır İNCELENMEDİ (yalnızca derleme betiği, `unsafe` kullanımları ve özellik bayrakları bakıldı). Ağdan gelen veriyi çekirdekte (ring 0) işler; bir panik sistemi durdurur.
- MP4 ayrıştırıcı kendi kodumuz (`video.rs`). Sınama (bilgisayarda): baseline/main/high profillerinde 48/48 kare ffmpeg ile birebir; 2x6000 bozulmuş girdide 0 panik. Bu, hatasız olduğunu göstermez.
- QEMU (KVM, 2560x1600): 426x240 gerçek hızında; 640x360 gerçek hızın yaklaşık dörtte üçünde (çekirdekte SIMD kapalı). Gerçek makinede ve Tor üzerinden video HENÜZ sınanmadı.
- Çekirdek yığını 32 MiB'den 96 MiB'ye çıkarıldı.

## Güncelleme 16: inerken oynatma, parçalı MP4, 1080p, hız

- Yavaşlığın asıl nedeni çözücü değil, piksellerin tek tek işlev çağrısıyla yazılmasıydı (kare başına ~35 ms). Düzeltildi; serbest bırakılan bellek de artık toplu sıfırlanıyor (G6 korunur).
- QEMU (KVM): 640x360, 1280x720 ve 1920x1080 sınama videoları gerçek hızında oynadı. Sınama deseni kolay içeriktir; gerçek videolar daha yavaş çözülebilir.
- `.mp4` adresleri indikçe oynar (60 sn veri gelmezse hata). Parçalı MP4 desteklenir. Yığın belleğin yarısıdır (en çok 192 MiB); video en çok 48 MB.
- Çekirdek yığını (stack) 256 KiB'den 2 MiB'ye çıkarıldı: parça parça gelen videoda çözücü yığını taşırıp çift hata veriyordu. Yeni sınır ölçülmüş bir üst sınır DEĞİLDİR.
- Tor üzerinden video indirme ve gerçek donanım HENÜZ sınanmadı (indirme yolu yalnızca derlendi; akış mantığı yerel parça parça beslemeyle sınandı).

## Güncelleme 17: ses

- Yeni bağımlılık (kullanıcı onayıyla): `rusty_aac` 2.3.0 (Apache-2.0). `std` gerektirdiği için `vendor/aac` altında yalnızca-çözücü, `no_std` kopyası tutulur (`vendor/aac_uyarla.py` üretir; değişiklikler `vendor/aac/DEGISIKLIKLER.md`). Kopya olduğu için güvenlik güncellemeleri KENDİLİĞİNDEN gelmez ve `cargo audit` bunu izlemeyebilir. Kodu satır satır incelenmedi.
- `ses.rs`: Intel HD Audio, yalnızca çalma. Mikrofon/kayıt yolu kurulmaz (codec'in giriş uçlarına dokunulmaz). Halka çalındıkça ve kapanışta silinir.
- Sınama: ffmpeg'e göre ses hatası sinyalin 33-40 dB altında; 6000 bozuk girdide panik yok. QEMU'da ses kartı çıktısı kaydedilip denetlendi (düz, indirerek, duraklatarak oynatma: atlama/tekrar yok). Duraklatmada QEMU'da yaklaşık çeyrek saniyelik ses kayboluyor.
- Gerçek donanımda (Lifebook'un codec'i) ses HENÜZ denenmedi; bazı dizüstülerde hoparlör için ek ayar (GPIO, yükselteç) gerekir ve ses çıkmayabilir.

## Güncelleme 18: ses düzeyi, duraklatma, yavaş indirme

- Ses düzeyi (yazılımda, onluk adımlar, başlangıç %60) ve susturma. Duraklatma artık akışı durdurmuyor: çalınmamış ses geri alınıp sürdürürken yeniden yazılıyor. İndirme yetişemezse dört saniyelik ses birikene kadar beklenir (ilk açılışta yarım saniye).
- QEMU'da yükselen tonla ses kaydı denetlendi (düz, parça parça inen, iki kez duraklatma, düzey/susturma): geri atlama yok, 6 saniyenin tamamı duyuldu, 144/144 kare. Gerçek donanım ve Tor HENÜZ sınanmadı.
- Mikrofon/kayıt yolu bilerek yok.


## Güncelleme 19: video pencereyi dolduruyor; Tor ve 1080p sınandı

- Video artık kaynak boyutunun iki katıyla sınırlı değil; en boy oranı korunarak pencere alanını (en çok 1920x1088) doldurur.
- QEMU'da gerçek Tor üzerinden 320x176 sesli MP4 (788 KB) inerken açılıp 250/250 kare 10,06 sn'de oynadı.
- QEMU'da sesli 1080p/25 (4 Mbit/sn) 150 karenin 144'ünü çizerek gerçek hızda oynadı (6 kare atlandı); ses kaydında boşluk yok.
- Gerçek donanımda HENÜZ sınanmadı.

## Güncelleme 20: sarma, ilerleme çubuğu, tam ekran

- ←/→ ile 5 sn sarma, tıklanabilir ilerleme çubuğu, F ile tam ekran. Sarma, hedeften önceki IDR karesinden çözmeye başlar; inmemiş yere atlamaz.
- Video sayfasında M/boşluk artık adres kutusuna tıklandıktan sonra yazıya gider (önceden "m" ile başlayan adres yazılamıyordu).
- QEMU'da 30 sn'lik yükselen tonlu videoda sınandı: görüntü damgası ve ses aynı ana atladı; duraklatılmışken sarma, sondan geri sarma, tam ekranda tıklama çalıştı.
- Parça parça inen videoda sarma ve gerçek donanım HENÜZ sınanmadı.

## Güncelleme 21: yeni kimlik

- Tarayıcı düğmesi ve `yenikimlik` komutu. Devre havuzu kimlik numarasıyla işaretlenir: istek anında kullanımda olan devre sonradan havuza dönmez; tarayıcının süren istekleri yarıda bırakılır.
- QEMU'da gerçek Tor ile ölçüldü: check.torproject.org çıkış IP'si 185.150.28.13 -> 185.220.101.14, giriş rölesi aynı. Farklı çıkış her seferinde GARANTİ değildir (röle seçimi rastgele).
- Sınanmadı: istek sürerken basmak; kabukta o an süren bir `getir` yarıda kesilmez.

## Güncelleme 22: gerçek sitelerde okunabilirlik

- QEMU'da gerçek Tor ile denendi: DuckDuckGo araması, Hacker News, BBC Türkçe, metinpy.com açıldı. tr.wikipedia.org "istek otomatik" diyerek HTTP 429 verdi; engel aşılmaya çalışılmadı (tek deneme; çıkış rölesine bağlı olabilir).
- Düzeltildi: satırlar en çok 110 sütun ve ortada; `<select>` seçenekleri metne dökülmüyor (form gönderiminde de yoklar, öncesinde de yoktu); yan yana menü bağlantıları arasında boşluk; yeni adrese geçince eski video ekrandan kalkıyor.
- Bir DuckDuckGo isteği 111 sn sürdü (diğerleri 4-8 sn); nedeni incelenmedi.

## Güncelleme 23

- HTTPS: TLS, yazma ve her okuma için 30 sn sessizlik sınırı; Content-Length dolunca beklenmiyor.
- Devre+akış denemesi 60 sn yerine 30 sn; saklı devre ve diğer sınırlar aynı.
- POST yazıldıktan sonra hata olursa kendiliğinden tekrar gönderilmiyor (sınanmadı).
- Seri günlüğe aşama süreleri (bağlantı/TLS/yanıt) yazılıyor. Ölçümde gecikmenin çoğu bağlantı kurmada (bir sefer 20,7 sn).

## Güncelleme 24

- Tor: devre düzeyinde gelen SENDME etiketleri doğrulanıyor (gerçek çıkışta 200 KB yüklemede 4 doğrulama); yanlışsa devre düşer.
- Kabuktaki getir/ara/gonder de "Yeni kimlik" ile yarıda kesiliyor (sınanmadı).
- POST: gerçek Tor üzerinden büyük yükleme ve DuckDuckGo araması yüklendi.

## Güncelleme 25

- Tarayıcı penceresi: sekmeler (en çok 6), geri/ileri/yenile/ana sayfa, yuvarlak adres çubuğu, ana sayfada arama kutusu ve kısayollar.
- Sayfa: beyaz zemin, büyük başlıklar, ortalama, body/html zemin ve yazı rengi (yalnızca sayfa içi stil; dış CSS indirilmez).
- Gerçek Tor ile QEMU: Hacker News, example.com, metinpy.com, örnek video; sekme aç/seç/kapat, geri/ileri/ana sayfa. Sınanmadı: yükleme sürerken sekme değiştirme, ortalanmış/büyük başlık bağlantısına tıklama.

## Güncelleme 26: stil motoru ve JavaScript

- `css.rs`: dış ve sayfa içi CSS (etiket/sınıf/kimlik/alt öğe seçicileri, `@media`, `var()`): gizli öğeler, yazı ve blok zemin rengi, ortalama.
- QuickJS 2026-06-04 (MIT, `vendor/quickjs`) + `js/motor.c` + `js/dom.js`: ring 3'te tek atımlık süreç; 64 MiB yığıt, 4 s yumuşak ve 12 s sert süre sınırı, ağ erişimi yok. `kernel/build.rs` gcc ile derler.
- QEMU'da ölçülen: açılış sınaması (DOM değiştirme, matematik) geçti; sonsuz döngü iki sınırda da durdu; quotes.toscrape.com/js/ gerçek Tor üzerinden jQuery ile çizildi.
- Sınanmayan: gerçek donanım; sık kullanılan büyük sitelerle uyumluluk. İzolasyonun KPTI sınırı `kullanici.rs` başında yazılıdır.

## Güncelleme 27: tıklama, veri çekme, sütunlar

- Tıklama: betik bağlamı saklanmaz; sayfa ve betikler baştan çalıştırılıp tıklamalar sırayla tekrarlanır.
- fetch/XHR: yalnızca GET, https, aynı site; en çok 8 istek, 3 tur. İsteği çekirdek Tor üzerinden yapar, motorun ağ erişimi yoktur.
- Sütunlar: CSS flex/grid ve tablo satırları.
- QEMU + gerçek Tor ile ölçülen: quotes.toscrape.com/scroll (XHR), Hacker News (sütun), geçici bir düğmeyle gerçek fare tıklaması.
- Sınanmayan: yerel `onclick` kullanan gerçek bir sitede tıklama, yeni sekmeler arasında tıklama, gerçek donanım.
