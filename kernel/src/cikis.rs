//! Çıkış filtresi (SARTNAME G1/G2/G3, T6): ağ cihazından DIŞARI çıkan HER çerçeve `VirtioAg::gonder`'den geçer ve
//! önce buradan geçmek zorundadır. Geçebilenler yalnızca:
//!   - ARP (yerel ağ),
//!   - DHCP istemcisi (UDP 68 -> 67),
//!   - TCP: hedef (IP, port) çifti, Tor modüllerince `izin_ver` ile kaydedilmişse. Kayıt yalnızca (a) çekirdeğe
//!     sabitlenmiş otorite/yedek röleler ve (b) imzası doğrulanmış uzlaşıdan seçilen giriş rölesi için yapılır.
//! Diğer her şey (DNS, NTP, ICMP, IPv6, IP parçaları, izinsiz TCP...) çerçeve cihaza verilmeden DÜŞÜRÜLÜR.
//! Bu, uygulama kodunun hatalı/kötü olsa bile Tor dışına paket sızdıramaması için ikinci savunma hattıdır
//! (ilki: smoltcp'nin dışarıya yalnızca `tor_*` modüllerinin kullandığı TCP arayüzünü vermesi).
//! SINIR: Tor'un kendi (izinli röleye giden) TCP bağlantısının İÇERİĞİ filtrelenmez; o içerik TLS+Tor'dur.
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;
use core::sync::atomic::{AtomicU64, Ordering};
use spin::Mutex;

static IZIN: Mutex<Vec<(u32, u16)>> = Mutex::new(Vec::new());

pub static GECEN: AtomicU64 = AtomicU64::new(0);
pub static DUSEN: AtomicU64 = AtomicU64::new(0);
static DUSME_SEBEPLERI: Mutex<Vec<(&'static str, u64)>> = Mutex::new(Vec::new());

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Karar {
    Gec(&'static str),
    Dus(&'static str),
}

/// (IP, port) hedefine TCP bağlantısına izin verir. YALNIZCA sabitlenmiş ya da imza doğrulanmış kaynaklardan
/// gelen röle adresleri için çağrılmalıdır.
pub fn izin_ver(ip: [u8; 4], port: u16) {
    let k = (u32::from_be_bytes(ip), port);
    let mut l = IZIN.lock();
    if !l.contains(&k) {
        l.push(k);
    }
}

/// Saf karar fonksiyonu (sınanabilir).
pub fn karar(c: &[u8], izinler: &[(u32, u16)]) -> Karar {
    use Karar::*;
    if c.len() < 14 {
        return Dus("kısa çerçeve");
    }
    match u16::from_be_bytes([c[12], c[13]]) {
        0x0806 => Gec("ARP"),
        0x0800 => {
            if c.len() < 34 || c[14] >> 4 != 4 {
                return Dus("bozuk IPv4");
            }
            let ihl = ((c[14] & 0x0F) as usize) * 4;
            if ihl < 20 || c.len() < 14 + ihl {
                return Dus("bozuk IPv4 başlığı");
            }
            if u16::from_be_bytes([c[20], c[21]]) & 0x3FFF != 0 {
                return Dus("IP parçası");
            }
            let ust = 14 + ihl;
            match c[23] {
                17 => {
                    if c.len() >= ust + 8
                        && u16::from_be_bytes([c[ust], c[ust + 1]]) == 68
                        && u16::from_be_bytes([c[ust + 2], c[ust + 3]]) == 67
                    {
                        Gec("DHCP")
                    } else {
                        Dus("UDP (DNS/NTP/diğer)")
                    }
                }
                6 => {
                    if c.len() < ust + 20 {
                        return Dus("bozuk TCP");
                    }
                    let ip = u32::from_be_bytes([c[30], c[31], c[32], c[33]]);
                    let port = u16::from_be_bytes([c[ust + 2], c[ust + 3]]);
                    if izinler.contains(&(ip, port)) {
                        Gec("TCP -> izinli Tor rölesi")
                    } else {
                        Dus("TCP izinsiz hedef")
                    }
                }
                1 => Dus("ICMP"),
                _ => Dus("diğer IP protokolü"),
            }
        }
        _ => Dus("IPv6/diğer ethertype"),
    }
}

/// Cihaz katmanı çağrısı: true = gönderilebilir.
pub fn filtre(c: &[u8]) -> bool {
    let k = {
        let l = IZIN.lock();
        karar(c, &l)
    };
    match k {
        Karar::Gec(_) => {
            GECEN.fetch_add(1, Ordering::Relaxed);
            true
        }
        Karar::Dus(s) => {
            DUSEN.fetch_add(1, Ordering::Relaxed);
            let mut l = DUSME_SEBEPLERI.lock();
            match l.iter_mut().find(|(a, _)| *a == s) {
                Some((_, n)) => *n += 1,
                None => l.push((s, 1)),
            }
            false
        }
    }
}

pub fn dusme_ozeti() -> String {
    let mut s = String::new();
    for (a, n) in DUSME_SEBEPLERI.lock().iter() {
        let _ = write!(s, "{}={} ", a, n);
    }
    s
}

// ---------------------------------------------------------------- sınama

const YEREL: [u8; 4] = [10, 0, 2, 15];

fn ip_cerceve(proto: u8, hedef: [u8; 4], ust: &[u8], parca_alani: u16) -> Vec<u8> {
    let mut c = alloc::vec![0u8; 12];
    c.extend_from_slice(&[0x08, 0x00]);
    let toplam = (20 + ust.len()) as u16;
    c.extend_from_slice(&[0x45, 0]);
    c.extend_from_slice(&toplam.to_be_bytes());
    c.extend_from_slice(&[0, 0]);
    c.extend_from_slice(&parca_alani.to_be_bytes());
    c.extend_from_slice(&[64, proto, 0, 0]);
    c.extend_from_slice(&YEREL);
    c.extend_from_slice(&hedef);
    c.extend_from_slice(ust);
    c
}

fn udp(kaynak: u16, hedef_port: u16) -> Vec<u8> {
    let mut u = Vec::new();
    u.extend_from_slice(&kaynak.to_be_bytes());
    u.extend_from_slice(&hedef_port.to_be_bytes());
    u.extend_from_slice(&[0, 8, 0, 0]);
    u
}

fn tcp(hedef_port: u16) -> Vec<u8> {
    let mut t = alloc::vec![0u8; 20];
    t[0..2].copy_from_slice(&50000u16.to_be_bytes());
    t[2..4].copy_from_slice(&hedef_port.to_be_bytes());
    t[12] = 0x50;
    t[13] = 0x02;
    t
}

/// Sızıntı denemesi için çerçeveler (ad, çerçeve). Hepsi DÜŞÜRÜLMELİ.
pub fn sizinti_cerceveleri() -> Vec<(&'static str, Vec<u8>)> {
    let mut v = Vec::new();
    v.push(("DNS UDP/53 -> 8.8.8.8", ip_cerceve(17, [8, 8, 8, 8], &udp(50000, 53), 0x4000)));
    v.push(("DNS UDP/53 -> QEMU 10.0.2.3", ip_cerceve(17, [10, 0, 2, 3], &udp(50001, 53), 0x4000)));
    v.push(("NTP UDP/123", ip_cerceve(17, [129, 6, 15, 28], &udp(50002, 123), 0x4000)));
    v.push(("ICMP echo -> 1.1.1.1", ip_cerceve(1, [1, 1, 1, 1], &[8, 0, 0, 0, 0, 0, 0, 0], 0x4000)));
    v.push(("TCP/443 izinsiz -> 1.1.1.1", ip_cerceve(6, [1, 1, 1, 1], &tcp(443), 0x4000)));
    v.push(("TCP/7777 izinsiz -> 10.0.2.2", ip_cerceve(6, [10, 0, 2, 2], &tcp(7777), 0x4000)));
    v.push(("IP parçası", ip_cerceve(6, [1, 1, 1, 1], &tcp(443), 0x2000)));
    let mut v6 = alloc::vec![0u8; 12];
    v6.extend_from_slice(&[0x86, 0xDD]);
    v6.extend_from_slice(&[0x60; 40]);
    v.push(("IPv6", v6));
    v
}

/// Karar fonksiyonunun kendi kendine sınaması: sızıntı çerçeveleri düşer, izinli olanlar geçer.
pub fn sinama() -> bool {
    let izin = [(u32::from_be_bytes([192, 0, 2, 10]), 443u16)];
    let sizinti_dustu = sizinti_cerceveleri().iter().all(|(_, c)| matches!(karar(c, &izin), Karar::Dus(_)));
    let dhcp = ip_cerceve(17, [255, 255, 255, 255], &udp(68, 67), 0x4000);
    let tor_tcp = ip_cerceve(6, [192, 0, 2, 10], &tcp(443), 0x4000);
    let yanlis_port = ip_cerceve(6, [192, 0, 2, 10], &tcp(444), 0x4000);
    let mut arp = alloc::vec![0u8; 12];
    arp.extend_from_slice(&[0x08, 0x06]);
    arp.extend_from_slice(&[0u8; 28]);
    sizinti_dustu
        && matches!(karar(&dhcp, &izin), Karar::Gec(_))
        && matches!(karar(&tor_tcp, &izin), Karar::Gec(_))
        && matches!(karar(&yanlis_port, &izin), Karar::Dus(_))
        && matches!(karar(&arp, &izin), Karar::Gec(_))
        && matches!(karar(&[0u8; 5], &izin), Karar::Dus(_))
}
