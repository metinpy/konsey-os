//! Güç yönetimi: ACPI ile kapatma (S5) ve yeniden başlatma, ÖNCESİNDE bilinen gizli verilerin silinmesi.
//!
//! SİLİNENLER (en iyi çaba): çekirdek yığınının TAMAMI (Tor anahtarları, uzlaşı, sayfa metinleri, TLS durumu), rastgelelik
//! üretecinin anahtarı, tuş tamponu, ekran metin ızgarası + geçmişi + çerçeve tamponu, açılış günlüğü.
//! SİLİNMEYENLER (dürüst): çekirdek imajı/kodu, çekirdek yığını (stack), sayfa tabloları, aygıt DMA tamponları (şifreli ağ
//! trafiği), çalışan kodun kendisi, firmware'in ayırdığı bölgeler. Gerçek bir "soğuk önyükleme saldırısı" koruması için
//! bu yetmez; yalnızca bilinen sırların RAM'de kalmasını engeller.
//!
//! Kapatma: FADT'tan PM1a_CNT, DSDT'den \_S5 tür değerleri okunur (ACPI AML'nin yalnızca bu sabit kalıbı çözülür).
//! QEMU'da sınandı; GERÇEK DONANIMDA DENENMEDİ (üretici yazılımı farklı davranabilir). Başarısız olursa güç düğmesi gerekir.
use core::sync::atomic::{AtomicU64, Ordering};
use x86_64::instructions::port::Port;

static OFSET: AtomicU64 = AtomicU64::new(0);
static RSDP: AtomicU64 = AtomicU64::new(0);

pub fn baslat(ofset: u64, rsdp: Option<u64>) {
    OFSET.store(ofset, Ordering::SeqCst);
    RSDP.store(rsdp.unwrap_or(0), Ordering::SeqCst);
}

unsafe fn oku<T: Copy>(fiziksel: u64) -> T {
    ((OFSET.load(Ordering::SeqCst) + fiziksel) as *const T).read_unaligned()
}

/// RSDT/XSDT içinde imzaya göre tablo bulur; fiziksel adres döner.
fn tablo_bul(imza: &[u8; 4]) -> Option<u64> {
    let rsdp = RSDP.load(Ordering::SeqCst);
    if rsdp == 0 {
        return None;
    }
    unsafe {
        let sig: [u8; 8] = oku(rsdp);
        if &sig != b"RSD PTR " {
            return None;
        }
        let surum: u8 = oku(rsdp + 15);
        let (kok, boy) = if surum >= 2 { (oku::<u64>(rsdp + 24), 8u64) } else { (oku::<u32>(rsdp + 16) as u64, 4u64) };
        let uz: u32 = oku(kok + 4);
        if !(36..=65_536).contains(&uz) {
            return None;
        }
        for i in 0..(uz as u64 - 36) / boy {
            let adr = if boy == 8 { oku::<u64>(kok + 36 + i * 8) } else { oku::<u32>(kok + 36 + i * 4) as u64 };
            let s: [u8; 4] = oku(adr);
            if &s == imza {
                return Some(adr);
            }
        }
    }
    None
}

/// DSDT içindeki \_S5 nesnesinden SLP_TYPa (ve b) değerlerini okur.
fn s5_turleri(dsdt: u64) -> Option<(u8, u8)> {
    unsafe {
        let uz: u32 = oku(dsdt + 4);
        if !(36..=4 * 1024 * 1024).contains(&uz) {
            return None;
        }
        let uz = uz as u64;
        let mut i = 36u64;
        while i + 8 < uz {
            let b: [u8; 4] = oku(dsdt + i);
            if &b == b"_S5_" {
                let onceki: u8 = oku(dsdt + i - 1);
                let onceki2: u8 = oku(dsdt + i.saturating_sub(2));
                // NameOp (0x08), isteğe bağlı kök öneki (\) ile
                if onceki == 0x08 || (onceki == b'\\' && onceki2 == 0x08) {
                    let mut p = i + 4;
                    let paket: u8 = oku(dsdt + p);
                    if paket == 0x12 {
                        p += 1;
                        let uzunluk_ilk: u8 = oku(dsdt + p);
                        p += 1 + (uzunluk_ilk >> 6) as u64; // PkgLength: önde gelen bayt + devam baytları
                        p += 1; // eleman sayısı
                        let oku_deger = |p: &mut u64| -> u8 {
                            let v: u8 = oku(dsdt + *p);
                            if v == 0x0A {
                                *p += 1;
                                let d: u8 = oku(dsdt + *p);
                                *p += 1;
                                d
                            } else {
                                *p += 1;
                                v
                            }
                        };
                        let a = oku_deger(&mut p);
                        let bb = oku_deger(&mut p);
                        return Some((a, bb));
                    }
                }
            }
            i += 1;
        }
    }
    None
}

/// ACPI ile S5'e (kapalı) geçmeyi dener. Başarılı olursa geri DÖNMEZ; döndüyse başarısız olmuştur.
fn acpi_kapat() {
    let Some(fadt) = tablo_bul(b"FACP") else { return };
    unsafe {
        let dsdt32: u32 = oku(fadt + 40);
        let fadt_uz: u32 = oku(fadt + 4);
        let dsdt = if fadt_uz >= 148 {
            let x: u64 = oku(fadt + 140);
            if x != 0 { x } else { dsdt32 as u64 }
        } else {
            dsdt32 as u64
        };
        let smi: u32 = oku(fadt + 48);
        let acpi_etkin: u8 = oku(fadt + 52);
        let pm1a: u32 = oku(fadt + 64);
        let pm1b: u32 = oku(fadt + 68);
        let Some((tur_a, tur_b)) = s5_turleri(dsdt) else { return };
        if pm1a == 0 {
            return;
        }
        let mut cnt_a: Port<u16> = Port::new(pm1a as u16);
        // ACPI kipi kapalıysa aç (SCI_EN = bit 0)
        if cnt_a.read() & 1 == 0 && smi != 0 && acpi_etkin != 0 {
            Port::<u8>::new(smi as u16).write(acpi_etkin);
            for _ in 0..3_000_000 {
                if cnt_a.read() & 1 != 0 {
                    break;
                }
                core::hint::spin_loop();
            }
        }
        // SLP_EN (bit 13) | SLP_TYP (bit 10..12)
        let mevcut_a = cnt_a.read();
        cnt_a.write((mevcut_a & 0xC3FF) | ((tur_a as u16) << 10) | (1 << 13));
        if pm1b != 0 {
            let mut cnt_b: Port<u16> = Port::new(pm1b as u16);
            let mevcut_b = cnt_b.read();
            cnt_b.write((mevcut_b & 0xC3FF) | ((tur_b as u16) << 10) | (1 << 13));
        }
    }
}

/// Sıfırlama: 8042, sonra ACPI sıfırlama yazmacı, sonra üçlü hata.
fn sifirla() {
    unsafe {
        let mut durum = Port::<u8>::new(0x64);
        for _ in 0..100_000 {
            if durum.read() & 0x02 == 0 {
                break;
            }
        }
        durum.write(0xFE);
        for _ in 0..3_000_000 {
            core::hint::spin_loop();
        }
        if let Some(fadt) = tablo_bul(b"FACP") {
            let bayrak: u32 = oku(fadt + 112);
            if bayrak & (1 << 10) != 0 {
                let uzay: u8 = oku(fadt + 116);
                let adres: u64 = oku(fadt + 120);
                let deger: u8 = oku(fadt + 128);
                if uzay == 1 {
                    Port::<u8>::new(adres as u16).write(deger);
                    for _ in 0..3_000_000 {
                        core::hint::spin_loop();
                    }
                }
            }
        }
        // son çare: boş IDT yükleyip istisna oluştur (üçlü hata = sıfırlama)
        let bos = x86_64::structures::DescriptorTablePointer { limit: 0, base: x86_64::VirtAddr::zero() };
        x86_64::instructions::tables::lidt(&bos);
        core::arch::asm!("int3");
    }
}

/// Bilinen gizli verileri siler. SONRASINDA yığın KULLANILAMAZ.
fn gizli_verileri_sil() {
    x86_64::instructions::interrupts::disable();
    crate::usb::durdur();
    crate::ses::sifirla();
    crate::rng::gizli_sil();
    crate::kesme::tus_tamponunu_sil();
    {
        let mut a = crate::ACILIS.lock();
        for b in a.veri.iter_mut() {
            unsafe { core::ptr::write_volatile(b, 0) };
        }
        a.uzunluk = 0;
    }
    if let Some(e) = crate::ekran::EKRAN.lock().as_mut() {
        e.gizli_sil();
    }
    // mesaj yığın silinmeden ÖNCE yazılır (ekran çizimi yığın kullanmaz; çerçeve tamponu yığında değildir)
    crate::yazdirln!("\x01Bilinen gizli veriler silindi (yığın, anahtarlar, ekran, tuş tamponu).\x02");
    crate::yazdirln!("Cihaz kapanıyor/yeniden başlıyor. Kapanmazsa güç düğmesini basılı tutun.");
    crate::bellek::yigin_sil();
}

/// Verileri siler ve kapatır. Geri dönmez.
pub fn kapat() -> ! {
    gizli_verileri_sil();
    acpi_kapat();
    // ACPI başarısız: ekran karartıldı, yığın silindi; güç düğmesi gerekir
    loop {
        x86_64::instructions::hlt();
    }
}

/// Verileri siler ve yeniden başlatır. Geri dönmez.
pub fn yeniden_baslat() -> ! {
    gizli_verileri_sil();
    sifirla();
    loop {
        x86_64::instructions::hlt();
    }
}
