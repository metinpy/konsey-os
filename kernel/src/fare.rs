//! PS/2 fare (8042 yardımcı kapısı, IRQ12). Standart 3 bayt paketler; IntelliMouse (tekerlek) destekleniyorsa 4 bayt.
//! Kural (kesme.rs ile aynı): işleyici ekrana dokunmaz, yalnızca olay halkasına yazar. Masaüstü görevi olayları okur.
//! Sınır: yalnızca PS/2. USB fareler (ör. xHCI) ayrı bir sürücü gerektirir (bkz. usb.rs). Dizüstü touchpad/trackpoint
//! çoğunlukla PS/2 uyumlu çalışır; gerçek donanımda denenmedi.
use crate::kesme::{PICLER, PIC2_OFSET};
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use spin::Mutex;
use x86_64::instructions::interrupts;
use x86_64::instructions::port::Port;
use x86_64::structures::idt::InterruptStackFrame;

pub const FARE_VEKTOR: u8 = PIC2_OFSET + 4; // IRQ12

#[derive(Clone, Copy, Debug, Default)]
pub struct Olay {
    pub dx: i32,
    pub dy: i32, // ekran yönü: aşağı pozitif
    pub tekerlek: i32,
    pub dugme: u8, // bit0 sol, bit1 sağ, bit2 orta
}

struct Cozucu {
    bayt: [u8; 4],
    n: usize,
    boyut: usize,
}

struct Halka {
    veri: [Olay; 128],
    bas: usize,
    son: usize,
}

static COZUCU: Mutex<Cozucu> = Mutex::new(Cozucu { bayt: [0; 4], n: 0, boyut: 3 });
static HALKA: Mutex<Halka> = Mutex::new(Halka { veri: [Olay { dx: 0, dy: 0, tekerlek: 0, dugme: 0 }; 128], bas: 0, son: 0 });
static VAR: AtomicBool = AtomicBool::new(false);
static KIMLIK: AtomicU8 = AtomicU8::new(0);

pub fn var() -> bool {
    VAR.load(Ordering::Relaxed)
}

pub fn tekerlek_var() -> bool {
    KIMLIK.load(Ordering::Relaxed) == 3
}

fn durum() -> u8 {
    unsafe { Port::<u8>::new(0x64).read() }
}

fn yazmaya_hazir() -> bool {
    for _ in 0..200_000 {
        if durum() & 2 == 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

fn okumaya_hazir() -> bool {
    for _ in 0..200_000 {
        if durum() & 1 != 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

fn denetleyici_komutu(k: u8) -> bool {
    if !yazmaya_hazir() {
        return false;
    }
    unsafe { Port::<u8>::new(0x64).write(k) };
    true
}

fn veri_yaz(v: u8) -> bool {
    if !yazmaya_hazir() {
        return false;
    }
    unsafe { Port::<u8>::new(0x60).write(v) };
    true
}

fn veri_oku() -> Option<u8> {
    if !okumaya_hazir() {
        return None;
    }
    Some(unsafe { Port::<u8>::new(0x60).read() })
}

/// Fareye bir bayt gönderir ve ACK (0xFA) bekler.
fn fareye_gonder(v: u8) -> bool {
    for _ in 0..3 {
        if !denetleyici_komutu(0xD4) || !veri_yaz(v) {
            return false;
        }
        match veri_oku() {
            Some(0xFA) => return true,
            Some(0xFE) => continue, // yeniden gönder
            _ => return false,
        }
    }
    false
}

/// Fareyi başlatır. Kesmeler KAPALIYKEN (ya da hiç gelmiyorken) yoklamalı çalışır. Fare yoksa false döner, hiçbir şey açılmaz.
pub fn baslat() -> bool {
    interrupts::without_interrupts(|| {
        // eski veriyi boşalt
        for _ in 0..16 {
            if durum() & 1 != 0 {
                let _ = unsafe { Port::<u8>::new(0x60).read() };
            }
        }
        if !denetleyici_komutu(0xA8) {
            return false; // yardımcı kapıyı aç
        }
        // yapılandırma baytı: IRQ12'yi aç, yardımcı saati aç
        if !denetleyici_komutu(0x20) {
            return false;
        }
        let Some(mut cfg) = veri_oku() else { return false };
        cfg |= 0b10; // IRQ12 etkin
        cfg &= !0b10_0000; // yardımcı saat devre dışı bitini temizle (açık)
        if !denetleyici_komutu(0x60) || !veri_yaz(cfg) {
            return false;
        }
        if !fareye_gonder(0xF6) {
            return false; // varsayılanlar: bu aşamada ACK yoksa fare yok
        }
        // IntelliMouse tekerleği: örnek hızı dizisi 200,100,80 sonra kimlik oku
        let dizi_ok = fareye_gonder(0xF3) && fareye_gonder(200) && fareye_gonder(0xF3) && fareye_gonder(100) && fareye_gonder(0xF3) && fareye_gonder(80);
        let mut kimlik = 0u8;
        if dizi_ok && fareye_gonder(0xF2) {
            kimlik = veri_oku().unwrap_or(0);
        }
        KIMLIK.store(kimlik, Ordering::Relaxed);
        COZUCU.lock().boyut = if kimlik == 3 { 4 } else { 3 };
        if !fareye_gonder(0xF4) {
            return false; // akışı başlat
        }
        VAR.store(true, Ordering::Relaxed);
        // PIC: IRQ12 (ikincil hat 4) maskesini aç
        let mut p = PICLER.lock();
        let m = unsafe { p.read_masks() };
        unsafe { p.write_masks(m[0] & !0b100, m[1] & !(1 << 4)) };
        true
    })
}

pub extern "x86-interrupt" fn isleyici(_c: InterruptStackFrame) {
    let d = durum();
    if d & 1 != 0 && d & 0x20 != 0 {
        let b = unsafe { Port::<u8>::new(0x60).read() };
        paket_ekle(b);
    }
    unsafe { PICLER.lock().notify_end_of_interrupt(FARE_VEKTOR) };
}

fn paket_ekle(b: u8) {
    let mut c = COZUCU.lock();
    if c.n == 0 && b & 0x08 == 0 {
        return; // eşzamanlama kaybı: ilk baytın 3. biti hep 1'dir
    }
    let n = c.n;
    c.bayt[n] = b;
    c.n += 1;
    if c.n < c.boyut {
        return;
    }
    c.n = 0;
    let p = c.bayt;
    if p[0] & 0xC0 != 0 {
        return; // taşma: paketi at
    }
    let dx = p[1] as i32 - if p[0] & 0x10 != 0 { 256 } else { 0 };
    let dy = p[2] as i32 - if p[0] & 0x20 != 0 { 256 } else { 0 };
    let tekerlek = if c.boyut == 4 {
        let z = (p[3] & 0x0F) as i32;
        if z >= 8 { z - 16 } else { z }
    } else {
        0
    };
    let olay = Olay { dx, dy: -dy, tekerlek, dugme: p[0] & 7 };
    let mut h = HALKA.lock();
    let sonraki = (h.son + 1) % 128;
    if sonraki != h.bas {
        let s = h.son;
        h.veri[s] = olay;
        h.son = sonraki;
    }
}

/// Başka bir kaynaktan (USB fare) gelen olayı halkaya ekler.
pub fn olay_ekle(olay: Olay) {
    interrupts::without_interrupts(|| {
        let mut h = HALKA.lock();
        let sonraki = (h.son + 1) % 128;
        if sonraki != h.bas {
            let s = h.son;
            h.veri[s] = olay;
            h.son = sonraki;
        }
    });
}

pub fn olay_oku() -> Option<Olay> {
    interrupts::without_interrupts(|| {
        let mut h = HALKA.lock();
        if h.bas == h.son {
            return None;
        }
        let o = h.veri[h.bas];
        h.bas = (h.bas + 1) % 128;
        Some(o)
    })
}
