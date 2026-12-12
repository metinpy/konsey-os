//! YALNIZCA SINAMA İMAJI (`--features rapor`): açılış günlüğünü, hataları ve donanım durumunu yerel ağa UDP yayını
//! (kapı 6666) olarak gönderir; böylece gerçek makinede neyin çalıştığı fotoğraf çekmeden izlenebilir.
//! DİKKAT: bu yayın çıkış filtresini ATLAR ve ANONİM DEĞİLDİR. Normal imajda bu kod hiç derlenmez.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU8, AtomicUsize, Ordering};

const BOY: usize = 32 * 1024;
static HALKA: [AtomicU8; BOY] = [const { AtomicU8::new(0) }; BOY];
static YAZILAN: AtomicUsize = AtomicUsize::new(0);
static GONDERILEN: AtomicUsize = AtomicUsize::new(0);
pub static TUS_SAYISI: AtomicU32 = AtomicU32::new(0);
pub static FARE_SAYISI: AtomicU32 = AtomicU32::new(0);
pub static DUGME_SAYISI: AtomicU32 = AtomicU32::new(0);

/// Seri porta giden her bayt buraya da yazılır (yığın gerektirmez, kesme içinden güvenli).
pub fn bayt(b: u8) {
    let i = YAZILAN.fetch_add(1, Ordering::Relaxed);
    HALKA[i % BOY].store(b, Ordering::Relaxed);
}

fn cerceve(mac: [u8; 6], ip: [u8; 4], veri: &[u8]) -> Vec<u8> {
    let udp_uz = 8 + veri.len();
    let mut b = alloc::vec![0x45u8, 0, 0, 0, 0, 0, 0, 0, 64, 17, 0, 0];
    b[2..4].copy_from_slice(&((20 + udp_uz) as u16).to_be_bytes());
    b.extend_from_slice(&ip);
    b.extend_from_slice(&[255, 255, 255, 255]);
    let mut t: u32 = b.chunks(2).map(|c| u32::from(u16::from_be_bytes([c[0], c[1]]))).sum();
    while t >> 16 != 0 {
        t = (t & 0xFFFF) + (t >> 16);
    }
    b[10..12].copy_from_slice(&(!(t as u16)).to_be_bytes());
    let mut c = alloc::vec![0xFFu8; 6];
    c.extend_from_slice(&mac);
    c.extend_from_slice(&[8, 0]);
    c.extend(b);
    c.extend_from_slice(&6666u16.to_be_bytes());
    c.extend_from_slice(&6666u16.to_be_bytes());
    c.extend_from_slice(&(udp_uz as u16).to_be_bytes());
    c.extend_from_slice(&[0, 0]);
    c.extend_from_slice(veri);
    while c.len() < 60 {
        c.push(0);
    }
    c
}

/// Bekleyen günlüğü satır satır ("KR|" önekiyle) yayınlar. Ağ kilidi doluysa bir şey yapmaz.
pub fn gonder() {
    let son = YAZILAN.load(Ordering::Relaxed);
    let mut bas = GONDERILEN.load(Ordering::Relaxed);
    if son.saturating_sub(bas) > BOY {
        bas = son - BOY;
    }
    if bas >= son {
        return;
    }
    let ham: Vec<u8> = (bas..son).map(|i| HALKA[i % BOY].load(Ordering::Relaxed)).collect();
    let metin = String::from_utf8_lossy(&ham).replace('\r', "");
    let mut paket = Vec::new();
    for satir in metin.split('\n').filter(|s| !s.is_empty()) {
        let s = format!("KR|{satir}\n");
        if paket.len() + s.len() > 1200 && !paket.is_empty() {
            if !yayinla(&paket) {
                return;
            }
            paket.clear();
        }
        paket.extend_from_slice(&s.as_bytes()[..s.len().min(1200)]);
    }
    if !paket.is_empty() && !yayinla(&paket) {
        return;
    }
    GONDERILEN.store(son, Ordering::Relaxed);
}

fn yayinla(veri: &[u8]) -> bool {
    let Some(mac) = crate::tcpip::mac() else { return false };
    let ip = crate::tcpip::adres().map(|a| a.address().octets()).unwrap_or([0; 4]);
    crate::tcpip::suzgecsiz_gonder(&cerceve(mac, ip, veri))
}

/// Saniyede bir günlüğü, beş saniyede bir donanım durumunu yollar.
pub async fn gorev() {
    let mut n = 0u32;
    loop {
        crate::gorev::uyku_ms(1000).await;
        n += 1;
        if n % 5 == 2 {
            let ip = crate::tcpip::adres().map(|a| format!("{a}")).unwrap_or_else(|| String::from("yok"));
            let ekran = x86_64::instructions::interrupts::without_interrupts(|| crate::ekran::EKRAN.try_lock().and_then(|e| e.as_ref().map(|e| e.ekran_boyutu())));
            crate::seri_yazdirln!(
                "[durum] {}s ip={} ekran={:?} tus={} fare_hareket={} fare_tik={} ps2_fare={} usb=({}) tor={}",
                crate::gorev::simdi_ms() / 1000,
                ip,
                ekran,
                TUS_SAYISI.load(Ordering::Relaxed),
                FARE_SAYISI.load(Ordering::Relaxed),
                DUGME_SAYISI.load(Ordering::Relaxed),
                crate::fare::var(),
                crate::usb::ozet(),
                crate::kabuk::tor_bagli()
            );
            for s in crate::tcpip::ag_tanilama().lines() {
                crate::seri_yazdirln!("[ag] {s}");
            }
        }
        gonder();
    }
}
