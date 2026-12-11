//! İyi huylu kullanıcı programı: ekrana yazar, rastgele bayt ister, uyur, süreyi ölçer, çıkar.
#![no_std]
#![no_main]

use kullanici::{cikis, hex_yaz, rastgele, uyku_ms, yaz, zaman_ms};

#[no_mangle]
pub extern "C" fn _start(arguman: u64) -> ! {
    yaz("  [hello] Merhaba, ben ring 3'te çalışan bir kullanıcı programıyım!\n");
    yaz("  [hello] Türkçe harfler: ç ğ ı ö ş ü İ\n");
    yaz("  [hello] argüman = ");
    hex_yaz(arguman);
    yaz("\n");

    let mut r = [0u8; 8];
    if rastgele(&mut r) {
        yaz("  [hello] çekirdekten gelen rastgele sayı = ");
        hex_yaz(u64::from_le_bytes(r));
        yaz("\n");
    }

    let t0 = zaman_ms();
    uyku_ms(300);
    let gecen = zaman_ms() - t0;
    yaz("  [hello] 300 ms uyudum, ölçülen süre (ms) = ");
    hex_yaz(gecen);
    yaz("\n");
    cikis(42)
}
