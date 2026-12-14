# KonseyOS çekirdeği (Rust)

Sıfırdan yazılan x86_64 araştırma çekirdeği; amaç USB'den çalışan, Tor üzerinden anonim bir işletim sistemi. Çalıştırma: `./calistir.sh`
(QEMU gerekir; gerçek internet erişimi ister). Seri günlük: `seri.log`, sanal ağ kartının tüm trafiği: `ag.pcap`.
UEFI/USB denemesi: `./calistir_usb.sh`.

**Bu bir araştırma çekirdeğidir: yalnızca QEMU'da denendi, denetlenmedi. Gerçek anonimlik ihtiyacı için kullanmayın.**
Ayrıntılı ve dürüst ölçüm: **T7_RAPOR.md**.

## Kullanım (kabuk)

Açılışta Türkçe bir kabuk gelir (klavye: Türkçe Q). `yardim` komutları listeler. Tipik akış:

```
baglan                      Tor'a bağlan: otoriteleri doğrula, imzalı uzlaşıyı indir (~1 dk)
ip                          Tor üzerinden görünen IP adresin (check.torproject.org doğrular)
getir www.eff.org           https sayfasını Tor üzerinden getir, metin olarak oku
baglantilar / ac 5          sayfadaki numaralı bağlantıları listele / aç
ara tor project             DuckDuckGo'da (JavaScript'siz) ara
form / gonder 1 kedi        sayfadaki formları listele / doldurup gönder (GET ve POST)
cerezler [sil]              RAM'deki oturum çerezleri
tor                         durum + oturumun sabit giriş rölesi
kapat / yenidenbaslat       bilinen gizli verileri RAM'den sil, sonra kapat / yeniden başlat
```

Düzenleme: yön tuşları, Home/End, Tab (komut tamamlama), yukarı/aşağı ok (geçmiş), PgUp/PgDn (geri kaydırma).
Sayfa görüntüleyici: boşluk/PgDn ileri, b/PgUp geri, g/G baş/son, q çık. Görüntüleyici bir tarayıcı DEĞİLDİR: JavaScript, CSS,
form, çerez ve görsel yoktur; yalnızca metin ve bağlantılar gösterilir, hiçbir alt kaynak yüklenmez.
Yanıt vermeyen röleler için zaman aşımı ve yeniden deneme vardır (devre başına 60 sn, en çok 3 deneme).

## Durum

| Aşama | İçerik | Durum |
|-------|--------|-------|
| 1 | Açılış, seri günlük, Türkçe ekran yazısı, panik işleyicisi | tamam |
| 2 | GDT/TSS, IDT, istisnalar, 100 Hz zamanlayıcı, klavye (ABD düzeni) | tamam |
| 3 | Sayfa tablosu, kare ayırıcı, 32 MiB yığın, serbest bırakılan belleği sıfırlayan ayırıcı | tamam |
| 4a | Async görev yürütücüsü, async TCP arayüzü | tamam |
| 4b | Kullanıcı modu (ring 3), süreç başına adres uzayı, SYSCALL/SYSRET, ELF yükleyici (W^X); 7 saldırı testi | tamam (QEMU); NX/SMEP/SMAP açık (geri okunarak doğrulanır), KPTI yok |
| 5 | PCI, virtio-net (rastgele MAC), TCP/IP (smoltcp: DHCP, ARP, TCP) | tamam (QEMU) |
| USB | UEFI imajı, PIC/APIC köprüsü; eksikler: GERCEK_DONANIM.md | QEMU'da tamam, gerçek donanımda denenmedi |
| T0 | Rastgelelik (RDSEED/RDRAND + virtio-rng, DRBG) + 12 bilinen-cevap sınaması; geçmezse ağ açılmaz | tamam (QEMU) |
| T1 | TLS 1.3 istemcisi (rustls), el sıkışma imzası doğrulanır | tamam (QEMU) |
| T2 | Tor bağlantı protokolü, röle kimliği (RSA+Ed25519 zinciri) doğrulaması | tamam (QEMU) |
| T3 | ntor, 3 atlamalı devre, katmanlı şifreleme, dizin akışı, SENDME | tamam (QEMU) |
| T4 | Çekirdeğe sabitli 9 otorite; imzalı uzlaşı doğrulaması (5/9), röle seçimi | tamam (QEMU) |
| T5 | `tor_baglan(host, port)`: çıkış rölesi üzerinden gerçek bağlantı, DNS çıkışta | tamam (QEMU) |
| HTTPS | Tor akışı üzerinde web kipi TLS: Mozilla kökleriyle zincir, ad ve süre doğrulaması; güvenilir saat imzalı uzlaşıdan | tamam (QEMU): check.torproject.org `IsTor:true`; yanlış ad / süresi dolmuş / bilinmeyen yayıncı 3/3 reddedildi |
| T6 | Çıkış filtresi: yalnızca ARP, DHCP ve onaylı Tor rölesi TCP'si ağa çıkar | tamam (QEMU) |
| T7 | Şartnamenin yeniden ölçümü | tamam: T7_RAPOR.md |
| Kabuk | Türkçe Q klavye, kaydırmalı terminal (geçmiş, renkler), satır düzenleme, komutlar, HTML→metin sayfa görüntüleyici, yönlendirme, numaralı bağlantılar | tamam (QEMU; PS/2 ve USB klavye) |
| Donanım | Tanılama imajı (`tanilama_imaji.sh`), tüm PCI veri yolları, ACPI raporu | hazır; gerçek donanımda DENENMEDİ |
| Ağ kartı | Intel e1000 ailesi sürücüsü (82540EM, 82574L, 82579LM, I217/I218); rastgele MAC | QEMU e1000/e1000e'de uçtan uca sınandı; gerçek donanımda DENENMEDİ (RTL8125, Wi-Fi: YOK). Bağlantı yoksa PHY uyandırılır; `ag` komutu STATUS/PHY tanılaması yazar |
| Güç | `kapat` (ACPI S5), `yenidenbaslat`; önce bilinen gizli verileri RAM'den siler | QEMU'da RAM dökümüyle ölçüldü; gerçek donanımda DENENMEDİ |
| Web | `ara`, formlar (`form`/`gonder`, GET/POST), RAM'de çerezler, oturum boyunca sabit giriş rölesi | QEMU'da sınandı |
| TLS parmak izi | Tor röle bağlantısı için özel TLS 1.3 istemcisi: gerçek Tor 0.4.9'un ClientHello'su birebir taklit (JA3 aynı, X25519MLKEM768 dahil) | ölçüldü (QEMU, gerçek ağ); yalnızca ilk uçuş karşılaştırıldı |
| Arayüz | macOS'tan esinli masaüstü: menü çubuğu, ikonlu yüzen dock, üst üste açılan pencereler (Kabuk, Sistem, Yardım, Hakkında), sürükleme, kapatma, küçültme | QEMU'da ekran görüntüleriyle sınandı; yeniden boyutlandırma yok; gerçek donanımda DENENMEDİ |
| USB girişi | xHCI sürücüsü: HID boot klavye ve fare (Türkçe Q, otomatik tekrar) | QEMU'da PS/2 kapalıyken ölçüldü; hub desteği var (QEMU'da iki kat hub arkasında ölçüldü), sıcak takma YOK; gerçek donanımda DENENMEDİ |
| Dayanıklılık | Açılışta 34.500 bozuk girdiyle ayrıştırıcı fuzz sınaması (HTML, URL, uzlaşı, CERTS, ServerHello, Tor hücresi, TLS kayıt/sertifika); TLS el sıkışmasında bellek sınırı | panik yok (500 bin girdilik tek seferlik sınama yalnızca ilk 30 bin girdilik hedefler içindi); kapsama güdümlü fuzzer DEĞİL |
| Derleme | Araç zinciri tarihe sabit, yol kırpma, tekrarlanabilir; `YAMA_TAKIBI.md`, `bagimlilik_kontrol.sh` | doğrulandı (aynı makine) |

Ayrıntı ve sınırlar: TOR_YOLHARITASI.md. Gerçek donanım eksikleri: GERCEK_DONANIM.md.

## Anonimlik özeti (ayrıntı: T7_RAPOR.md)

QEMU'da ölçüldü: ağdan yalnızca Tor rölelerine TCP, DHCP ve ARP çıkıyor; DNS/ICMP/IPv6/NTP yok; doğrudan bağlantı denemeleri engelleniyor;
MAC her açılışta rastgele. **Açık:** web (HTTPS) kipi TLS parmak izi Tor Browser'a benzemiyor, giriş rölesi açılışlar arası kalıcı değil, saat güvensiz (HTTPS için uzlaşıdan türeyen saat kullanılır), tarayıcı yok (yalnızca metin sayfa görüntüleyici),
tam RAM silme yok (yalnızca bilinen gizli veriler silinir), kripto kütüphaneleri denetlenmemiş, gerçek donanım denenmedi, ring-0 kod filtreyi atlayabilir.

## Bilinen sınırlar

- Klavye Türkçe Q (PS/2 ve USB boot klavye); fare PS/2 ve USB boot fare. USB sıcak takma yok.
- virtio-net yalnızca eski (legacy) G/Ç arayüzüyle ve yoklama ile çalışıyor; gerçek ağ kartı/Wi-Fi sürücüsü yok.
- Derleyici tarihe sabit (`nightly-2026-12-11`); tekrarlanabilir derleme aynı makinede doğrulandı.
- Güvenlik denetimi yapılmadı.

## Lisans

KonseyOS GPL-3.0 ile dağıtılır (bkz. `LICENSE`). `vendor/` altındaki kod kendi lisansını korur:
QuickJS (MIT, `vendor/quickjs/LICENSE`), AAC çözücü (Apache-2.0, `vendor/aac/LICENSE`).
Ek harf bit eşlemleri Noto Sans Mono (SIL OFL) yazı tipinden üretilmiştir.
