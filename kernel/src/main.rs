//! KonseyOS çekirdeği (Rust, sıfırdan). Aşama 1: açılış, seri günlük, ekrana Türkçe yazı, panik işleyicisi.
#![no_std]
#![no_main]

mod ekran;
mod seri;

use bootloader_api::{entry_point, info::MemoryRegionKind, BootInfo, BootloaderConfig};
use core::fmt::{self, Write};
use core::panic::PanicInfo;

pub fn _yazdir(args: fmt::Arguments) {
    let _ = seri::Seri.write_fmt(args);
    if let Some(e) = ekran::EKRAN.lock().as_mut() {
        let _ = e.write_fmt(args);
    }
}

#[macro_export]
macro_rules! yazdir {
    ($($arg:tt)*) => ($crate::_yazdir(format_args!($($arg)*)));
}

#[macro_export]
macro_rules! yazdirln {
    () => ($crate::yazdir!("\n"));
    ($($arg:tt)*) => ($crate::yazdir!("{}\n", format_args!($($arg)*)));
}

const AYAR: BootloaderConfig = {
    let mut c = BootloaderConfig::new_default();
    c.kernel_stack_size = 128 * 1024;
    c
};

entry_point!(cekirdek_ana, config = &AYAR);

fn cekirdek_ana(bilgi: &'static mut BootInfo) -> ! {
    seri::baslat();

    // Çerçeve tamponu 'static olarak alınır; bilgi.memory_regions ayrı bir alan olduğu için kullanılabilir.
    if let Some(fb) = bilgi.framebuffer.as_mut() {
        *ekran::EKRAN.lock() = Some(ekran::Ekran::yeni(fb));
    }

    yazdirln!("KonseyOS çekirdeği v0.1");
    yazdirln!("=======================");
    yazdirln!();
    yazdirln!("Merhaba dünya! Türkçe harfler: ç Ç ğ Ğ ı I i İ ö Ö ş Ş ü Ü");
    yazdirln!();

    let mut kullanilabilir: u64 = 0;
    let mut bolge_sayisi = 0;
    for b in bilgi.memory_regions.iter() {
        bolge_sayisi += 1;
        if b.kind == MemoryRegionKind::Usable {
            kullanilabilir += b.end - b.start;
        }
    }
    yazdirln!("Bellek bölgesi sayısı : {}", bolge_sayisi);
    yazdirln!("Kullanılabilir bellek : {} MiB", kullanilabilir / (1024 * 1024));

    if let Some(e) = ekran::EKRAN.lock().as_ref() {
        let (g, y) = e.boyut();
        // seri porta da yaz (ekran kilidi tutulurken _yazdir çağrılmaz)
        let _ = writeln!(seri::Seri, "Ekran çözünürlüğü     : {}x{}", g, y);
    }
    if let Some(e) = ekran::EKRAN.lock().as_mut() {
        let (g, y) = e.boyut();
        let _ = writeln!(e, "Ekran çözünürlüğü     : {}x{}", g, y);
    }

    yazdirln!();
    yazdirln!("Aşama 1 tamam: çekirdek çalışıyor.");
    yazdirln!("Sıradaki: kesmeler (IDT), zamanlayıcı, klavye, bellek yönetimi.");

    dur()
}

fn dur() -> ! {
    loop {
        unsafe { core::arch::asm!("hlt") };
    }
}

#[panic_handler]
fn panik(bilgi: &PanicInfo) -> ! {
    // Kilit başka yerde tutuluyorsa kilitlenmemek için yalnızca seriye yaz.
    let _ = writeln!(seri::Seri, "\nÇEKİRDEK PANİĞİ: {}", bilgi);
    if let Some(mut ekran) = ekran::EKRAN.try_lock() {
        if let Some(e) = ekran.as_mut() {
            let _ = writeln!(e, "\nÇEKİRDEK PANİĞİ: {}", bilgi);
        }
    }
    dur()
}
