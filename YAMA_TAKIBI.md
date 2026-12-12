# Yama takibi ve bağımlılık güvenliği (SARTNAME G12)

**Dürüst durum:** Bu belge bir SÜREÇ tanımlar ve araçlarını verir. Süreci çalıştıracak bir kişi ya da otomasyon YOKTUR:
sorumlu, proje sahibidir. Aylık (ve her ilgili duyuruda) elle çalıştırılmazsa yama takibi YAPILMIYOR demektir.

## Aylık kontrol listesi

1. `./bagimlilik_kontrol.sh` çalıştır (RustSec güvenlik duyuru veritabanını `Cargo.lock`'a karşı tarar).
   Kurulum: `cargo +nightly-2026-12-11 install cargo-audit --locked`.
   - Güvenlik açığı çıkarsa: ilgili paketi `cargo update -p <paket>` ile güncelle, yeniden derle,
     `./acilis_dene.sh` (açılış sınamaları) ve `./tekrar_derleme.sh` (tekrarlanabilirlik) çalıştır, commit et.
2. Tor duyurularını izle (tor-announce posta listesi, blog.torproject.org). Tor protokolünde güvenlik düzeltmesi
   olursa, bu istemcinin etkilenip etkilenmediğine bak (bu bir Tor *istemcisi*; röle tarafı hatalarından çoğu etkilemez).
3. Debian `tor` paketi güncellendiğinde sabitlenmiş otorite/yedek röle listesini yenile: `python3 guven_uret.py`
   (kernel/src/tor_guven.rs yeniden üretilir), sonra `git diff` ile değişiklikleri GÖZLE DENETLE: bir otorite kimliğinin
   değişmesi nadirdir ve önemlidir (Tor projesinin duyurusuyla doğrula).
4. Derleyiciyi güncellemek bilinçli bir karardır: `./arac_zinciri.sh <yeni-tarih>` ile aynı commit karmasını doğrula,
   `rust-toolchain.toml`'u güncelle, `./tekrar_derleme.sh` ile aynı ikiliyi verdiğini göster.
5. Sertifika kökleri `webpki-roots` paketinden gelir: aylık güncelle (`cargo update -p webpki-roots`).

## Mevcut durum (2026-12-12)

| Konu | Durum |
|------|-------|
| `cargo audit` (174 paket) | bilinen güvenlik açığı **0**; 2 "bakımı bırakılmış" uyarısı |
| `bincode 1.3.3` (bakımsız) | yalnızca imaj üretim aracında (`boot`, bootloader→mbrman); **çekirdeğe girmez** |
| `paste 1.0.15` (bakımsız) | `rustls-rustcrypto` içinde derleme-zamanı makro; çekirdek ikilisine kod eklemez |
| Denetlenmemiş / ön sürüm | `rustls-rustcrypto 0.1.0-pre.0` (RustCrypto TLS sağlayıcısı), `webpki-roots` (kök listesi), `ml-kem 0.3`, `p256`, `aes-gcm`, `chacha20poly1305` (özel TLS istemcisinin kripto bileşenleri; RustCrypto, denetlenmemiş) |
| Derleyici | `nightly-2026-12-11` (rustc `e25a27c33`) sabit; yol kırpma açık; tekrarlanabilir derleme doğrulandı |
| Çekirdek bağımlılığı | 137 paket (hedef x86_64-unknown-none) |

## Açıkça kapsam dışı

- Üçüncü taraf güvenlik DENETİMİ (insan incelemesi) yapılmadı; `cargo audit` yalnızca BİLİNEN duyuruları yakalar.
- Otomatik uyarı yok: yeni bir güvenlik duyurusu geldiğinde kimse bildirim almaz.
- Tor protokolünün yeni özellikleri (ör. conflux) desteklenmiyor. (TLS düzeyinde post-kuantum karma grup X25519MLKEM768
  desteklenir; Tor'un kendi devre el sıkışması hâlâ ntor'dur.)
- Resim çözücüler (zune-jpeg, zune-png, zune-core, zune-inflate): güvenilmeyen veriyi işler; güvenlik duyuruları öncelikli izlenmeli.
