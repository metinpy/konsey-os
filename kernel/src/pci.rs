//! PCI yapılandırma alanı taraması (klasik 0xCF8/0xCFC mekanizması).
use alloc::vec::Vec;
use x86_64::instructions::port::Port;

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)] // sınıf alanları sonraki sürücüler için tutuluyor
pub struct Aygit {
    pub yol: u8,
    pub aygit: u8,
    pub islev: u8,
    pub satici: u16,
    pub urun: u16,
    pub sinif: u8,
    pub alt_sinif: u8,
    pub arayuz: u8,
}

fn adres(y: u8, a: u8, i: u8, ofs: u8) -> u32 {
    0x8000_0000 | (y as u32) << 16 | (a as u32) << 11 | (i as u32) << 8 | (ofs as u32 & 0xFC)
}

pub fn oku32(y: u8, a: u8, i: u8, ofs: u8) -> u32 {
    unsafe {
        Port::<u32>::new(0xCF8).write(adres(y, a, i, ofs));
        Port::<u32>::new(0xCFC).read()
    }
}

pub fn yaz32(y: u8, a: u8, i: u8, ofs: u8, deger: u32) {
    unsafe {
        Port::<u32>::new(0xCF8).write(adres(y, a, i, ofs));
        Port::<u32>::new(0xCFC).write(deger);
    }
}

pub fn tara() -> Vec<Aygit> {
    let mut sonuc = Vec::new();
    for yol in 0..=255u8 {
        for aygit in 0..32u8 {
            let ilk = oku32(yol, aygit, 0, 0);
            if ilk & 0xFFFF == 0xFFFF {
                continue;
            }
            let baslik_turu = (oku32(yol, aygit, 0, 0x0C) >> 16) as u8;
            let islev_sayisi = if baslik_turu & 0x80 != 0 { 8 } else { 1 };
            for islev in 0..islev_sayisi {
                let v = oku32(yol, aygit, islev, 0);
                if v & 0xFFFF == 0xFFFF {
                    continue;
                }
                let sinif = oku32(yol, aygit, islev, 0x08);
                sonuc.push(Aygit {
                    yol,
                    aygit,
                    islev,
                    satici: (v & 0xFFFF) as u16,
                    urun: (v >> 16) as u16,
                    sinif: (sinif >> 24) as u8,
                    alt_sinif: (sinif >> 16) as u8,
                    arayuz: (sinif >> 8) as u8,
                });
            }
        }
    }
    sonuc
}

/// BAR değerini döndürür (n = 0..5).
pub fn bar(a: &Aygit, n: u8) -> u32 {
    oku32(a.yol, a.aygit, a.islev, 0x10 + 4 * n)
}

/// Komut kaydına bit ekler (1: G/Ç erişimi, 2: bellek erişimi, 4: veri yolu ana denetimi / DMA).
pub fn komut_ekle(a: &Aygit, bitler: u16) {
    let eski = oku32(a.yol, a.aygit, a.islev, 0x04);
    // Üst 16 bit durum kaydıdır (yazılan 1'ler temizler): yalnızca komut kısmını yaz.
    yaz32(a.yol, a.aygit, a.islev, 0x04, (eski & 0xFFFF) | bitler as u32);
}
