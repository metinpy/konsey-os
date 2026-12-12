//! Ses çıkışı: Intel HD Audio (PCI sınıf 04.03). Yalnızca ÇALMA; mikrofon/kayıt yolu bilerek hiç kurulmaz.
//! 48 kHz, 16 bit, iki kanal. DMA halkası: çalınan bölge hemen sıfırlanır (veri yetişmezse eski ses tekrar etmez,
//! sessizlik çıkar; çalınmış ses bellekte kalmaz).
use crate::{bellek::KareAyirici, gorev, pci};
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use spin::Mutex;
use x86_64::structures::paging::{Mapper, Page, PageTableFlags, PhysFrame, Size4KiB};
use x86_64::{PhysAddr, VirtAddr};

const MMIO_SANAL: u64 = 0x5555_0080_0000;
const MMIO_SAYFA: u64 = 4;
/// Halka boyu (bayt): 65536 kare = 1,36 saniye.
const HALKA: usize = 256 * 1024;
const HALKA_KARE: u64 = (HALKA / 4) as u64;
const BOSALMA_PAYI: u64 = 4_096;
/// Donanımın önceden okuyabileceği kabul edilen pay: bundan ilerisi hâlâ değiştirilebilir (43 ms).
const DEGISMEZ: u64 = 2_048;

/// Ses düzeyi (0..=100) ve susturma.
static DUZEY: AtomicU32 = AtomicU32::new(60);
static SUSTU: AtomicBool = AtomicBool::new(false);

/// Geçerli ses düzeyi; susturulmuşsa 0.
pub fn duzey() -> u32 {
    if SUSTU.load(Ordering::Relaxed) {
        0
    } else {
        DUZEY.load(Ordering::Relaxed)
    }
}

/// Düzeyi onluk adımlarla değiştirir (susturmayı da kaldırır). Henüz çalınmamış ses hemen yeni düzeye geçer.
pub fn duzey_degistir(fark: i32) {
    let yeni = (duzey() as i32 + fark).clamp(0, 100) as u32;
    DUZEY.store(yeni, Ordering::Relaxed);
    SUSTU.store(false, Ordering::Relaxed);
    yeniden_olcekle();
}

pub fn sustur_ac() {
    SUSTU.fetch_xor(true, Ordering::Relaxed);
    yeniden_olcekle();
}

/// Kulağa düzgün gelsin diye düzeyin karesiyle çarpılır.
fn olcekle(v: i16) -> i16 {
    let d = duzey() as i32;
    (v as i32 * d * d / 10_000) as i16
}

struct Kart {
    /// Çıkış akışı tanımlayıcısının yazmaçları.
    akis: u64,
    /// DMA halkasının çekirdek adresi.
    halka: *mut i16,
    /// Halkadaki örneklerin ölçeklenmemiş kopyası (düzey değişince ve duraklatmada kullanılır).
    ham: Vec<i16>,
    /// Başlangıçtan beri yazılan ve çalınan kare sayısı.
    yazilan: u64,
    calinan: u64,
    /// Çalınanların gerçek ses olanı: veri yetişmeyince çalınan sessizlik SAYILMAZ (video saati budur).
    gercek: u64,
    /// Halkadaki gerçek verinin başladığı konum (boşalma sonrasında ileri alınır).
    gercek_bas: u64,
    son_yer: u32,
}

unsafe impl Send for Kart {}

static KART: Mutex<Option<Kart>> = Mutex::new(None);

fn o8(a: u64) -> u8 {
    unsafe { read_volatile(a as *const u8) }
}
fn o16(a: u64) -> u16 {
    unsafe { read_volatile(a as *const u16) }
}
fn o32(a: u64) -> u32 {
    unsafe { read_volatile(a as *const u32) }
}
fn y8(a: u64, d: u8) {
    unsafe { write_volatile(a as *mut u8, d) }
}
fn y16(a: u64, d: u16) {
    unsafe { write_volatile(a as *mut u16, d) }
}
fn y32(a: u64, d: u32) {
    unsafe { write_volatile(a as *mut u32, d) }
}

/// `kosul` sağlanana dek en çok ~100 ms bekler.
fn bekle(mut kosul: impl FnMut() -> bool) -> bool {
    let bitis = gorev::simdi_ms() + 100;
    while !kosul() {
        if gorev::simdi_ms() > bitis {
            return false;
        }
        core::hint::spin_loop();
    }
    true
}

fn gecikme(ms: u64) {
    let bitis = gorev::simdi_ms() + ms + 1;
    while gorev::simdi_ms() < bitis {
        core::hint::spin_loop();
    }
}

/// Komut ve yanıt halkaları (CORB/RIRB) üzerinden codec ile konuşma.
struct Hat {
    mmio: u64,
    corb: *mut u32,
    rirb: *mut u32,
    sira: u16,
    codec: u32,
}

impl Hat {
    fn gonder(&mut self, komut: u32) -> Option<u32> {
        let m = self.mmio;
        self.sira = (self.sira + 1) & 0xFF;
        unsafe { write_volatile(self.corb.add(self.sira as usize), komut) };
        y16(m + 0x48, self.sira);
        let s = self.sira;
        if !bekle(|| o16(m + 0x58) & 0xFF == s) {
            return None;
        }
        let y = unsafe { read_volatile(self.rirb.add(2 * self.sira as usize)) };
        y8(m + 0x5D, 0x5);
        Some(y)
    }

    /// 12 bit komut + 8 bit veri.
    fn verb(&mut self, nid: u32, komut: u32, veri: u32) -> u32 {
        self.gonder(self.codec << 28 | nid << 20 | komut << 8 | veri).unwrap_or(0)
    }

    /// 4 bit komut + 16 bit veri (biçim, yükselteç).
    fn verb4(&mut self, nid: u32, komut: u32, veri: u32) {
        let _ = self.gonder(self.codec << 28 | nid << 20 | komut << 16 | veri);
    }

    fn deger(&mut self, nid: u32, ne: u32) -> u32 {
        self.verb(nid, 0xF00, ne)
    }

    /// Bağlantı listesinin `i`. düğümü (aralık kodlamasıyla).
    fn baglantilar(&mut self, nid: u32, liste: &mut [u32; 32]) -> usize {
        let boy = self.deger(nid, 0x0E);
        if boy & 0x80 != 0 {
            return 0; // uzun biçim: bu donanımda beklenmez
        }
        let (mut n, mut onceki) = (0usize, 0u32);
        for i in 0..(boy & 0x7F).min(32) {
            let d = self.verb(nid, 0xF02, i & !3);
            let g = (d >> (8 * (i & 3))) & 0xFF;
            let (deger, aralik) = (g & 0x7F, g & 0x80 != 0);
            let bas = if aralik && n > 0 { onceki + 1 } else { deger };
            for v in bas..=deger {
                if n < liste.len() {
                    liste[n] = v;
                    n += 1;
                }
            }
            onceki = deger;
        }
        n
    }
}

/// Uç noktadan bir sayısal-analog çeviriciye yol bulur ve açar. Döner: DAC düğümü.
fn yol_ac(h: &mut Hat, nid: u32, afg_cikis: u32, derinlik: u32) -> Option<u32> {
    let ozellik = h.deger(nid, 0x09);
    let tur = (ozellik >> 20) & 0xF;
    let cikis_yuk = if ozellik & 0x8 != 0 { h.deger(nid, 0x12) } else { afg_cikis };
    h.verb(nid, 0x705, 0); // güç D0
    if tur == 0 {
        // DAC 0 dB (yükseltme yok)
        if ozellik & 0x4 != 0 {
            let sifir = cikis_yuk & 0x7F;
            h.verb4(nid, 0x3, 0xB000 | sifir); // 0 dB; düzey yazılımda ayarlanır
        }
        return Some(nid);
    }
    if derinlik == 0 {
        return None;
    }
    let mut liste = [0u32; 32];
    let n = h.baglantilar(nid, &mut liste);
    for i in 0..n {
        if let Some(dac) = yol_ac(h, liste[i], afg_cikis, derinlik - 1) {
            if tur != 2 && n > 1 {
                h.verb(nid, 0x701, i as u32); // seçici / uç: bağlantı seçimi
            }
            if ozellik & 0x2 != 0 {
                // giriş yükselteci (karıştırıcı): seçilen yol 0 dB ve açık
                let a = if ozellik & 0x8 != 0 { h.deger(nid, 0x0D) } else { 0 };
                h.verb4(nid, 0x3, 0x7000 | (i as u32) << 8 | (a & 0x7F));
            }
            if ozellik & 0x4 != 0 {
                h.verb4(nid, 0x3, 0xB000 | (cikis_yuk & 0x7F));
            }
            return Some(dac);
        }
    }
    None
}

/// Codec'in hoparlör, kulaklık ve hat çıkışlarını akış 1'e bağlar. Döner: açılan çıkış sayısı.
fn codec_kur(h: &mut Hat) -> usize {
    let kok = h.deger(0, 0x04);
    let mut acilan = 0;
    for g in 0..(kok & 0xFF).min(16) {
        let afg = ((kok >> 16) & 0xFF) + g;
        if h.deger(afg, 0x05) & 0xFF != 1 {
            continue;
        }
        h.verb(afg, 0x705, 0);
        gecikme(10);
        let afg_cikis = h.deger(afg, 0x12);
        let alt = h.deger(afg, 0x04);
        for i in 0..(alt & 0xFF).min(128) {
            let nid = ((alt >> 16) & 0xFF) + i;
            let ozellik = h.deger(nid, 0x09);
            if (ozellik >> 20) & 0xF != 4 {
                continue; // uç (pin) değil
            }
            let pin = h.deger(nid, 0x0C);
            let ayar = h.verb(nid, 0xF1C, 0);
            let (baglanti, aygit) = (ayar >> 30, (ayar >> 20) & 0xF);
            if pin & 0x10 == 0 || baglanti == 1 || aygit > 2 {
                continue; // çıkış değil, bağlı değil ya da hat/hoparlör/kulaklık dışı
            }
            let Some(dac) = yol_ac(h, nid, afg_cikis, 4) else { continue };
            h.verb4(dac, 0x2, 0x0011); // 48 kHz, 16 bit, iki kanal
            h.verb(dac, 0x706, 0x10); // akış 1, kanal 0
            h.verb(nid, 0x707, if aygit == 2 { 0xC0 } else { 0x40 }); // çıkışı aç
            if pin & 0x1_0000 != 0 {
                h.verb(nid, 0x70C, 0x02); // harici yükselteç (EAPD)
            }
            acilan += 1;
        }
    }
    acilan
}

fn kur(esleyici: &mut impl Mapper<Size4KiB>, ayirici: &mut KareAyirici, ofset: VirtAddr, a: &pci::Aygit, sira: u64) -> Result<usize, &'static str> {
    let dusuk = pci::bar(a, 0);
    let fiziksel = if (dusuk >> 1) & 3 == 2 { ((pci::bar(a, 1) as u64) << 32) | (dusuk & !0xF) as u64 } else { (dusuk & !0xF) as u64 };
    if dusuk & 1 != 0 || fiziksel == 0 {
        return Err("BAR yok");
    }
    pci::komut_ekle(a, 0x2 | 0x4);
    // Intel: DMA'da önbellek gözetimini atlatan "no snoop" kapatılır
    if a.satici == 0x8086 {
        let d = pci::oku32(a.yol, a.aygit, a.islev, 0x78);
        pci::yaz32(a.yol, a.aygit, a.islev, 0x78, d & !(1 << 11));
    }
    let m = MMIO_SANAL + sira * 0x1_0000;
    let bayrak = PageTableFlags::PRESENT | PageTableFlags::WRITABLE | PageTableFlags::NO_CACHE | PageTableFlags::WRITE_THROUGH | PageTableFlags::NO_EXECUTE;
    for i in 0..MMIO_SAYFA {
        let s = Page::<Size4KiB>::containing_address(VirtAddr::new(m + i * 4096));
        let k = PhysFrame::<Size4KiB>::containing_address(PhysAddr::new(fiziksel + i * 4096));
        unsafe { esleyici.map_to(s, k, bayrak, ayirici).map_err(|_| "MMIO eşlenemedi")?.flush() };
    }
    // denetleyiciyi sıfırla
    y32(m + 0x08, o32(m + 0x08) & !1);
    if !bekle(|| o32(m + 0x08) & 1 == 0) {
        return Err("sıfırlanamadı");
    }
    gecikme(10);
    y32(m + 0x08, o32(m + 0x08) | 1);
    if !bekle(|| o32(m + 0x08) & 1 == 1) {
        return Err("sıfırlamadan çıkamadı");
    }
    gecikme(10);
    let codecler = o16(m + 0x0E);
    if codecler == 0 {
        return Err("codec yok");
    }
    let giris_akisi = ((o16(m) >> 8) & 0xF) as u64;
    if (o16(m) >> 12) & 0xF == 0 {
        return Err("çıkış akışı yok");
    }
    // tamponlar: 1 sayfa CORB, 1 sayfa RIRB, 1 sayfa BDL, sonra ses halkası (hepsi ardışık, sıfırlanmış)
    let boy = 3 * 4096 + HALKA;
    let p = ayirici.bitisik(boy / 4096).ok_or("bellek yok")?;
    let sanal = (ofset + p.as_u64()).as_mut_ptr::<u8>();
    unsafe { core::ptr::write_bytes(sanal, 0, boy) };
    let f = p.as_u64();
    if f + boy as u64 > u32::MAX as u64 && o16(m) & 1 == 0 {
        return Err("64 bit DMA desteklenmiyor");
    }
    // CORB/RIRB (256 girdi)
    y8(m + 0x4C, 0);
    y8(m + 0x5C, 0);
    y32(m + 0x40, f as u32);
    y32(m + 0x44, (f >> 32) as u32);
    y8(m + 0x4E, 0x02);
    y16(m + 0x4A, 0x8000);
    bekle(|| o16(m + 0x4A) & 0x8000 != 0);
    y16(m + 0x4A, 0);
    bekle(|| o16(m + 0x4A) & 0x8000 == 0);
    y16(m + 0x48, 0);
    y32(m + 0x50, (f + 4096) as u32);
    y32(m + 0x54, ((f + 4096) >> 32) as u32);
    y8(m + 0x5E, 0x02);
    y16(m + 0x58, 0x8000);
    y16(m + 0x5A, 0xFF);
    y8(m + 0x4C, 0x02);
    y8(m + 0x5C, 0x02);

    let mut hat = Hat { mmio: m, corb: sanal as *mut u32, rirb: unsafe { sanal.add(4096) } as *mut u32, sira: 0, codec: 0 };
    let mut cikis = 0;
    for c in 0..15 {
        if codecler & (1 << c) != 0 {
            hat.codec = c;
            cikis += codec_kur(&mut hat);
        }
    }
    y8(m + 0x4C, 0);
    y8(m + 0x5C, 0);
    if cikis == 0 {
        return Err("analog çıkış yok");
    }

    // ilk çıkış akışı: iki parçalı halka
    let akis = m + 0x80 + 0x20 * giris_akisi;
    y8(akis, 0);
    y8(akis, 1);
    bekle(|| o8(akis) & 1 != 0);
    y8(akis, 0);
    if !bekle(|| o8(akis) & 1 == 0) {
        return Err("akış sıfırlanamadı");
    }
    let bdl = unsafe { sanal.add(2 * 4096) } as *mut u32;
    let halka_f = f + 3 * 4096;
    for i in 0..2u64 {
        let adres = halka_f + i * (HALKA as u64 / 2);
        for (j, d) in [adres as u32, (adres >> 32) as u32, (HALKA / 2) as u32, 0].into_iter().enumerate() {
            unsafe { write_volatile(bdl.add(4 * i as usize + j), d) };
        }
    }
    y32(akis + 0x18, (f + 2 * 4096) as u32);
    y32(akis + 0x1C, ((f + 2 * 4096) >> 32) as u32);
    y32(akis + 0x08, HALKA as u32);
    y16(akis + 0x0C, 1);
    y16(akis + 0x12, 0x0011);
    y8(akis + 2, 0x10); // akış numarası 1
    *KART.lock() = Some(Kart { akis, halka: unsafe { sanal.add(3 * 4096) } as *mut i16, ham: alloc::vec![0i16; HALKA / 2], yazilan: 0, calinan: 0, gercek: 0, gercek_bas: 0, son_yer: 0 });
    Ok(cikis)
}

/// Ses kartlarını dener; analog çıkışı olan ilkini kurar. Döner: günlük için özet.
pub fn baslat(esleyici: &mut impl Mapper<Size4KiB>, ayirici: &mut KareAyirici, ofset: VirtAddr) -> alloc::string::String {
    use alloc::format;
    let mut ozet = alloc::string::String::from("ses kartı bulunamadı");
    for (sira, a) in pci::tara().iter().filter(|a| a.sinif == 4 && a.alt_sinif == 3).enumerate().take(4) {
        match kur(esleyici, ayirici, ofset, a, sira as u64) {
            Ok(n) => return format!("HD Audio {:04x}:{:04x}, {} çıkış", a.satici, a.urun, n),
            Err(e) => ozet = format!("HD Audio {:04x}:{:04x}: {}", a.satici, a.urun, e),
        }
    }
    ozet
}

pub fn var() -> bool {
    KART.lock().is_some()
}

impl Kart {
    /// Donanımın konumunu okur; çalınan bölgeyi sıfırlar.
    fn guncelle(&mut self) {
        let yer = o32(self.akis + 0x04) % HALKA as u32;
        let fark = (yer as usize + HALKA - self.son_yer as usize) % HALKA;
        let mut o = self.son_yer as usize;
        for _ in 0..fark / 4 {
            unsafe {
                write_volatile(self.halka.add(o / 2), 0);
                write_volatile(self.halka.add(o / 2 + 1), 0);
            }
            self.ham[o / 2] = 0;
            self.ham[o / 2 + 1] = 0;
            o = (o + 4) % HALKA;
        }
        self.son_yer = o as u32;
        let son = (self.calinan + (fark / 4) as u64).min(self.yazilan);
        self.gercek += son.saturating_sub(self.calinan.max(self.gercek_bas));
        self.calinan += (fark / 4) as u64;
        if self.yazilan < self.calinan {
            self.yazilan = self.calinan; // veri yetişmedi
        }
    }
}

/// Halkada henüz çalınmamış kare sayısı.
pub fn bekleyen_kare() -> u64 {
    let mut k = KART.lock();
    let Some(k) = k.as_mut() else { return 0 };
    k.guncelle();
    k.yazilan - k.calinan
}

/// Şimdiye dek çalınan gerçek ses (kare; sessizlik sayılmaz). Yalnızca artar.
pub fn calinan_kare() -> u64 {
    let mut k = KART.lock();
    let Some(k) = k.as_mut() else { return 0 };
    k.guncelle();
    k.gercek
}

/// İki kanallı örnekleri halkaya ekler; sığan kadarını yazar ve yazılan KARE sayısını döndürür.
pub fn yaz(pcm: &[i16]) -> usize {
    let mut k = KART.lock();
    let Some(k) = k.as_mut() else { return 0 };
    k.guncelle();
    // halka boşaldıysa donanımın önceden okuduğu bölgenin ötesine yazılır (yoksa bu örnekler hiç duyulmaz)
    if k.yazilan <= k.calinan && !pcm.is_empty() {
        k.yazilan = k.calinan + BOSALMA_PAYI;
        k.gercek_bas = k.yazilan;
    }
    // çalma noktasının hemen ardında küçük bir pay bırakılır
    let bos = (HALKA_KARE - 512).saturating_sub(k.yazilan - k.calinan) as usize;
    let n = (pcm.len() / 2).min(bos);
    for i in 0..n {
        let o = ((k.yazilan + i as u64) % HALKA_KARE) as usize * 2;
        k.ham[o] = pcm[2 * i];
        k.ham[o + 1] = pcm[2 * i + 1];
        unsafe {
            write_volatile(k.halka.add(o), olcekle(pcm[2 * i]));
            write_volatile(k.halka.add(o + 1), olcekle(pcm[2 * i + 1]));
        }
    }
    k.yazilan += n as u64;
    n
}

/// Çalmayı başlatır (`true`) ya da duraklatır (`false`).
pub fn calistir(calsin: bool) {
    let k = KART.lock();
    let Some(k) = k.as_ref() else { return };
    let d = o8(k.akis);
    y8(k.akis, if calsin { d | 2 } else { d & !2 });
}

/// Akışı durdurur, halkayı siler ve sayaçları sıfırlar (yeni video ya da kapanış).
pub fn sifirla() {
    let mut k = KART.lock();
    let Some(k) = k.as_mut() else { return };
    y8(k.akis, o8(k.akis) & !2);
    for i in 0..HALKA / 2 {
        unsafe { write_volatile(k.halka.add(i), 0) };
    }
    k.ham.fill(0);
    // donanım konumu sıfırlanmaz: yazma bundan sonraki konumdan sürer
    k.son_yer = o32(k.akis + 0x04) % HALKA as u32 & !3;
    k.calinan = (k.son_yer / 4) as u64;
    k.yazilan = k.calinan;
}

/// Henüz çalınmamış sesi yeni düzeyle yeniden yazar.
fn yeniden_olcekle() {
    let mut k = KART.lock();
    let Some(k) = k.as_mut() else { return };
    k.guncelle();
    for i in (k.calinan + DEGISMEZ)..k.yazilan {
        let o = (i % HALKA_KARE) as usize * 2;
        unsafe {
            write_volatile(k.halka.add(o), olcekle(k.ham[o]));
            write_volatile(k.halka.add(o + 1), olcekle(k.ham[o + 1]));
        }
    }
}

/// Duraklatma: henüz çalınmamış sesi halkadan geri alır (akış sessizlik çalarak sürer). Sürdürürken dönen örnekler
/// yeniden `yaz`ılır; böylece hiç ses kaybolmaz. Akışı durdurup başlatmak bazı donanımlarda eldeki sesi düşürür.
pub fn geri_al() -> Vec<i16> {
    let mut v = Vec::new();
    let mut k = KART.lock();
    let Some(k) = k.as_mut() else { return v };
    k.guncelle();
    let bas = (k.calinan + DEGISMEZ).max(k.gercek_bas);
    if bas >= k.yazilan {
        return v;
    }
    for i in bas..k.yazilan {
        let o = (i % HALKA_KARE) as usize * 2;
        v.extend_from_slice(&k.ham[o..o + 2]);
        k.ham[o..o + 2].fill(0);
        unsafe {
            write_volatile(k.halka.add(o), 0);
            write_volatile(k.halka.add(o + 1), 0);
        }
    }
    k.yazilan = bas;
    v
}
