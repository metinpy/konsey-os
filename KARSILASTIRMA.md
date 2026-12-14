# KonseyOS ve diğer işletim sistemleri: dürüst karşılaştırma (2026-12-12)

Önce ölçüt: KonseyOS **12 bin satır** kendi yazdığımız Rust çekirdeği (37 dosya, 29 commit), bir kişinin birkaç haftalık işi, **QEMU dışında hiç
çalıştırılmadı**, hiçbir üçüncü taraf denetiminden geçmedi. Aşağıdaki projeler yıllardır, onlarca/yüzlerce kişiyle, gerçek kullanıcılarla geliştiriliyor.
Bu yüzden "daha iyi" iddiası yoktur; yalnızca **farklı olduğumuz yerler** ve **geride kaldığımız yerler** vardır.

Dış bilgiler web aramasıyla (Aralık 2026) denetlendi; kaynaklar en altta. Doğrulayamadığım şeyi "doğrulanmadı" diye işaretledim.

## 1. Anonimlik odaklı sistemler: Tails, Whonix, Qubes

| | KonseyOS | Tails | Whonix | Qubes OS |
|---|---|---|---|---|
| Ne | Sıfırdan Rust çekirdeği, Tor istemcisi dahil | Debian tabanlı canlı sistem, tüm trafik Tor'dan | İki sanal makine: Gateway (Tor) + Workstation | Xen ile bölmelendirilmiş masaüstü; Whonix şablonu var |
| Olgunluk | Araştırma prototipi, v0.1.0 | 2026'da 7.x sürüm serisi, her ay/2 haftada güncelleme (7.12: 3 Eylül 2026) | 18 serisi güncel | 4.3 serisi desteklenen tek sürüm (4.3.2: 2 Ekim 2026) |
| Gerçek donanım | Yalnızca Fujitsu E751 | Geniş | Sanal makine/Qubes üzerinde | Seçili donanım listesi |
| Tarayıcı / uygulamalar | Yok (yalnızca metin görüntüleyici) | Tor Browser, e-posta, Electrum, ofis... | Tor Browser vb. tam Linux | Tam Linux uygulamaları |
| Güvenlik denetimi | Yok | Üçüncü taraf denetimleri ve büyük topluluk incelemesi | Topluluk incelemesi | Uzun yıllık inceleme, güvenlik duyuru süreci (XSA vb.) |
| Tor çıkış zorlaması | Tek çıkış noktası paket filtresi (`cikis.rs`): yalnızca Tor röleleri, DHCP, ARP | Güvenlik duvarı kuralları | Gateway/Workstation ayrımı | Ağ sanal makinesi + Whonix |
| Kalıcılık | Hiç yok (bilinçli) | İsteğe bağlı şifreli kalıcı depolama | Sanal disk | Sanal diskler |
| Saldırı yüzeyi | Küçük (12 bin satır + ~174 bağımlılık) ama denetlenmemiş | Tam Linux çekirdeği + GNOME + Firefox tabanlı tarayıcı: çok büyük ama çok incelenmiş | Büyük | Büyük ama bölmelendirilmiş |

**Farkımız (gerçek):** (a) çekirdek, ağ yığını ve Tor istemcisi tek küçük, Rust'ta yazılmış kod tabanı; Linux çekirdeği, systemd, tarayıcı motoru yok;
(b) açılışta kendi kendini sınar ve sınama başarısızsa ağı açmaz (fail-closed); (c) Tor röle bağlantısının TLS ilk uçuşu gerçek Tor 0.4.9'unkiyle
bayt bayt aynı (ölçüldü); (d) tekrarlanabilir derleme (aynı çekirdek SHA-256).

**Geride olduğumuz yerler (büyük):** Tails/Whonix/Qubes gerçek tarayıcı, Tor'un tüm özellikleri (köprüler, pluggable transport, onion servisleri, conflux),
sürücü genişliği, yıllar süren hata ayıklama ve topluluk güvenini sunuyor; biz bunların hiçbirini sunmuyoruz. Tails ya da Whonix kullanmak,
bugün **gerçek anonimlik için kesinlikle daha güvenli bir seçimdir**.

## 2. Rust ile yazılmış işletim sistemleri

| | KonseyOS | Redox OS | Asterinas | Diğerleri (kısa) |
|---|---|---|---|---|
| Hedef | Anonimlik, tek amaç | Genel amaçlı Rust mikroçekirdek masaüstü | Linux ABI uyumlu Rust "framekernel" (bulut/VM önceliği) | Theseus: araştırma (intralingual); Tock: gömülü, güvenli çok-uygulama; Hermit: unikernel (bulut) |
| Olgunluk | v0.1.0, QEMU | 2026'da aylık ilerleme raporları: Cargo + rustc çalışıyor, GTK3 arka ucu, USB oyun kolları, gerçek donanımda iyileşmeler; hâlâ birçok dizüstüde sürücü boşlukları olabilir (doğrulanmadı: kaynak zayıf) | 0.18 (Haz 2026), 0.19 (Eki 2026: DRM alt sistemi, X.Org); 2026 önceliği "üretim hazırlığı" (VM'lerde) | (güncel durum doğrulanmadı) |
| Uygulama uyumu | Yok | Kendi relibc/Orbital uygulamaları | Linux ikilileri (yüzlerce sistem çağrısı) | Değişken |
| Anonimlik tasarımı | **Var, ana amaç** | Yok (amaç bu değil) | Yok | Yok |
| Çoklu işlem / bellek korumalı kullanıcı alanı | Var ama minik: ring 3 süreç, 7 saldırı testi | Tam | Tam (Linux uyumlu) | Değişken |

**Farkımız:** Rust OS'lerin hiçbiri anonimlik ağını (Tor, çıkış filtresi, MAC/kimlik gizleme, gizli veri silme) çekirdek tasarımının merkezine koymuyor; KonseyOS tam olarak bunu yapıyor.
**Geride olduğumuz yer:** donanım desteği, uygulama ekosistemi, çoklu görev, dosya sistemi, ağ kartı sürücüleri, olgunluk. Redox ve Asterinas bu eksenlerde bizden **çok ileride**.

## 3. Dürüst sonuç

- KonseyOS bugün bir **kavram kanıtı**: "küçük, Rust, fail-closed, Tor'a bağlı bir sistem mümkün mü?" sorusuna QEMU'da "evet" diyor.
- Gerçek kullanıcı için gerekli olan her şeyde (donanım, tarayıcı, denetim, topluluk, Tor özellikleri) Tails/Whonix/Qubes **çok** önde.
- Bizi anlamlı kılan yol: gerçek donanımda çalıştırmak, denetim aldırmak, uygulama yüzeyini bilinçli küçük tutmak, ölçümleri yayınlamak.
- Bu belgedeki "farkımız" maddeleri ölçülmüş şeylerdir; "olgunluk/uyumluluk" iddiası içermez.

## Kaynaklar

- [Tails 7.12](https://blog.torproject.org/new-release-tails-7_12/) ve diğer 7.x sürüm duyuruları (Tor Blog)
- [Redox OS Nisan 2026 (Phoronix)](https://phoronix.com/news/redox-os-april-2026), [Haziran 2026](https://phoronix.com/news/Redox-OS-June-2026), [Eylül 2026](https://phoronix.com/news/Redox-OS-September-2026)
- [Asterinas 0.18](https://phoronix.com/news/asterinas-0.18), [Asterinas 0.19](https://phoronix.com/news/Asterinas-0.19-Released), [USENIX ATC'25 makalesi](https://www.usenix.org/conference/atc25/presentation/peng-yuke)
- [Qubes OS 4.3.1](https://qubes-os.org/news/2026/06/11/qubes-os-4-3-1-has-been-released/), [Qubes 4.3 / Whonix 18 şablonları](https://www.linuxtoday.com/blog/qubes-os-4-3-brings-fedora-42-debian-13-and-whonix-18-templates/)
- Whonix sürüm ayrıntıları ve Qubes 4.3.2 tarihi zayıf kaynaklardan; resmi sitelerden doğrulanmadı (whonix.org, qubes-os.org).
