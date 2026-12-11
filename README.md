# KonseyOS çekirdeği (Rust)

Sıfırdan yazılan x86_64 çekirdek. Çalıştırma: `./calistir.sh` (QEMU gerekir). Seri günlük: `seri.log`,
sanal ağ kartının tüm trafiği: `ag.pcap`. Ağ sınaması için ana makinede `python3 sunucu_testi.py` çalışmalı.

## Durum

| Aşama | İçerik | Durum |
|-------|--------|-------|
| 1 | Açılış, seri günlük, Türkçe ekran yazısı, panik işleyicisi | tamam |
| 2 | GDT/TSS, IDT, istisnalar (çift hata ayrı yığında), 100 Hz zamanlayıcı, klavye | tamam |
| 3 | Sayfa tablosu, kare ayırıcı, çekirdek yığını, serbest bırakılan belleği sıfırlayan ayırıcı | tamam |
| 4 | Görevler (çoklu iş parçacığı), sistem çağrıları, kullanıcı modu | yok |
| 5 | PCI taraması, virtio-net sürücüsü (rastgele MAC), TCP/IP (smoltcp: DHCP, ARP, TCP) | tamam (QEMU'da) |
| 6 | Tek çıkış yollu ağ hizmeti ve Tor istemcisi | yok |

## Anonimlik (../anonimlik/SARTNAME.md)

| Madde | Bu çekirdekte durum |
|-------|---------------------|
| G1 trafik yalnızca Tor'a | **sağlanmıyor**: Tor yok, çekirdek tek bir ana makine sunucusuna düz TCP ile bağlanıyor (sınama) |
| G3 yerel DNS yok | çekirdek hiç DNS sorgusu yapmıyor, DHCP'nin verdiği DNS sunucuları yok sayılıyor; yakalamada UDP/53 yok |
| G4 rastgele MAC | **var**: her açılışta yeni, yerel yönetilen MAC; donanım MAC'i hiç kullanılmıyor (iki açılışta farklı MAC görüldü) |
| G6 bellek silme | kısmen: çekirdek yığınında serbest bırakılan bellek sıfırlanıyor; fiziksel kareler kapanışta henüz silinmiyor |
| diğerleri | sağlanmıyor / uygulanamaz henüz |

Çekirdek Tor olmadan **anonim değildir**; yukarıdaki ilk iki madde yalnızca "yerel sızıntı yapmıyor" demektir.

## Bilinen sınırlar

- Klavye şimdilik ABD düzeninde (Türkçe Q düzeni sonraki iş).
- Ekran dolunca baştan başlıyor (kaydırma yok).
- Yalnızca BIOS önyükleme, yalnızca QEMU'da denendi; gerçek donanımda denenmedi.
- virtio-net yalnızca eski (legacy) G/Ç arayüzüyle ve yoklama ile çalışıyor; kesme tabanlı alım yok.
- TCP sınamasından sonra bağlantı düzgün kapatılmıyor (sunucu tarafı FIN yeniden gönderimi görülüyor).
- RDRAND yoksa rastgelelik TSC zamanlamasına düşüyor (zayıf; yalnızca MAC/port gizleme için).
