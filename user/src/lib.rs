//! KonseyOS kullanıcı programları için küçük çalışma zamanı: sistem çağrısı sarmalayıcıları.
#![no_std]

use core::arch::asm;
use core::panic::PanicInfo;

const SYS_CIKIS: u64 = 0;
const SYS_YAZ: u64 = 1;
const SYS_UYKU_MS: u64 = 2;
const SYS_ZAMAN_MS: u64 = 3;
const SYS_RASTGELE: u64 = 4;

/// Ham sistem çağrısı: rax=numara, rdi/rsi/rdx=argümanlar.
pub fn cagri(no: u64, a1: u64, a2: u64, a3: u64) -> u64 {
    let sonuc: u64;
    unsafe {
        // Sistem çağrısı ABI'si: rax dönüş değeridir; rcx/r11 işlemci tarafından, rdi/rsi/rdx/r8/r9/r10 ise
        // çekirdek tarafından (bilgi sızıntısını önlemek için) SIFIRLANIR. Hepsi "bozulur" olarak bildirilir.
        asm!(
            "syscall",
            inlateout("rax") no => sonuc,
            inlateout("rdi") a1 => _,
            inlateout("rsi") a2 => _,
            inlateout("rdx") a3 => _,
            lateout("rcx") _,
            lateout("r11") _,
            lateout("r8") _,
            lateout("r9") _,
            lateout("r10") _,
            options(nostack),
        );
    }
    sonuc
}

pub fn yaz(s: &str) -> u64 {
    cagri(SYS_YAZ, s.as_ptr() as u64, s.len() as u64, 0)
}

pub fn cikis(kod: u64) -> ! {
    cagri(SYS_CIKIS, kod, 0, 0);
    loop {}
}

pub fn uyku_ms(ms: u64) {
    cagri(SYS_UYKU_MS, ms, 0, 0);
}

pub fn zaman_ms() -> u64 {
    cagri(SYS_ZAMAN_MS, 0, 0, 0)
}

pub fn rastgele(tampon: &mut [u8]) -> bool {
    cagri(SYS_RASTGELE, tampon.as_mut_ptr() as u64, tampon.len() as u64, 0) == 0
}

/// u64'ü onaltılık yazar (yığın kullanmadan).
pub fn hex_yaz(mut v: u64) {
    let mut b = [b'0'; 18];
    b[1] = b'x';
    for i in (2..18).rev() {
        b[i] = b"0123456789abcdef"[(v & 0xF) as usize];
        v >>= 4;
    }
    yaz(core::str::from_utf8(&b).unwrap());
}

#[panic_handler]
fn panik(_: &PanicInfo) -> ! {
    yaz("[kullanıcı programı paniği]\n");
    cikis(101)
}
