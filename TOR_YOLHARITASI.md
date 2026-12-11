# KonseyOS: Tor istemcisi yol haritası

Amaç: çekirdekten çıkan tüm trafiğin Tor üzerinden gittiği tek bir ağ yolu (SARTNAME G1–G3).
Arti (Rust Tor istemcisi) standart kütüphane, `tokio` ve dosya sistemi ister; bu çekirdekte yok. Bu yüzden Tor
protokolünün gereken kısmını `no_std` Rust ile kendimiz uyguluyoruz. **Bu güvenlik açısından kritik, yeni ve
denetlenmemiş kod olacak.** Her aşamanın sonunda test ve açık sınır yazılır.

## Yoklama sonucu (Aşama 4a sonrası)

`x86_64-unknown-none` hedefinde derlenen (`cargo check`): `sha1`, `sha2`, `sha3`, `aes`, `ctr`, `hmac`, `hkdf`,
`x25519-dalek`, `ed25519-dalek`, `curve25519-dalek`, `rsa`, `subtle`, `rand_core`, `rustls` 0.23 (no_std, TLS 1.2/1.3),
`rustls-rustcrypto` (saf Rust kripto sağlayıcısı). Tek gereksinim: `getrandom` için özel arka uç
(`--cfg getrandom_backend="custom"`), yani çekirdeğin kendi rastgelelik kaynağı.

Riskler:
- `rustls-rustcrypto` sürümü "ön sürüm" (0.1.0-pre) ve denetlenmemiş. TLS gizliliği ona dayanacak.
- Şu anki `rastgele.rs` RDRAND yoksa TSC zamanlamasına düşüyor: **TLS ve Tor anahtarları için kesinlikle yetersiz.**

## Aşamalar

| No | İş | Test | Durum |
|----|----|------|-------|
| T0 | Güvenilir entropi: RDRAND + virtio-rng karışımı, ChaCha20 tabanlı DRBG, `getrandom` bağlantısı. RDRAND ve virtio-rng yoksa Tor başlatılmaz (başarısızlık anonimliği düşürmez). | Çıktı istatistik sınamaları; entropi yoksa reddetme sınaması | yok |
| T1 | TLS istemcisi: rustls + RustCrypto sağlayıcısı, `async` TCP akışına bağlı, zaman sağlayıcısı. Tor, TLS sertifikasını doğrulamaz (kimlik doğrulama Tor hücreleriyle yapılır), bu yüzden özel bir "her sertifikayı kabul et" doğrulayıcısı gerekir. | Gerçek bir Tor rölesine TLS el sıkışması | yok |
| T2 | Tor bağlantı protokolü (link v4/v5): hücre kodlayıcı, VERSIONS, CERTS, AUTH_CHALLENGE, NETINFO; röle kimliğinin (Ed25519 + RSA) sertifika zinciriyle doğrulanması | Gerçek rölede kimlik doğrulaması | yok |
| T3 | Devre kurma: CREATE2/ntor (X25519 + HKDF-SHA256), EXTEND2, röle şifrelemesi (AES-128-CTR + SHA-1 özeti), akış kontrolü (SENDME), RELAY_BEGIN/DATA/END | 3 sekmeli devre kurup HTTP isteği | yok |
| T4 | Dizin: uzlaşı (consensus) indirme, **dizin otoritelerinin imzalarının doğrulanması**, mikro-tanımlayıcılar, yol seçimi (guard/orta/çıkış, aile ve aynı ağ kısıtları). Güvenilen otorite anahtarları kaynağı elle belirlenecek (örn. Debian `tor` paketinden alınıp sabitlenecek). | Sahte uzlaşıyı reddetme sınaması | yok |
| T5 | İç arayüz: `tor_baglan(ad, port)`; DNS ismi Tor içinde (rölede) çözülür, yerel DNS yok | pcap: yalnızca guard bağlantıları, UDP/53 yok | yok |
| T6 | Tek çıkış yolu: ham TCP/IP yalnızca Tor modülüne açık; başka kod doğrudan dışarı çıkamaz. Tor yoksa trafik kesilir. | Tüm modüller üzerinden doğrudan çıkış denemesi başarısız olmalı | yok |
| T7 | `anonimlik/` test düzeneğiyle tüm şartname maddelerini yeniden ölç | G1–G4 gerçek ağda | yok |

## Dürüst beklenti

- **T4 (dizin doğrulama) yapılmadan bu istemci anonim sayılmaz:** imzasız/doğrulanmamış bir röle listesine güvenen istemci,
  saldırganın kontrol ettiği rölelere yönlendirilebilir.
- Tor'un tüm özellikleri hedef değil: köprüler, onion servisler, devre izolasyonu inceliği ve yük dengeleme
  sonraya. İlk hedef: **doğrulanmış uzlaşı + 3 sekmeli devre + güvenli akış**.
- Bu parçalar aylar sürecek mühendislik ve dış denetim ister. Bu çekirdek, o denetim olmadan **kimsenin
  hayati önem taşıyan bir iş için güvenmemesi gereken** bir araştırma projesi olarak kalır.
- Çekirdek içinde (ring 0) çalışıyor: Tor istemcisindeki bir bellek hatası bütün sistemi ele geçirir. Kullanıcı modu
  ve sistem çağrıları (Aşama 4b) bu yüzden Tor'dan sonra değil, mümkün olan en erken zamanda yapılmalı.
