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
| T0 | Güvenilir entropi: RDSEED/RDRAND + virtio-rng karışımı (SHA-512), ChaCha20 DRBG, her kaynağa sağlık sınaması, 1 MiB'ta yeniden tohumlama. Hiç sağlıklı kaynak yoksa ağ açılmaz (başarısızlık anonimliği düşürmez). `getrandom` bağlantısı T1'de eklenecek. | DRBG istatistik sınaması; kaynak yokken reddetme sınaması | **tamam** (QEMU'da; iki senaryo geçti) |
| T1 | TLS istemcisi: rustls (tamponsuz API) + RustCrypto sağlayıcısı, `async` TCP akışına bağlı. Özel doğrulayıcı: zincir/ad doğrulanmaz (Tor kimliği T2'de CERTS hücresiyle doğrulanır) AMA **el sıkışma imzası doğrulanır**; uç sertifika T2 için saklanır. SNI rastgele `www.<harfler>.com`. Saat sabit (RTC okunmaz). `getrandom` çekirdek DRBG'sine bağlı. | Gerçek Tor rölesine TLS el sıkışması; yakalamada yalnızca röle IP'sine TCP, DNS yok | **tamam** (QEMU'da gerçek internete çıkarak; TLS 1.3, röle imzası doğrulandı, uç sertifika 578 bayt) |
| T2 | Tor bağlantı protokolü (link v4/v5): hücre kodlayıcı, VERSIONS, CERTS, AUTH_CHALLENGE, NETINFO; röle kimliğinin (Ed25519 + RSA) sertifika zinciriyle doğrulanması | Gerçek rölede kimlik doğrulaması; bozuk kanıtlar reddedilmeli | **tamam** (QEMU'da gerçek röleyle; bağlantı sürümü 5; RSA parmak izi beklenenle eşleşti; 12/12 bozulma ve yanlış kimlik reddedildi). Sınırlar: geçerlilik süreleri sabit saate göre denetlenir (gerçek zaman T4'te), X.509 tarihleri denetlenmez, yalnız Ed25519 kimlikli röleler desteklenir, yalnızca bir röleyle denendi. |
| T3 | Devre kurma: CREATE2/ntor (X25519 + HKDF-SHA256), EXTEND2, röle şifrelemesi (AES-128-CTR + SHA-1 özeti), akış kontrolü (SENDME), RELAY_BEGIN/DATA/END | 3 sekmeli devre kurup HTTP isteği | **tamam** (QEMU'da gerçek rölelerle; ntor + EXTEND2 ile 3 atlama, BEGIN_DIR ile dizin verisi; 100 mikro-tanımlayıcının SHA-256'sı istenen özetlerle eşleşti; 859 KB / ~1726 hücre tek akışta indi, 17 kimlik doğrulamalı SENDME ile pencere aşıldı; yanlış ntor anahtarı, yanlış AUTH, sıfır nokta ve kısa yanıt reddedildi; yakalamada tek dış hedef giriş rölesi). Sınırlar: yalnızca dizin akışı (dışarı akış T5), her dizin isteği için ayrı devre gerekir (röle ikinci BEGIN_DIR'i reddediyor), röleler doğrulanmamış önbellekten (T4), devre ömrü/yeniden kurma/hata toparlama yok, tek akış, akış penceresi SENDME'i v0. |
| T4 | Dizin: uzlaşı (consensus) indirme, **dizin otoritelerinin imzalarının doğrulanması**, mikro-tanımlayıcılar, yol seçimi (guard/orta/çıkış, aile ve aynı ağ kısıtları). Güvenilen otorite anahtarları kaynağı elle belirlenecek (örn. Debian `tor` paketinden alınıp sabitlenecek). | Sahte uzlaşıyı reddetme sınaması | **tamam** (QEMU'da gerçek ağla). 9 otorite kimliği + 40 açılış rölesi Debian `tor` paketinden `guven_uret.py` ile çıkarılıp çekirdeğe SABİTLENDİ. Otorite sertifikaları (kimlik→sertifika imzası, çapraz onay) doğrulandı: 9/9 pinli otorite. 3,5 MB imzalı uzlaşı 8/9 imzayla doğrulandı (eşik 5). 9928 röle ayrıştırıldı; uzlaşıdan seçilen 3 röleyle devre kuruldu; mikro-tanımlayıcı özetleri imzalı uzlaşıdakiyle eşleşti. Olumsuz: tek karakter bozulması (0 imza), 4 imza, otorite anahtarı yok, saat ±3 gün, bozuk sertifikalar, pinli olmayan otorite sertifikaları: 6/6 reddedildi. Yakalamada DNS yok. **Sınırlar:** saat RTC'den (güvenilmez, ±1 gün tolerans; en çok ~1 günlük uzlaşı yeniden oynatılabilir); röle seçimi yalnız bant genişliğiyle orantılı (Tor'un konum ağırlıkları, aile kuralları yok); giriş rölesi kalıcılığı (guard) yok; her dizin isteği ayrı devre değil, ayrı bağlantı kullanıyor; açılışta yedek röle IP'mizi görür (Tor'da da öyle); uzlaşı farkları (diff) yok, her açılışta 3,5 MB iner. |
| T5 | İç arayüz: `tor_baglan(ad, port)`; DNS ismi Tor içinde (rölede) çözülür, yerel DNS yok | pcap: yalnızca guard bağlantıları, UDP/53 yok | **tamam** (QEMU'da gerçek ağla). `tor_baglan(ana_bilgisayar, port)` her çağrıda yeni 3 atlamalı devre kurar; çıkış, uzlaşıyla özeti doğrulanmış mikro-tanımlayıcıdaki politikaya göre seçilir; BEGIN/DATA/END ve gönderme/alma pencereleri (SENDME) çalışır. `icanhazip.com:80` isteği çıkış rölesinin IP'sini döndürdü (bizim IP'miz değil). `127.0.0.1:80` EXITPOLICY, geçersiz ad RESOLVEFAILED ile reddedildi. Yakalamada DNS yok (53. portlu bağlantı, o portu OR portu yapan bir Tor rölesiydi; analizör artık TLS akışını DNS saymıyor). **Sınırlar:** devre önbelleği/yeniden kullanımı yok (her bağlantı yeni devre, yavaş), akış zaman aşımı yok, gelen SENDME etiketleri doğrulanmıyor, tek akış/devre, uygulamalar henüz bu arayüzü kullanmıyor, uygulama katmanı TLS'i Tor üzerinden henüz yok (çekirdek TLS'i yalnız doğrudan TCP'ye bağlı). |
| T6 | Tek çıkış yolu: ham TCP/IP yalnızca Tor modülüne açık; başka kod doğrudan dışarı çıkamaz. Tor yoksa trafik kesilir. | Tüm modüller üzerinden doğrudan çıkış denemesi başarısız olmalı | **tamam** (QEMU'da). `cikis.rs`: ağ cihazının tek gönderim noktası `VirtioAg::gonder` her çerçeveyi filtreler; yalnızca ARP, DHCP (68→67) ve `izin_ver` ile kaydedilmiş TCP hedefleri geçer. Kayıt yalnızca çekirdeğe sabitlenmiş röleler ve imzası doğrulanmış uzlaşıdan seçilen giriş rölesi için yapılır. 8 sızıntı çerçevesi (DNS ×2, NTP, ICMP, izinsiz TCP ×2, IP parçası, IPv6) cihaza verilip hepsi düşürüldü; uygulama yolundan izinsiz doğrudan TCP (eski ana-makine sınaması) engellendi; yakalamada bu hedeflere sıfır paket. Filtre karar mantığı açılışta kendi kendine sınanır (12. KAT). Tor yolu filtreyle birlikte çalışmaya devam etti. **Sınırlar:** filtre IP/port düzeyinde; izinli röleye giden TCP'nin içeriği TLS+Tor'dur ve ayrıca denetlenmez. Çekirdek/uygulama kodu aynı adres alanında olduğundan, ring-0 kod filtreyi atlayıp aygıt kayıtlarına doğrudan yazabilir (kullanıcı kipi uygulamaları ise yalnızca sistem çağrısı görür, ham ağ erişimi yok). "Tor yoksa trafik kesilir" sağlanır: izin listesi yalnızca Tor yolundan beslenir. DHCP istemcisi gizlilik ayak izi bırakır (MAC rastgele, ana makine adı yok varsayımı yeniden doğrulanmalı). |
| T7 | `anonimlik/` test düzeneğiyle tüm şartname maddelerini yeniden ölç | G1–G4 gerçek ağda | yok |

## Risk kaydı (sıfırlanamaz; azaltılır ve ölçülür)

| Risk | Azaltma | Kalan risk | Durum |
|------|---------|------------|-------|
| Zayıf rastgelelik (anahtarlar tahmin edilebilir) | T0: RDSEED/RDRAND + virtio-rng karışımı, sağlık sınaması, DRBG; kaynak yoksa ağ ve TLS **açılmaz**; zayıf yedek yok | Tek bir kaynak varsa ona güvenilir; donanım RNG'sinin arka kapılı olma ihtimali (karıştırma bunu azaltır, sıfırlamaz); gerçek donanımda test edilmedi | azaltıldı |
| Kripto kütüphanesi yanlış derlenmiş/bozuk | Her açılışta 9 bilinen-cevap sınaması (SHA-1/256/512, AES-128, ChaCha20, HMAC, HKDF, X25519, Ed25519); geçmezse ağ açılmaz | KAT yan kanalları, tasarım hatalarını veya tedarik zinciri saldırısını yakalamaz; `rustls-rustcrypto` ön sürüm ve denetimsiz | kısmen azaltıldı |
| Her şey ring 0'da: bellek hatası tüm sistemi ele geçirir | Rust bellek güvenliği; `unsafe` modüllerde sınırlı. **Asıl azaltma: Aşama 4b (kullanıcı modu) Tor'dan ÖNCE** | 4b yapılana kadar risk tam | **açık, sıradaki iş** |
| Doğrulanmamış röle listesi (T4) | T4'te dizin imzası doğrulaması + sabitlenmiş otorite anahtarları | T4 yapılana kadar istemci anonim sayılmaz | açık |
| Tedarik zinciri (crates.io bağımlılıkları) | Sürümler `Cargo.lock` ile sabit | İnceleme/yeniden üretilebilir derleme yok | açık |
| Çok işlemcili/yan kanal saldırıları | Tek işlemcili tasarım | Zamanlama yan kanalları değerlendirilmedi | açık |

## Dürüst beklenti

- **T4 (dizin doğrulama) yapılmadan bu istemci anonim sayılmaz:** imzasız/doğrulanmamış bir röle listesine güvenen istemci,
  saldırganın kontrol ettiği rölelere yönlendirilebilir.
- Tor'un tüm özellikleri hedef değil: köprüler, onion servisler, devre izolasyonu inceliği ve yük dengeleme
  sonraya. İlk hedef: **doğrulanmış uzlaşı + 3 sekmeli devre + güvenli akış**.
- Bu parçalar aylar sürecek mühendislik ve dış denetim ister. Bu çekirdek, o denetim olmadan **kimsenin
  hayati önem taşıyan bir iş için güvenmemesi gereken** bir araştırma projesi olarak kalır.
- Çekirdek içinde (ring 0) çalışıyor: Tor istemcisindeki bir bellek hatası bütün sistemi ele geçirir. Kullanıcı modu
  ve sistem çağrıları (Aşama 4b) bu yüzden Tor'dan sonra değil, mümkün olan en erken zamanda yapılmalı.
