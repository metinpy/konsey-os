//! COM1 seri port çıktısı (hata ayıklama günlüğü). QEMU'da `-serial` ile okunur.
use core::arch::asm;
use core::fmt;

const COM1: u16 = 0x3F8;

unsafe fn outb(port: u16, deger: u8) {
    asm!("out dx, al", in("dx") port, in("al") deger, options(nomem, nostack, preserves_flags));
}

unsafe fn inb(port: u16) -> u8 {
    let deger: u8;
    asm!("in al, dx", in("dx") port, out("al") deger, options(nomem, nostack, preserves_flags));
    deger
}

/// 38400 baud, 8 bit, eşlik yok, 1 durma biti; FIFO açık.
pub fn baslat() {
    unsafe {
        outb(COM1 + 1, 0x00); // kesmeleri kapat
        outb(COM1 + 3, 0x80); // bölücü erişimi
        outb(COM1, 0x03); // bölücü düşük bayt (38400)
        outb(COM1 + 1, 0x00); // bölücü yüksek bayt
        outb(COM1 + 3, 0x03); // 8N1
        outb(COM1 + 2, 0xC7); // FIFO
        outb(COM1 + 4, 0x0B); // RTS/DSR
    }
}

fn gonderebilir() -> bool {
    unsafe { inb(COM1 + 5) & 0x20 != 0 }
}

pub fn bayt_yaz(b: u8) {
    #[cfg(feature = "rapor")]
    crate::rapor::bayt(b);
    while !gonderebilir() {}
    unsafe { outb(COM1, b) }
}

pub struct Seri;

impl fmt::Write for Seri {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            if b == b'\n' {
                bayt_yaz(b'\r');
            }
            bayt_yaz(b);
        }
        Ok(())
    }
}
