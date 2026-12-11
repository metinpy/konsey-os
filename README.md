# KonseyOS çekirdeği (Rust)

Sıfırdan yazılan x86_64 araştırma çekirdeği; amaç USB'den çalışan, Tor üzerinden anonim bir işletim sistemi. Çalıştırma: `./calistir.sh`
(QEMU gerekir; gerçek internet erişimi ister). Seri günlük: `seri.log`, sanal ağ kartının tüm trafiği: `ag.pcap`.
UEFI/USB denemesi: `./calistir_usb.sh`.

**Bu bir araştırma çekirdeğidir: yalnızca QEMU'da denendi, denetlenmedi, kullanıcıya dönük uygulaması yok. Gerçek anonimlik ihtiyacı için kullanmayın.**
Ayrıntılı ve dürüst ölçüm: **T7_RAPOR.md**.

## Durum

| Aşama | İçerik | Durum |
|-------|--------|-------|
| 1 | Açılış, seri günlük, Türkçe ekran yazısı, panik işleyicisi | tamam |
| 2 | GDT/TSS, IDT, istisnalar, 100 Hz zamanlayıcı, klavye (ABD düzeni) | tamam |
| 3 | Sayfa tablosu, kare ayırıcı, 32 MiB yığın, serbest bırakılan belleği sıfırlayan ayırıcı | tamam |
| 4a | Async görev yürütücüsü, async TCP arayüzü | tamam |
| 4b | Kullanıcı modu (ring 3), süreç başına adres uzayı, SYSCALL/SYSRET, ELF yükleyici (W^X); 7 saldırı testi | tamam (QEMU; KPTI/SMEP/SMAP yok) |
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

Ayrıntı ve sınırlar: TOR_YOLHARITASI.md. Gerçek donanım eksikleri: GERCEK_DONANIM.md.

## Anonimlik özeti (ayrıntı: T7_RAPOR.md)

QEMU'da ölçüldü: ağdan yalnızca Tor rölelerine TCP, DHCP ve ARP çıkıyor; DNS/ICMP/IPv6/NTP yok; doğrudan bağlantı denemeleri engelleniyor;
MAC her açılışta rastgele. **Açık:** TLS parmak izi Tor istemcisine benzemiyor, giriş rölesi kalıcılığı yok, saat güvensiz (HTTPS için uzlaşıdan türeyen saat kullanılır), kullanıcıya dönük uygulama yok,
kapanışta RAM silme yok, kripto kütüphaneleri denetlenmemiş, gerçek donanım denenmedi, ring-0 kod filtreyi atlayabilir.

## Bilinen sınırlar

- Klavye ABD düzeninde (Türkçe Q düzeni sonraki iş); ekran dolunca baştan başlıyor (kaydırma yok).
- virtio-net yalnızca eski (legacy) G/Ç arayüzüyle ve yoklama ile çalışıyor; gerçek ağ kartı/Wi-Fi sürücüsü yok.
- Derleyici tarihe sabitli değil (`nightly`); tekrarlanabilir derleme yalnızca aynı derleyici sürümüyle doğrulandı.
- Güvenlik denetimi yapılmadı.
