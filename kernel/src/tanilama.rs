//! Donanım tanılama modu (`--features tanilama`): gerçek donanımda çekirdeğin ne bulduğunu ve hangi yolların
//! çalıştığını ekrana yazar, sonra durur. Amaç: sürücü yazmadan önce gerçeği görmek (zamanlayıcı kesmesi
//! nereden geliyor, ağ kartı hangi veri yolunda, ACPI/MCFG/HPET var mı...). Hiçbir şeyi ağa göndermez,
//! hiçbir diske yazmaz. Önce rapor basılır, riskli (kesme) testler EN SON yapılır: biri takılsa bile rapor ekranda kalır.
use crate::{apic, kesme, pci};
use alloc::string::String;
use alloc::vec::Vec;
use bootloader_api::info::{MemoryRegionKind, MemoryRegions};
use core::arch::x86_64::{__cpuid, __cpuid_count, _rdtsc};
use core::sync::atomic::Ordering;
use x86_64::instructions::port::Port;
use x86_64::structures::paging::{FrameAllocator, Mapper, Size4KiB};
use x86_64::VirtAddr;

use core::sync::atomic::AtomicU64;
use spin::Mutex;

static SAYFA: Mutex<String> = Mutex::new(String::new());
static SAYFALAR: Mutex<Vec<String>> = Mutex::new(Vec::new());
static TSC_HZ: AtomicU64 = AtomicU64::new(2_000_000_000);

macro_rules! rp {
    ($($a:tt)*) => {{ use core::fmt::Write; let _ = write!(SAYFA.lock(), $($a)*); }};
}
macro_rules! rpn {
    () => {{ SAYFA.lock().push('\n'); }};
    ($($a:tt)*) => {{ use core::fmt::Write; let _ = writeln!(SAYFA.lock(), $($a)*); }};
}

fn satir_siniri() -> usize {
    crate::ekran::EKRAN.lock().as_ref().map(|e| e.satir_sayisi()).unwrap_or(40).saturating_sub(4).max(10)
}

fn ekrana_bas(s: &str, no: usize, toplam: Option<usize>) {
    if let Some(e) = crate::ekran::EKRAN.lock().as_mut() {
        e.sil();
    }
    match toplam {
        Some(t) => crate::yazdirln!("KonseyOS DONANIM TANILAMA - sayfa {}/{} (otomatik döner)", no, t),
        None => crate::yazdirln!("KonseyOS DONANIM TANILAMA - sayfa {}", no),
    }
    crate::yazdir!("{}", s);
}

/// Birikmiş sayfayı ekrana basar ve fotoğraf çekilebilsin diye bekler.
fn sayfa_bitir() {
    let s = core::mem::take(&mut *SAYFA.lock());
    if s.trim().is_empty() {
        return;
    }
    let no = SAYFALAR.lock().len() + 1;
    ekrana_bas(&s, no, None);
    SAYFALAR.lock().push(s);
    bekle_tsc(TSC_HZ.load(Ordering::Relaxed), 9_000);
}

/// Sayfa dolmak üzereyse bitirir (uzun listeler için).
fn satir_kontrol() {
    let satir = SAYFA.lock().matches('\n').count();
    if satir >= satir_siniri() {
        sayfa_bitir();
    }
}

fn bayt_yazi(b: &[u8]) -> String {
    b.iter().filter(|&&c| c >= 0x20 && c < 0x7F).map(|&c| c as char).collect()
}

// ---------------------------------------------------------------- CPU

fn cpu() -> (u32, Option<u64>) {
    let l0 = __cpuid(0);
    let mut satici = [0u8; 12];
    satici[0..4].copy_from_slice(&l0.ebx.to_le_bytes());
    satici[4..8].copy_from_slice(&l0.edx.to_le_bytes());
    satici[8..12].copy_from_slice(&l0.ecx.to_le_bytes());
    let en_yuksek = l0.eax;
    let mut marka = Vec::new();
    if __cpuid(0x8000_0000).eax >= 0x8000_0004 {
        for i in 0..3u32 {
            let r = __cpuid(0x8000_0002 + i);
            for v in [r.eax, r.ebx, r.ecx, r.edx] {
                marka.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    let l1 = __cpuid(1);
    let aile = (l1.eax >> 8) & 0xF;
    let model = ((l1.eax >> 4) & 0xF) | (((l1.eax >> 16) & 0xF) << 4);
    rpn!("İşlemci: {} ({})", bayt_yazi(&marka).trim(), bayt_yazi(&satici));
    rpn!("  aile {} model {} adım {}; en yüksek CPUID yaprağı {:#x}", aile, model, l1.eax & 0xF, en_yuksek);
    let l7 = if en_yuksek >= 7 { __cpuid_count(7, 0) } else { __cpuid(0) };
    let genis = __cpuid(0x8000_0001);
    let guc = if __cpuid(0x8000_0000).eax >= 0x8000_0007 { __cpuid(0x8000_0007).edx } else { 0 };
    rpn!(
        "  RDRAND={} RDSEED={} x2APIC={} NX={} SMEP={} SMAP={} 1GiB-sayfa={} değişmez-TSC={} hipervizör={}",
        l1.ecx >> 30 & 1,
        l7.ebx >> 18 & 1,
        l1.ecx >> 21 & 1,
        genis.edx >> 20 & 1,
        l7.ebx >> 7 & 1,
        l7.ebx >> 20 & 1,
        genis.edx >> 26 & 1,
        guc >> 8 & 1,
        l1.ecx >> 31 & 1
    );
    let mut tsc_hz = None;
    if en_yuksek >= 0x15 {
        let r = __cpuid_count(0x15, 0);
        rpn!("  CPUID 0x15 (TSC/kristal): payda {} pay {} kristal {} Hz", r.eax, r.ebx, r.ecx);
        if r.eax != 0 && r.ebx != 0 && r.ecx != 0 {
            tsc_hz = Some(r.ecx as u64 * r.ebx as u64 / r.eax as u64);
        }
    }
    if en_yuksek >= 0x16 {
        let r = __cpuid(0x16);
        rpn!("  CPUID 0x16: taban {} MHz, en yüksek {} MHz, yol {} MHz", r.eax & 0xFFFF, r.ebx & 0xFFFF, r.ecx & 0xFFFF);
    }
    (l1.ecx >> 21 & 1, tsc_hz)
}

// ---------------------------------------------------------------- zamanlayıcılar

/// PIT kanal 2'yi kapı denetimiyle yoklayarak TSC frekansını ölçer (kesme gerektirmez).
fn tsc_pit_olc() -> Option<u64> {
    unsafe {
        let mut p61: Port<u8> = Port::new(0x61);
        let mut p43: Port<u8> = Port::new(0x43);
        let mut p42: Port<u8> = Port::new(0x42);
        let eski = p61.read();
        p61.write((eski & 0xFD) | 0x01);
        p43.write(0xB0);
        let sayim: u16 = 59_659; // ~50 ms
        p42.write(sayim as u8);
        p42.write((sayim >> 8) as u8);
        let t0 = _rdtsc();
        let mut n = 0u64;
        while p61.read() & 0x20 == 0 {
            n += 1;
            if n > 200_000_000 {
                p61.write(eski);
                return None;
            }
        }
        let t1 = _rdtsc();
        p61.write(eski);
        Some((t1 - t0) * 1_193_182 / sayim as u64)
    }
}

/// PIT kanal 0 sayacı gerçekten ilerliyor mu?
fn pit_ilerliyor() -> bool {
    unsafe {
        let mut p43: Port<u8> = Port::new(0x43);
        let mut p40: Port<u8> = Port::new(0x40);
        let mut oku = || {
            p43.write(0x00);
            let lo = p40.read() as u16;
            let hi = p40.read() as u16;
            hi << 8 | lo
        };
        let a = oku();
        for _ in 0..2000 {
            core::hint::spin_loop();
        }
        let b = oku();
        a != b
    }
}

fn bekle_tsc(hz: u64, ms: u64) {
    let hedef = unsafe { _rdtsc() } + hz / 1000 * ms;
    while unsafe { _rdtsc() } < hedef {
        core::hint::spin_loop();
    }
}

// ---------------------------------------------------------------- ACPI

unsafe fn fiz_oku<T: Copy>(ofset: u64, fiziksel: u64) -> T {
    ((ofset + fiziksel) as *const T).read_unaligned()
}

fn acpi(ofset: u64, rsdp: Option<u64>) {
    let Some(rsdp) = rsdp else {
        rpn!("ACPI: RSDP adresi önyükleyiciden gelmedi");
        return;
    };
    let imza: [u8; 8] = unsafe { fiz_oku(ofset, rsdp) };
    let surum: u8 = unsafe { fiz_oku(ofset, rsdp + 15) };
    rpn!("ACPI: RSDP @{:#x} imza '{}' sürüm {}", rsdp, bayt_yazi(&imza), surum);
    if &imza != b"RSD PTR " {
        rpn!("  RSDP imzası geçersiz, ACPI okunmuyor");
        return;
    }
    let (kok, girdi_boyu) = if surum >= 2 {
        (unsafe { fiz_oku::<u64>(ofset, rsdp + 24) }, 8u64)
    } else {
        (unsafe { fiz_oku::<u32>(ofset, rsdp + 16) } as u64, 4u64)
    };
    let kok_uzun: u32 = unsafe { fiz_oku(ofset, kok + 4) };
    let kok_imza: [u8; 4] = unsafe { fiz_oku(ofset, kok) };
    rpn!("  {} @{:#x} uzunluk {}", bayt_yazi(&kok_imza), kok, kok_uzun);
    if kok_uzun < 36 || kok_uzun > 65_536 {
        rpn!("  kök tablo uzunluğu geçersiz");
        return;
    }
    let n = (kok_uzun as u64 - 36) / girdi_boyu;
    let mut imzalar = String::new();
    let mut tablolar: Vec<([u8; 4], u64)> = Vec::new();
    for i in 0..n {
        let adr = if girdi_boyu == 8 {
            unsafe { fiz_oku::<u64>(ofset, kok + 36 + i * 8) }
        } else {
            unsafe { fiz_oku::<u32>(ofset, kok + 36 + i * 4) as u64 }
        };
        let s: [u8; 4] = unsafe { fiz_oku(ofset, adr) };
        imzalar.push_str(&bayt_yazi(&s));
        imzalar.push(' ');
        tablolar.push((s, adr));
    }
    rpn!("  tablolar ({}): {}", n, imzalar);
    for (s, adr) in tablolar {
        let adr = adr;
        let uz: u32 = unsafe { fiz_oku(ofset, adr + 4) };
        match &s {
            b"APIC" => {
                let lapic: u32 = unsafe { fiz_oku(ofset, adr + 36) };
                let bayrak: u32 = unsafe { fiz_oku(ofset, adr + 40) };
                let (mut islemci, mut ioapic, mut iso) = (0, 0, 0);
                let mut p = 44u64;
                rpn!("  MADT: yerel APIC adresi {:#x}, bayrak {:#x} (PC-AT uyumlu 8259={})", lapic, bayrak, bayrak & 1);
                while p + 2 <= uz as u64 {
                    let tur: u8 = unsafe { fiz_oku(ofset, adr + p) };
                    let len: u8 = unsafe { fiz_oku(ofset, adr + p + 1) };
                    if len < 2 {
                        break;
                    }
                    match tur {
                        0 => {
                            let fl: u32 = unsafe { fiz_oku(ofset, adr + p + 4) };
                            if fl & 3 != 0 {
                                islemci += 1;
                            }
                        }
                        1 => {
                            let id: u8 = unsafe { fiz_oku(ofset, adr + p + 2) };
                            let a: u32 = unsafe { fiz_oku(ofset, adr + p + 4) };
                            let g: u32 = unsafe { fiz_oku(ofset, adr + p + 8) };
                            rpn!("    IOAPIC kimlik {} adres {:#x} GSI tabanı {}", id, a, g);
                            ioapic += 1;
                        }
                        2 => {
                            let kaynak: u8 = unsafe { fiz_oku(ofset, adr + p + 3) };
                            let gsi: u32 = unsafe { fiz_oku(ofset, adr + p + 4) };
                            let fl: u16 = unsafe { fiz_oku(ofset, adr + p + 8) };
                            rpn!("    kesme geçersiz kılma: IRQ{} -> GSI {} (bayrak {:#x})", kaynak, gsi, fl);
                            iso += 1;
                        }
                        _ => {}
                    }
                    p += len as u64;
                }
                rpn!("    etkin işlemci {} IOAPIC {} geçersiz kılma {}", islemci, ioapic, iso);
            }
            b"FACP" => {
                let pm1a: u32 = unsafe { fiz_oku(ofset, adr + 64) };
                let pm_tmr: u32 = unsafe { fiz_oku(ofset, adr + 76) };
                let smi: u32 = unsafe { fiz_oku(ofset, adr + 48) };
                rpn!("  FADT: PM1a_CNT {:#x} PM_TMR {:#x} SMI_CMD {:#x}", pm1a, pm_tmr, smi);
            }
            b"HPET" => {
                let a: u64 = unsafe { fiz_oku(ofset, adr + 44) };
                rpn!("  HPET: adres {:#x}", a);
            }
            b"MCFG" => {
                let mut p = 44u64;
                while p + 16 <= uz as u64 {
                    let taban: u64 = unsafe { fiz_oku(ofset, adr + p) };
                    let bas: u8 = unsafe { fiz_oku(ofset, adr + p + 10) };
                    let son: u8 = unsafe { fiz_oku(ofset, adr + p + 11) };
                    rpn!("  MCFG (PCIe yapılandırma bellek eşlemesi): taban {:#x} yol {}..{}", taban, bas, son);
                    p += 16;
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- PCI

pub fn sinif_adi(s: u8, a: u8, arayuz: u8) -> &'static str {
    match (s, a) {
        (0x01, 0x08) => "NVMe",
        (0x01, 0x06) => "SATA",
        (0x01, _) => "depolama",
        (0x02, 0x00) => "ETHERNET",
        (0x02, _) => "ağ (Wi-Fi/diğer)",
        (0x03, _) => "ekran/GPU",
        (0x04, 0x03) => "ses",
        (0x04, _) => "multimedya",
        (0x05, _) => "bellek denetleyicisi",
        (0x06, _) => "köprü",
        (0x07, _) => "iletişim",
        (0x08, _) => "sistem",
        (0x0C, 0x03) => match arayuz {
            0x30 => "USB xHCI",
            0x20 => "USB EHCI",
            _ => "USB",
        },
        (0x0C, 0x05) => "SMBus",
        (0x0C, _) => "seri veri yolu",
        (0x0D, _) => "kablosuz",
        (0x11, _) => "sinyal işleme",
        _ => "diğer",
    }
}

fn pci_raporu() -> (Vec<pci::Aygit>, usize) {
    let tum = pci::tara();
    let mut kopru = 0;
    rpn!("PCI aygıtları ({} adet; köprüler listelenmez):", tum.len());
    for a in &tum {
        satir_kontrol();
        if a.sinif == 0x06 {
            kopru += 1;
            continue;
        }
        let not = match (a.satici, a.urun) {
            (0x10EC, 0x8125) => "  <== RTL8125 2,5GbE: kablolu ağ sürücü hedefi",
            (0x10EC, 0x8168) | (0x10EC, 0x8136) => "  <== RTL816x GbE",
            (0x8086, 0x272B) => "  (Intel BE200 Wi-Fi 7: sürücü YOK/ayrıca ürün yazılımı gerekir)",
            (0x1AF4, 0x1000) => "  (virtio-net)",
            _ => "",
        };
        rpn!(
            "  {:02x}:{:02x}.{} {:04x}:{:04x} {:02x}{:02x}{:02x} {}{}",
            a.yol, a.aygit, a.islev, a.satici, a.urun, a.sinif, a.alt_sinif, a.arayuz,
            sinif_adi(a.sinif, a.alt_sinif, a.arayuz), not
        );
    }
    (tum, kopru)
}

fn nic_ayrinti(tum: &[pci::Aygit]) {
    for a in tum.iter().filter(|a| a.sinif == 0x02) {
        rp!("  ağ {:02x}:{:02x}.{} BAR:", a.yol, a.aygit, a.islev);
        let mut n = 0;
        while n < 6 {
            let b = pci::bar(a, n);
            let bellek64 = b & 1 == 0 && (b >> 1) & 3 == 2;
            if bellek64 && n < 5 {
                let yuksek = pci::bar(a, n + 1);
                rp!(" [{}]={:#x}{:08x}", n, yuksek, b & !0xF);
                n += 2;
            } else {
                if b != 0 {
                    rp!(" [{}]={:#x}", n, b);
                }
                n += 1;
            }
        }
        let komut = pci::oku32(a.yol, a.aygit, a.islev, 0x04) & 0xFFFF;
        let kesme_kaydi = pci::oku32(a.yol, a.aygit, a.islev, 0x3C);
        rpn!(" komut={:#06x} kesme hattı/pin={:#06x}", komut, kesme_kaydi & 0xFFFF);
    }
}

// ---------------------------------------------------------------- ana akış

fn tik_testi(tsc_hz: u64, ms: u64) -> u64 {
    let once = kesme::TIKLAR.load(Ordering::Relaxed);
    bekle_tsc(tsc_hz, ms);
    kesme::TIKLAR.load(Ordering::Relaxed) - once
}

pub fn calistir(
    ofset: VirtAddr,
    rsdp: Option<u64>,
    bolgeler: &MemoryRegions,
    esleyici: &mut impl Mapper<Size4KiB>,
    ayirici: &mut impl FrameAllocator<Size4KiB>,
) -> ! {
    rpn!("(sürücü yok; ağa/diske hiçbir şey yazılmıyor)");
    let ekran = crate::ekran::EKRAN.lock().as_ref().map(|e| (e.ozet(), e.satir_sayisi()));
    if let Some(((g, y, adim, bpp, bicim, olcek), satirlar)) = ekran {
        rpn!("Ekran: {}x{} adım {} piksel, {} bayt/piksel, biçim {}, yazı ölçeği {}x, ~{} satır", g, y, adim, bpp, bicim, olcek, satirlar);
    }
    let kullanilabilir: u64 = bolgeler.iter().filter(|b| b.kind == MemoryRegionKind::Usable).map(|b| b.end - b.start).sum();
    let en_yuksek = bolgeler.iter().map(|b| b.end).max().unwrap_or(0);
    rpn!("Bellek: {} MiB kullanılabilir, {} bölge, en yüksek fiziksel adres {:#x}", kullanilabilir >> 20, bolgeler.len(), en_yuksek);

    let (x2apic, cpuid_tsc) = cpu();
    let olculen = tsc_pit_olc();
    match (olculen, cpuid_tsc) {
        (Some(o), c) => rpn!("TSC (PIT ile ölçüldü): {} MHz{}", o / 1_000_000, c.map_or(String::new(), |c| alloc::format!("; CPUID: {} MHz", c / 1_000_000))),
        (None, _) => rpn!("TSC PIT ile ölçülemedi (PIT kanal 2 yanıt vermedi)"),
    }
    let tsc_hz = olculen.or(cpuid_tsc).unwrap_or(2_000_000_000);
    TSC_HZ.store(tsc_hz, Ordering::Relaxed);
    rpn!("PIT kanal 0 sayacı ilerliyor: {}", if pit_ilerliyor() { "evet" } else { "HAYIR" });
    let ps2: u8 = unsafe { Port::<u8>::new(0x64).read() };
    rpn!("PS/2 denetleyici durum baytı: {:#04x} ({})", ps2, if ps2 == 0xFF { "PS/2 YOK: klavye için USB sürücüsü gerekir" } else { "PS/2 var" });
    let rastgele = unsafe {
        let mut v = 0u64;
        let mut ok = false;
        for _ in 0..10 {
            if core::arch::x86_64::_rdseed64_step(&mut v) == 1 {
                ok = true;
                break;
            }
        }
        ok
    };
    rpn!("RDSEED denemesi: {}", if rastgele { "başarılı" } else { "BAŞARISIZ/yok" });

    sayfa_bitir();
    acpi(ofset.as_u64(), rsdp);
    sayfa_bitir();
    let (tum, kopru) = pci_raporu();
    rpn!("  ({} köprü atlandı)", kopru);
    nic_ayrinti(&tum);
    sayfa_bitir();

    // ---- riskli bölüm: kesme yolu testleri (rapor yukarıda ekranda kalır)
    rpn!("Kesme yolu testleri (zamanlayıcı 100 Hz bekleniyor; 250 ms'de ~25 tik):");
    kesme::kesmeleri_ac();
    let n1 = tik_testi(tsc_hz, 250);
    rpn!("  PIC/PIT yolu: {} tik{}", n1, if n1 == 0 { " -> KESME GELMİYOR" } else { "" });
    if n1 == 0 {
        match apic::sanal_kablo_ac(esleyici, ayirici) {
            Ok(d) => {
                let n2 = tik_testi(tsc_hz, 250);
                rpn!("  APIC sanal kablo köprüsü (x2apic={}): {} tik{}", d.x2apic, n2, if n2 == 0 { " -> KESME YİNE GELMİYOR (IOAPIC/APIC zamanlayıcı gerekli)" } else { "" });
            }
            Err(e) => rpn!("  APIC köprüsü kurulamadı: {}", e),
        }
    }
    let _ = x2apic;
    x86_64::instructions::interrupts::disable();
    rpn!("RAPOR SONU. Sayfalar otomatik döner; her sayfanın fotoğrafını çekin.");
    rpn!("Kapatmak için güç düğmesini basılı tutun.");
    sayfa_bitir();
    // sonsuz tekrar: kullanıcı kaçırdığı sayfayı sonraki turda çekebilir
    loop {
        let sayfalar = SAYFALAR.lock().clone();
        let n = sayfalar.len();
        for (i, s) in sayfalar.iter().enumerate() {
            ekrana_bas(s, i + 1, Some(n));
            bekle_tsc(tsc_hz, 12_000);
        }
    }
}
