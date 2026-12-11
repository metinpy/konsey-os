//! Kötü niyetli kullanıcı programı: çekirdeğin izolasyonunu denemek için yasak şeyler yapar.
//! `arguman` hangi saldırının deneneceğini seçer. Hepsinde çekirdek ayakta kalmalı.
#![no_std]
#![no_main]

use core::arch::asm;
use core::ptr::{read_volatile, write_volatile};
use kullanici::{cagri, cikis, hex_yaz, yaz};

#[no_mangle]
pub extern "C" fn _start(arguman: u64) -> ! {
    match arguman {
        1 => {
            yaz("  [kotu] çekirdek yığınını (heap) okumaya çalışıyorum...\n");
            let v = unsafe { read_volatile(0x4444_4444_0000 as *const u8) };
            yaz("  [kotu] OKUDUM (izolasyon bozuk!) = ");
            hex_yaz(v as u64);
        }
        2 => {
            yaz("  [kotu] çekirdek kodunu okumaya çalışıyorum...\n");
            let v = unsafe { read_volatile(0x80_0000_0000 as *const u8) };
            yaz("  [kotu] OKUDUM (izolasyon bozuk!) = ");
            hex_yaz(v as u64);
        }
        3 => {
            yaz("  [kotu] ayrıcalıklı komut (hlt) deniyorum...\n");
            unsafe { asm!("hlt") };
            yaz("  [kotu] hlt ÇALIŞTI (izolasyon bozuk!)\n");
        }
        4 => {
            yaz("  [kotu] doğrudan G/Ç portu okumayı deniyorum...\n");
            let v: u8;
            unsafe { asm!("in al, dx", out("al") v, in("dx") 0x64u16) };
            yaz("  [kotu] PORT OKUDUM (izolasyon bozuk!) = ");
            hex_yaz(v as u64);
        }
        5 => {
            yaz("  [kotu] kendi kod sayfama yazmayı deniyorum (W^X)...\n");
            unsafe { write_volatile(_start as usize as *mut u8, 0x90) };
            yaz("  [kotu] KOD SAYFASINA YAZDIM (W^X bozuk!)\n");
        }
        6 => {
            yaz("  [kotu] sistem çağrısına çekirdek adresi veriyorum...\n");
            let r = cagri(1, 0xFFFF_8000_0000_0000, 64, 0); // yaz(çekirdek işaretçisi, 64)
            yaz("  [kotu] çağrı sonucu = ");
            hex_yaz(r);
            yaz(" (u64::MAX bekleniyor: reddedildi)\n");
            let r2 = cagri(1, 0xFFFF_FFFF_9000_0000, 16, 0); // kullanıcı alanında ama eşlenmemiş
            yaz("  [kotu] eşlenmemiş adres sonucu = ");
            hex_yaz(r2);
            yaz("\n");
        }
        7 => {
            yaz("  [kotu] sıfıra bölme (gerçek CPU istisnası) deniyorum...\n");
            // Rust'ın kendi sıfıra bölme kontrolünü atlayıp doğrudan `div` komutunu çalıştırır.
            unsafe { asm!("xor edx, edx", "mov rax, 1", "xor ecx, ecx", "div rcx", out("rax") _, out("rdx") _, out("rcx") _) };
            yaz("  [kotu] BÖLME TAMAMLANDI (olmamalıydı!)\n");
        }
        _ => {}
    }
    cikis(0)
}
