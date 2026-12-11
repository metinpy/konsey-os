# KonseyOS çekirdeği (Rust)

Sıfırdan yazılan x86_64 çekirdek. Çalıştırma: `./calistir.sh` (QEMU gerekir). Seri günlük: `seri.log`.

## Durum

| Aşama | İçerik | Durum |
|-------|--------|-------|
| 1 | Açılış, seri günlük, Türkçe ekran yazısı, panik işleyicisi | tamam |
| 2 | GDT/TSS, IDT, istisnalar (çift hata ayrı yığında), 100 Hz zamanlayıcı, klavye | tamam |
| 3 | Sayfa tablosu, kare ayırıcı, çekirdek yığını, serbest bırakılan belleği sıfırlayan ayırıcı | tamam |
| 4 | Görevler (çoklu iş parçacığı), sistem çağrıları, kullanıcı modu | yok |
| 5 | PCI, virtio-net sürücüsü, TCP/IP | yok |
| 6 | Tek çıkış yollu ağ hizmeti ve Tor istemcisi | yok |

## Anonimlik

Gereksinimler ve test yöntemleri: `../anonimlik/SARTNAME.md`.

Bu çekirdekte şu an yalnızca G6'nın bir parçası var: çekirdek yığınında serbest bırakılan bellek
anında sıfırlanıyor (çekirdeğin kendi öz-sınaması geçiyor). Fiziksel kareler kapanışta henüz silinmiyor.
Ağ yığını ve Tor olmadığı için çekirdek **anonim değildir**; diğer maddeler sağlanmıyor.

## Bilinen sınırlar

- Klavye şimdilik ABD düzeninde (Türkçe Q düzeni sonraki iş).
- Ekran dolunca baştan başlıyor (kaydırma yok).
- Yalnızca BIOS önyükleme, yalnızca QEMU'da denendi; gerçek donanımda denenmedi.
