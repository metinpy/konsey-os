//! Rastgele sayı kaynağı. Öncelik RDRAND (donanım); yoksa TSC zamanlaması karıştırılır.
//! UYARI: TSC yedeği kriptografik olarak ZAYIFTIR. Yalnızca MAC adresi ve TCP kaynak portu gibi
//! kimlik gizleme amaçlı değerler için kullanılır; anahtar üretimi için kullanılmamalıdır.
use core::arch::x86_64::{__cpuid, _rdrand64_step, _rdtsc};

pub fn rdrand_var() -> bool {
    __cpuid(1).ecx & (1 << 30) != 0
}

#[target_feature(enable = "rdrand")]
unsafe fn rdrand() -> Option<u64> {
    let mut v = 0u64;
    (_rdrand64_step(&mut v) == 1).then_some(v)
}

pub fn u64() -> u64 {
    if rdrand_var() {
        for _ in 0..10 {
            if let Some(v) = unsafe { rdrand() } {
                return v;
            }
        }
    }
    // Yedek: art arda alınan TSC değerlerinin düşük bitlerini karıştır (zayıf).
    let mut h: u64 = 0x9E37_79B9_7F4A_7C15;
    for _ in 0..64 {
        let t = unsafe { _rdtsc() };
        h = (h ^ t).wrapping_mul(0x0000_0100_0000_01B3).rotate_left(13);
    }
    h
}
