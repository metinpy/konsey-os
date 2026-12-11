# KonseyOS çekirdeği (Rust)

Sıfırdan yazılan x86_64 çekirdek. Çalıştırma: ./calistir.sh (QEMU gerekir).
Aşama 1: açılış, seri günlük, ekrana Türkçe yazı, panik işleyicisi.

## Anonimlik

Tasarım kuralları ve ölçülebilir gereksinimler: ../anonimlik/SARTNAME.md (bölüm 4: Rust çekirdeği için ilkeler).
Bu çekirdek ağ yığını ve Tor istemcisi olmadan anonim değildir; şartnamedeki hiçbir madde henüz bu çekirdekte sağlanmıyor.
