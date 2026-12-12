//! xHCI (USB 3) ana denetleyici sürücüsü: yalnızca HID BOOT protokollü klavye ve fare. Yoklamalıdır (kesme yok):
//! `yokla` her 10 ms'de görev döngüsünden çağrılır. PS/2 olmayan makineler (ör. HP OmniStudio) için klavye/fare yoludur.
//!
//! KAPSAM VE SINIRLAR (dürüst liste):
//!  - Hub'lar ve hub arkasındaki aygıtlar AÇILIŞTA taranır (en çok 5 kat); hub'a sonradan takılan görülmez.
//!  - Sıcak takma (hotplug) yok: aygıtlar AÇILIŞTA takılı olmalı.
//!  - Yalnızca BIOS "USB legacy" devri ve standart xHCI; Intel/AMD'ye özgü sorun giderme yamaları yok.
//!  - Yalnızca QEMU qemu-xhci ile sınandı. Gerçek donanımda (Intel Meteor Lake xHCI vb.) DENENMEDİ; çalışması garanti DEĞİLDİR.
//!  - Çoklu arayüzlü/özel HID (oyun klavyesi, medya tuşları) için yalnızca BOOT arayüzü kullanılır.
use crate::bellek::KareAyirici;
use crate::klavye::{self, TurkceQ};
use crate::{fare, gorev, kesme, pci};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{fence, Ordering};
use pc_keyboard::{DecodedKey, HandleControl, KeyCode, KeyboardLayout, Modifiers};
use spin::Mutex;
use x86_64::structures::paging::{Mapper, Page, PageTableFlags, PhysFrame, Size4KiB};
use x86_64::{PhysAddr, VirtAddr};

const MMIO_SANAL: u64 = 0x5555_0020_0000;
const MMIO_ARALIK: u64 = 0x10_0000;
const MMIO_SAYFA: u64 = 16; // 64 KiB
const EN_COK_DENETLEYICI: usize = 3;
const TRB_ADET: usize = 256;

// ---- TRB türleri
const TRB_NORMAL: u32 = 1;
const TRB_KURULUM: u32 = 2;
const TRB_VERI: u32 = 3;
const TRB_DURUM: u32 = 4;
const TRB_LINK: u32 = 6;
const TRB_SLOT_AC: u32 = 9;
const TRB_ADRES: u32 = 11;
const TRB_YAPILANDIR: u32 = 12;
const TRB_DEGERLENDIR: u32 = 13;
const EN_DERIN_HUB: u8 = 5;
const OLAY_TRANSFER: u32 = 32;
const OLAY_KOMUT: u32 = 33;

/// Tek sayfalık TRB halkası (255 TRB + Link TRB).
struct Halka {
    sanal: *mut u32,
    fiziksel: u64,
    enq: usize,
    dongu: bool,
}

impl Halka {
    fn yeni(ayirici: &mut KareAyirici, ofset: VirtAddr) -> Option<Halka> {
        let f = ayirici.bitisik(1)?;
        let sanal = (ofset + f.as_u64()).as_mut_ptr::<u32>();
        unsafe { core::ptr::write_bytes(sanal as *mut u8, 0, 4096) };
        Some(Halka { sanal, fiziksel: f.as_u64(), enq: 0, dongu: true })
    }

    /// TRB ekler; TRB'nin fiziksel adresini döndürür.
    fn ekle(&mut self, param: u64, durum: u32, kontrol: u32) -> u64 {
        let konum = self.fiziksel + (self.enq * 16) as u64;
        unsafe {
            let t = self.sanal.add(self.enq * 4);
            write_volatile(t, param as u32);
            write_volatile(t.add(1), (param >> 32) as u32);
            write_volatile(t.add(2), durum);
            fence(Ordering::SeqCst);
            write_volatile(t.add(3), (kontrol & !1) | self.dongu as u32);
        }
        self.enq += 1;
        if self.enq == TRB_ADET - 1 {
            // Link TRB: başa dön ve üretici döngü bitini çevir (TC = bit 1)
            unsafe {
                let t = self.sanal.add(self.enq * 4);
                write_volatile(t, self.fiziksel as u32);
                write_volatile(t.add(1), (self.fiziksel >> 32) as u32);
                write_volatile(t.add(2), 0);
                fence(Ordering::SeqCst);
                write_volatile(t.add(3), (TRB_LINK << 10) | 2 | self.dongu as u32);
            }
            self.enq = 0;
            self.dongu = !self.dongu;
        }
        konum
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tur {
    Klavye,
    Fare,
}

struct UcNokta {
    dci: u8,
    ad_num: u8,
    arayuz: u8,
    tur: Tur,
    mps: u16,
    aralik: u8,
    halka: Halka,
    tampon_sanal: *mut u8,
    tampon_fiz: u64,
    onceki: [u8; 8],
    capslock: bool,
    tekrar: Option<(klavye::Tus, u64)>,
    hatalar: u8,
}

/// Bir aygıtın USB ağacındaki yeri (slot bağlamına yazılır).
#[derive(Clone, Copy)]
struct Konum {
    kok_port: u8, // 0 tabanlı kök port
    rota: u32,    // xHCI Route String: kat başına 4 bit
    derinlik: u8,
    hiz: u32,     // 1 FS, 2 LS, 3 HS, 4+ SS
    tt_slot: u8,  // LS/FS aygıtın ardındaki HS hub (yoksa 0)
    tt_port: u8,
}

struct Cihaz {
    slot: u8,
    uclar: Vec<UcNokta>,
}

pub struct Xhci {
    sanal: u64,
    ofset: VirtAddr,
    op: u64,
    rt: u64,
    db: u64,
    csz: usize,
    max_port: u8,
    komut: Halka,
    olay_sanal: *mut u32,
    olay_fiziksel: u64,
    olay_deq: usize,
    olay_dongu: bool,
    kontrol_tampon: PhysAddr,
    cihazlar: Vec<Cihaz>,
    hub_sayisi: usize,
    notlar: String,
    pub ad: String,
}

// Güvenlik: tek işlemcili, işbirlikçi çekirdek; yalnızca `yokla`/`baslat` erişir (hep aynı görev/bağlam).
unsafe impl Send for Xhci {}

static DENETLEYICILER: Mutex<Vec<Xhci>> = Mutex::new(Vec::new());
static OZET: Mutex<String> = Mutex::new(String::new());

fn bekle_ms(ms: u64) {
    let bitis = gorev::simdi_ms() + ms + 1;
    while gorev::simdi_ms() < bitis {
        core::hint::spin_loop();
    }
}

impl Xhci {
    fn o32(&self, adr: u64) -> u32 {
        unsafe { read_volatile((self.sanal + adr) as *const u32) }
    }
    fn y32(&self, adr: u64, v: u32) {
        unsafe { write_volatile((self.sanal + adr) as *mut u32, v) }
    }
    fn y64(&self, adr: u64, v: u64) {
        self.y32(adr, v as u32);
        self.y32(adr + 4, (v >> 32) as u32);
    }
    fn portsc(&self, p: u8) -> u64 {
        self.op + 0x400 + 0x10 * p as u64
    }
    fn zil(&self, slot: u8, hedef: u32) {
        // doorbell dizisi: slot 0 = komut halkası
        self.y32(self.db + 4 * slot as u64, hedef);
    }

    /// Sıradaki olayı okur (yoksa None).
    fn olay_al(&mut self) -> Option<[u32; 4]> {
        unsafe {
            let t = self.olay_sanal.add(self.olay_deq * 4);
            let k = read_volatile(t.add(3));
            if (k & 1 != 0) != self.olay_dongu {
                return None;
            }
            fence(Ordering::SeqCst);
            let o = [read_volatile(t), read_volatile(t.add(1)), read_volatile(t.add(2)), k];
            self.olay_deq += 1;
            if self.olay_deq == TRB_ADET {
                self.olay_deq = 0;
                self.olay_dongu = !self.olay_dongu;
            }
            // ERDP: olay halkası çıkarma işaretçisi (+ EHB bitini temizle)
            let erdp = self.olay_fiziksel + (self.olay_deq * 16) as u64;
            self.y64(self.rt + 0x20 + 0x18, erdp | 8);
            Some(o)
        }
    }

    /// Koşulu sağlayan olayı bekler (diğer olaylar atılır: açılış sırasında yalnızca komut/denetim yanıtları beklenir).
    fn olay_bekle(&mut self, tur: u32, ptr: u64, ms: u64) -> Option<[u32; 4]> {
        let bitis = gorev::simdi_ms() + ms;
        loop {
            while let Some(o) = self.olay_al() {
                if (o[3] >> 10) & 0x3F == tur && (ptr == 0 || (o[0] as u64 | (o[1] as u64) << 32) == ptr) {
                    return Some(o);
                }
            }
            if gorev::simdi_ms() >= bitis {
                return None;
            }
            core::hint::spin_loop();
        }
    }

    fn komut_gonder(&mut self, param: u64, durum: u32, kontrol: u32) -> Result<[u32; 4], &'static str> {
        let konum = self.komut.ekle(param, durum, kontrol);
        fence(Ordering::SeqCst);
        self.zil(0, 0);
        let o = self.olay_bekle(OLAY_KOMUT, konum, 1500).ok_or("komut yanıtı gelmedi")?;
        let kod = o[2] >> 24;
        if kod != 1 {
            return Err(match kod {
                4 => "USB işlem hatası",
                5 => "TRB hatası",
                6 => "uç nokta kilitlendi (stall)",
                9 => "slot yok",
                17 => "bant genişliği yetersiz",
                _ => "komut başarısız",
            });
        }
        Ok(o)
    }

    /// Denetim aktarımı (EP0). `yon_in`: veri aygıttan okunur. Okunan veri `kontrol_tampon`'da kalır.
    fn denetim(&mut self, ep0: &mut Halka, slot: u8, kurulum: [u8; 8], uzunluk: u16, yon_in: bool) -> Result<(), &'static str> {
        let kp = u64::from_le_bytes(kurulum);
        if yon_in {
            self.sayfa_sifir(self.kontrol_tampon);
        }
        let trt = if uzunluk == 0 { 0 } else if yon_in { 3 } else { 2 };
        ep0.ekle(kp, 8, (TRB_KURULUM << 10) | (1 << 6) | (trt << 16));
        if uzunluk > 0 {
            ep0.ekle(self.kontrol_tampon.as_u64(), uzunluk as u32, (TRB_VERI << 10) | ((yon_in as u32) << 16));
        }
        let durum_yon = if uzunluk == 0 || !yon_in { 1u32 } else { 0 };
        let son = ep0.ekle(0, 0, (TRB_DURUM << 10) | (durum_yon << 16) | (1 << 5));
        fence(Ordering::SeqCst);
        self.zil(slot, 1);
        let o = self.olay_bekle(OLAY_TRANSFER, son, 1500).ok_or("denetim aktarımı zaman aşımı")?;
        match o[2] >> 24 {
            1 | 13 => Ok(()),
            6 => Err("denetim: stall"),
            _ => Err("denetim aktarımı hatası"),
        }
    }

    fn tampon_oku(&self, n: usize) -> Vec<u8> {
        let p = (self.ofset + self.kontrol_tampon.as_u64()).as_ptr::<u8>();
        let mut v = alloc::vec![0u8; n];
        for (i, b) in v.iter_mut().enumerate() {
            *b = unsafe { read_volatile(p.add(i)) };
        }
        v
    }

    fn sayfa_sifir(&self, f: PhysAddr) -> *mut u8 {
        let p = (self.ofset + f.as_u64()).as_mut_ptr::<u8>();
        unsafe { core::ptr::write_bytes(p, 0, 4096) };
        p
    }
}

fn yaz32(taban: *mut u8, bayt_ofs: usize, v: u32) {
    unsafe { write_volatile(taban.add(bayt_ofs) as *mut u32, v) };
}

fn oku32(taban: *const u8, bayt_ofs: usize) -> u32 {
    unsafe { read_volatile(taban.add(bayt_ofs) as *const u32) }
}

fn ilog2(x: u32) -> u32 {
    31 - x.max(1).leading_zeros()
}

struct HidUc {
    arayuz: u8,
    protokol: u8,
    adres: u8,
    mps: u16,
    aralik: u8,
}

/// Yapılandırma tanımlayıcısından HID BOOT arayüzlerini ve kesme-IN uç noktalarını çıkarır (kötü biçimli veriye karşı sınırlı).
fn hid_bul(cfg: &[u8]) -> (u8, Vec<HidUc>) {
    let mut sonuc = Vec::new();
    let deger = if cfg.len() >= 6 { cfg[5] } else { 1 };
    let mut i = 0;
    let mut arayuz: Option<(u8, u8)> = None; // (numara, protokol) yalnızca HID boot
    while i + 2 <= cfg.len() {
        let n = cfg[i] as usize;
        if n < 2 || i + n > cfg.len() {
            break;
        }
        match cfg[i + 1] {
            4 if n >= 9 => {
                // arayüz: sınıf 3 (HID), alt sınıf 1 (boot), protokol 1 klavye / 2 fare
                arayuz = if cfg[i + 5] == 3 && cfg[i + 6] == 1 && (cfg[i + 7] == 1 || cfg[i + 7] == 2) { Some((cfg[i + 2], cfg[i + 7])) } else { None };
            }
            5 if n >= 7 => {
                if let Some((num, prot)) = arayuz {
                    let adres = cfg[i + 2];
                    let ozellik = cfg[i + 3];
                    if adres & 0x80 != 0 && ozellik & 3 == 3 && sonuc.len() < 2 && !sonuc.iter().any(|u: &HidUc| u.arayuz == num) {
                        let mps = u16::from_le_bytes([cfg[i + 4], cfg[i + 5]]) & 0x7FF;
                        sonuc.push(HidUc { arayuz: num, protokol: prot, adres, mps: mps.max(1), aralik: cfg[i + 6].max(1) });
                    }
                }
            }
            _ => {}
        }
        i += n;
    }
    (deger, sonuc)
}

impl Xhci {
    /// Bir aygıtı numaralandırır: slot, adres, tanımlayıcılar. HID ise `cihazlar`a eklenir, hub ise portları taranır.
    /// Transfer HENÜZ başlatılmaz. `Ok(false)`: desteklenmeyen aygıt.
    fn numarala(&mut self, k: Konum, ayirici: &mut KareAyirici) -> Result<bool, &'static str> {
        let o = self.komut_gonder(0, 0, TRB_SLOT_AC << 10)?;
        let slot = (o[3] >> 24) as u8;
        // aygıt bağlamı (DCBAA girdisi)
        let dcbaa_sanal = (self.ofset + self.o_dcbaap()).as_mut_ptr::<u64>();
        let aygit_ctx = ayirici.bitisik(1).ok_or("bellek yok")?;
        let aygit_sanal = self.sayfa_sifir(aygit_ctx);
        unsafe { write_volatile(dcbaa_sanal.add(slot as usize), aygit_ctx.as_u64()) };

        let mut ep0 = Halka::yeni(ayirici, self.ofset).ok_or("bellek yok")?;
        let girdi = ayirici.bitisik(1).ok_or("bellek yok")?;
        let g = self.sayfa_sifir(girdi);
        let cs = self.csz;
        // Full speed aygıtın EP0 paket boyu 8..64 olabilir: 8 ile başla, tanımlayıcıdan öğren.
        let mps0: u32 = match k.hiz {
            1 | 2 => 8,
            3 => 64,
            _ => 512,
        };
        yaz32(g, 4, 0b11); // ekle: slot + EP0
        yaz32(g, cs, k.rota | (k.hiz << 20) | (1 << 27));
        yaz32(g, cs + 4, (k.kok_port as u32 + 1) << 16);
        yaz32(g, cs + 8, k.tt_slot as u32 | ((k.tt_port as u32) << 8));
        yaz32(g, 2 * cs + 4, (3 << 1) | (4 << 3) | (mps0 << 16));
        yaz32(g, 2 * cs + 8, (ep0.fiziksel as u32) | 1);
        yaz32(g, 2 * cs + 12, (ep0.fiziksel >> 32) as u32);
        yaz32(g, 2 * cs + 16, 8);
        self.komut_gonder(girdi.as_u64(), 0, (TRB_ADRES << 10) | ((slot as u32) << 24))?;
        bekle_ms(10);

        if k.hiz == 1 {
            self.denetim(&mut ep0, slot, [0x80, 6, 0, 1, 0, 0, 8, 0], 8, true)?;
            let gercek = self.tampon_oku(8)[7] as u32;
            if matches!(gercek, 16 | 32 | 64) {
                let g1 = self.sayfa_sifir(girdi);
                yaz32(g1, 4, 0b10); // yalnızca EP0
                for d in 0..5 {
                    yaz32(g1, 2 * cs + 4 * d, oku32(aygit_sanal, cs + 4 * d));
                }
                let w = oku32(g1 as *const u8, 2 * cs + 4);
                yaz32(g1, 2 * cs + 4, (w & 0xFFFF) | (gercek << 16));
                self.komut_gonder(girdi.as_u64(), 0, (TRB_DEGERLENDIR << 10) | ((slot as u32) << 24))?;
            }
        }

        // aygıt tanımlayıcısı
        self.denetim(&mut ep0, slot, [0x80, 6, 0, 1, 0, 0, 18, 0], 18, true)?;
        let dev = self.tampon_oku(18);
        if dev[4] == 9 {
            self.hub(&mut ep0, slot, aygit_sanal, k, ayirici)?;
            return Ok(true);
        }
        // yapılandırma tanımlayıcısı: önce 9 bayt, sonra tamamı
        self.denetim(&mut ep0, slot, [0x80, 6, 0, 2, 0, 0, 9, 0], 9, true)?;
        let ilk = self.tampon_oku(9);
        let toplam = (u16::from_le_bytes([ilk[2], ilk[3]]) as usize).clamp(9, 1024);
        self.denetim(&mut ep0, slot, [0x80, 6, 0, 2, 0, 0, toplam as u8, (toplam >> 8) as u8], toplam as u16, true)?;
        let cfg = self.tampon_oku(toplam);
        let (cfg_deger, hid) = hid_bul(&cfg);
        if hid.is_empty() {
            return Ok(false);
        }

        // uç noktaları yapılandır
        let mut uclar = Vec::new();
        let mut en_buyuk_dci = 1u32;
        let girdi2 = ayirici.bitisik(1).ok_or("bellek yok")?;
        let g2 = self.sayfa_sifir(girdi2);
        // slot bağlamını çıkış bağlamından kopyala
        for d in 0..8 {
            yaz32(g2, cs + 4 * d, oku32(aygit_sanal, 4 * d));
        }
        let mut ekle_bayrak = 1u32;
        for h in &hid {
            let num = h.adres & 0xF;
            let dci = num as u32 * 2 + 1;
            if dci > 31 {
                continue;
            }
            en_buyuk_dci = en_buyuk_dci.max(dci);
            ekle_bayrak |= 1 << dci;
            let halka = Halka::yeni(ayirici, self.ofset).ok_or("bellek yok")?;
            let tampon = ayirici.bitisik(1).ok_or("bellek yok")?;
            let tampon_sanal = self.sayfa_sifir(tampon);
            let ham_aralik = if k.hiz == 1 || k.hiz == 2 { ilog2(h.aralik as u32) + 3 } else { (h.aralik as u32).saturating_sub(1) };
            let aralik = ham_aralik.min(15);
            let ep = (dci as usize + 1) * cs;
            yaz32(g2, ep, aralik << 16);
            yaz32(g2, ep + 4, (3 << 1) | (7 << 3) | ((h.mps as u32) << 16));
            yaz32(g2, ep + 8, (halka.fiziksel as u32) | 1);
            yaz32(g2, ep + 12, (halka.fiziksel >> 32) as u32);
            yaz32(g2, ep + 16, h.mps as u32 | ((h.mps as u32) << 16));
            uclar.push(UcNokta {
                dci: dci as u8,
                ad_num: num,
                arayuz: h.arayuz,
                tur: if h.protokol == 1 { Tur::Klavye } else { Tur::Fare },
                mps: h.mps,
                aralik: h.aralik,
                halka,
                tampon_sanal,
                tampon_fiz: tampon.as_u64(),
                onceki: [0; 8],
                capslock: false,
                tekrar: None,
                hatalar: 0,
            });
        }
        if uclar.is_empty() {
            return Ok(false);
        }
        yaz32(g2, 4, ekle_bayrak);
        let s0 = oku32(g2 as *const u8, cs);
        yaz32(g2, cs, (s0 & 0x07FF_FFFF) | (en_buyuk_dci << 27));
        self.komut_gonder(girdi2.as_u64(), 0, (TRB_YAPILANDIR << 10) | ((slot as u32) << 24))?;
        // SET_CONFIGURATION, sonra her arayüz için SET_PROTOCOL(boot) ve SET_IDLE(0) (hatalar yok sayılır: bazı aygıtlar reddeder)
        self.denetim(&mut ep0, slot, [0x00, 9, cfg_deger, 0, 0, 0, 0, 0], 0, false)?;
        for u in &uclar {
            let _ = self.denetim(&mut ep0, slot, [0x21, 0x0B, 0, 0, u.arayuz, 0, 0, 0], 0, false);
            let _ = self.denetim(&mut ep0, slot, [0x21, 0x0A, 0, 0, u.arayuz, 0, 0, 0], 0, false);
        }
        self.cihazlar.push(Cihaz { slot, uclar });
        Ok(true)
    }

    /// Hub: yapılandır, xHCI'ye hub olduğunu bildir, portlara güç ver, takılı aygıtları sıfırlayıp numaralandır.
    fn hub(&mut self, ep0: &mut Halka, slot: u8, aygit_sanal: *mut u8, k: Konum, ayirici: &mut KareAyirici) -> Result<(), &'static str> {
        if k.derinlik >= EN_DERIN_HUB {
            return Err("hub zinciri çok derin");
        }
        let ss = k.hiz >= 4;
        self.denetim(ep0, slot, [0x80, 6, 0, 2, 0, 0, 9, 0], 9, true)?;
        let cfg_deger = self.tampon_oku(9)[5];
        self.denetim(ep0, slot, [0x00, 9, cfg_deger, 0, 0, 0, 0, 0], 0, false)?;
        if ss {
            self.denetim(ep0, slot, [0x20, 12, k.derinlik, 0, 0, 0, 0, 0], 0, false)?; // SET_HUB_DEPTH
        }
        let tur = if ss { 0x2A } else { 0x29 };
        self.denetim(ep0, slot, [0xA0, 6, 0, tur, 0, 0, 8, 0], 8, true)?;
        let h = self.tampon_oku(8);
        let portlar = h[2].min(15);
        let guc_ms = h[5] as u64 * 2;
        let ttt = if k.hiz == 3 { ((h[3] >> 5) & 3) as u32 } else { 0 };

        let cs = self.csz;
        let girdi = ayirici.bitisik(1).ok_or("bellek yok")?;
        let g = self.sayfa_sifir(girdi);
        yaz32(g, 4, 1); // yalnızca slot bağlamı
        for d in 0..4 {
            yaz32(g, cs + 4 * d, oku32(aygit_sanal, 4 * d));
        }
        yaz32(g, cs, oku32(g as *const u8, cs) | (1 << 26));
        yaz32(g, cs + 4, (oku32(g as *const u8, cs + 4) & 0x00FF_FFFF) | ((portlar as u32) << 24));
        yaz32(g, cs + 8, oku32(g as *const u8, cs + 8) | (ttt << 16));
        yaz32(g, cs + 12, 0);
        self.komut_gonder(girdi.as_u64(), 0, (TRB_YAPILANDIR << 10) | ((slot as u32) << 24))?;
        self.hub_sayisi += 1;

        for p in 1..=portlar {
            self.denetim(ep0, slot, [0x23, 3, 8, 0, p, 0, 0, 0], 0, false)?; // PORT_POWER
        }
        bekle_ms(guc_ms + 100);
        for p in 1..=portlar {
            if let Err(e) = self.hub_port(ep0, slot, p, k, ayirici) {
                let not = format!(" hub(port{}).{}:{}", k.kok_port + 1, p, e);
                self.notlar.push_str(&not);
            }
        }
        Ok(())
    }

    fn port_durumu(&mut self, ep0: &mut Halka, slot: u8, p: u8) -> Result<(u16, u16), &'static str> {
        self.denetim(ep0, slot, [0xA3, 0, 0, 0, p, 0, 4, 0], 4, true)?;
        let v = self.tampon_oku(4);
        Ok((u16::from_le_bytes([v[0], v[1]]), u16::from_le_bytes([v[2], v[3]])))
    }

    fn hub_port(&mut self, ep0: &mut Halka, slot: u8, p: u8, k: Konum, ayirici: &mut KareAyirici) -> Result<(), &'static str> {
        if self.port_durumu(ep0, slot, p)?.0 & 1 == 0 {
            return Ok(()); // boş port
        }
        self.denetim(ep0, slot, [0x23, 3, 4, 0, p, 0, 0, 0], 0, false)?; // PORT_RESET
        let bitis = gorev::simdi_ms() + 800;
        loop {
            bekle_ms(10);
            if self.port_durumu(ep0, slot, p)?.1 & (1 << 4) != 0 {
                break;
            }
            if gorev::simdi_ms() >= bitis {
                return Err("port sıfırlanamadı");
            }
        }
        self.denetim(ep0, slot, [0x23, 1, 20, 0, p, 0, 0, 0], 0, false)?; // C_PORT_RESET
        self.denetim(ep0, slot, [0x23, 1, 16, 0, p, 0, 0, 0], 0, false)?; // C_PORT_CONNECTION
        bekle_ms(20);
        let (durum, _) = self.port_durumu(ep0, slot, p)?;
        if durum & 2 == 0 {
            return Err("port etkinleşmedi");
        }
        let hiz = if k.hiz >= 4 {
            4
        } else if durum & (1 << 9) != 0 {
            2
        } else if durum & (1 << 10) != 0 {
            3
        } else {
            1
        };
        // LS/FS aygıt: en yakın HS hub'ın işlem çeviricisi (TT) kullanılır.
        let (tt_slot, tt_port) = match hiz {
            1 | 2 if k.hiz == 3 => (slot, p),
            1 | 2 => (k.tt_slot, k.tt_port),
            _ => (0, 0),
        };
        let cocuk = Konum { kok_port: k.kok_port, rota: k.rota | ((p as u32) << (4 * k.derinlik as u32)), derinlik: k.derinlik + 1, hiz, tt_slot, tt_port };
        if !self.numarala(cocuk, ayirici)? {
            return Err("desteklenmeyen aygıt");
        }
        Ok(())
    }

    fn o_dcbaap(&self) -> u64 {
        let lo = self.o32(self.op + 0x30) as u64;
        let hi = self.o32(self.op + 0x34) as u64;
        (hi << 32) | (lo & !0x3F)
    }

    fn oku_baslat(&mut self) {
        // her uç noktaya bir Normal TRB kuyrukla ve çalar
        let mut zillenecek = Vec::new();
        for c in self.cihazlar.iter_mut() {
            for u in c.uclar.iter_mut() {
                let uzunluk = u.mps.min(8) as u32;
                u.halka.ekle(u.tampon_fiz, uzunluk, (TRB_NORMAL << 10) | (1 << 5) | (1 << 2));
                zillenecek.push((c.slot, u.dci as u32));
            }
        }
        fence(Ordering::SeqCst);
        for (s, d) in zillenecek {
            self.zil(s, d);
        }
    }
}

// ---------------------------------------------------------------------------------------------------- kurulum

fn devret(x: &Xhci) {
    // xHCI genişletilmiş yetenekler: BIOS'tan sahipliği al (USB Legacy Support, kimlik 1)
    let mut ofs = ((x.o32(0x10) >> 16) & 0xFFFF) as u64 * 4;
    let mut sayac = 0;
    while ofs != 0 && sayac < 32 {
        let baslik = x.o32(ofs);
        if baslik & 0xFF == 1 {
            x.y32(ofs, baslik | (1 << 24)); // OS sahipliği
            let bitis = gorev::simdi_ms() + 1000;
            while x.o32(ofs) & (1 << 16) != 0 && gorev::simdi_ms() < bitis {
                core::hint::spin_loop();
            }
            // BIOS'un SMI üretmesini kapat
            x.y32(ofs + 4, 0xE000_0000);
            return;
        }
        let sonraki = ((baslik >> 8) & 0xFF) as u64 * 4;
        if sonraki == 0 {
            break;
        }
        ofs += sonraki;
        sayac += 1;
    }
}

/// Intel 7/8/9 serisi yonga setlerinde USB portları açılışta EHCI'ye bağlı olabilir; xHCI'ye yönlendirilmezse
/// harici klavye/fare görünmez. Linux'un `usb_enable_intel_xhci_ports` adımının karşılığı (QEMU'da etkisizdir).
fn intel_portlari_yonlendir(a: &pci::Aygit) {
    if a.satici != 0x8086 || !matches!(a.urun, 0x1E31 | 0x8C31 | 0x8CB1 | 0x9C31 | 0x9CB1) {
        return;
    }
    let oku = |ofs| pci::oku32(a.yol, a.aygit, a.islev, ofs);
    let yaz = |ofs, v| pci::yaz32(a.yol, a.aygit, a.islev, ofs, v);
    yaz(0xD8, oku(0xDC)); // USB3_PSSEN <- USB3PRM
    yaz(0xD0, oku(0xD4)); // XUSB2PR <- XUSB2PRM
    bekle_ms(20);
}

fn dene(esleyici: &mut impl Mapper<Size4KiB>, ayirici: &mut KareAyirici, ofset: VirtAddr, a: &pci::Aygit, sira: usize) -> Result<Xhci, &'static str> {
    let dusuk = pci::bar(a, 0);
    if dusuk & 1 != 0 {
        return Err("bellek BAR'ı bekleniyordu");
    }
    let fiziksel = if (dusuk >> 1) & 3 == 2 { ((pci::bar(a, 1) as u64) << 32) | (dusuk & !0xF) as u64 } else { (dusuk & !0xF) as u64 };
    if fiziksel == 0 {
        return Err("BAR boş");
    }
    pci::komut_ekle(a, 0x2 | 0x4);
    let sanal = MMIO_SANAL + sira as u64 * MMIO_ARALIK;
    let bayrak = PageTableFlags::PRESENT | PageTableFlags::WRITABLE | PageTableFlags::NO_CACHE | PageTableFlags::WRITE_THROUGH | PageTableFlags::NO_EXECUTE;
    for i in 0..MMIO_SAYFA {
        let s = Page::<Size4KiB>::containing_address(VirtAddr::new(sanal + i * 4096));
        let k = PhysFrame::<Size4KiB>::containing_address(PhysAddr::new(fiziksel + i * 4096));
        unsafe { esleyici.map_to(s, k, bayrak, ayirici).map_err(|_| "MMIO eşlenemedi")?.flush() };
    }
    let okuk = |ofs: u64| unsafe { read_volatile((sanal + ofs) as *const u32) };
    let caplen = (okuk(0) & 0xFF) as u64;
    let hcs1 = okuk(4);
    let hcs2 = okuk(8);
    let hcc1 = okuk(0x10);
    let db = okuk(0x14) as u64 & !3;
    let rt = okuk(0x18) as u64 & !0x1F;
    let mut x = Xhci {
        sanal,
        ofset,
        op: caplen,
        rt,
        db,
        csz: if hcc1 & 4 != 0 { 64 } else { 32 },
        max_port: ((hcs1 >> 24) & 0xFF) as u8,
        komut: Halka::yeni(ayirici, ofset).ok_or("bellek yok")?,
        olay_sanal: core::ptr::null_mut(),
        olay_fiziksel: 0,
        olay_deq: 0,
        olay_dongu: true,
        kontrol_tampon: PhysAddr::new(0),
        cihazlar: Vec::new(),
        hub_sayisi: 0,
        notlar: String::new(),
        ad: format!("{:04x}:{:04x}", a.satici, a.urun),
    };
    devret(&x);
    intel_portlari_yonlendir(a);
    // durdur ve sıfırla
    let cmd = x.o32(x.op);
    x.y32(x.op, cmd & !1);
    let bitis = gorev::simdi_ms() + 200;
    while x.o32(x.op + 4) & 1 == 0 && gorev::simdi_ms() < bitis {
        core::hint::spin_loop();
    }
    x.y32(x.op, x.o32(x.op) | 2);
    let bitis = gorev::simdi_ms() + 1000;
    while (x.o32(x.op) & 2 != 0 || x.o32(x.op + 4) & (1 << 11) != 0) && gorev::simdi_ms() < bitis {
        core::hint::spin_loop();
    }
    if x.o32(x.op) & 2 != 0 || x.o32(x.op + 4) & (1 << 11) != 0 {
        return Err("denetleyici sıfırlanamadı");
    }
    let slotlar = (hcs1 & 0xFF).min(32);
    x.y32(x.op + 0x38, slotlar);
    // DCBAA + scratchpad
    let dcbaa = ayirici.bitisik(1).ok_or("bellek yok")?;
    let dcbaa_sanal = x.sayfa_sifir(dcbaa) as *mut u64;
    let scratch = (((hcs2 >> 21) & 0x1F) << 5) | ((hcs2 >> 27) & 0x1F);
    if scratch > 0 {
        let dizi = ayirici.bitisik(1).ok_or("bellek yok")?;
        let dizi_sanal = x.sayfa_sifir(dizi) as *mut u64;
        for i in 0..(scratch as usize).min(512) {
            let p = ayirici.bitisik(1).ok_or("bellek yok")?;
            x.sayfa_sifir(p);
            unsafe { write_volatile(dizi_sanal.add(i), p.as_u64()) };
        }
        unsafe { write_volatile(dcbaa_sanal, dizi.as_u64()) };
    }
    x.y64(x.op + 0x30, dcbaa.as_u64());
    // komut halkası
    x.y64(x.op + 0x18, x.komut.fiziksel | 1);
    // olay halkası (tek bölüm)
    let olay = ayirici.bitisik(1).ok_or("bellek yok")?;
    x.olay_sanal = x.sayfa_sifir(olay) as *mut u32;
    x.olay_fiziksel = olay.as_u64();
    let erst = ayirici.bitisik(1).ok_or("bellek yok")?;
    let erst_sanal = x.sayfa_sifir(erst) as *mut u32;
    unsafe {
        write_volatile(erst_sanal, olay.as_u64() as u32);
        write_volatile(erst_sanal.add(1), (olay.as_u64() >> 32) as u32);
        write_volatile(erst_sanal.add(2), TRB_ADET as u32);
    }
    let kt = ayirici.bitisik(1).ok_or("bellek yok")?;
    x.sayfa_sifir(kt);
    x.kontrol_tampon = kt;
    x.y32(x.rt + 0x20 + 8, 1); // ERSTSZ
    x.y64(x.rt + 0x20 + 0x18, olay.as_u64()); // ERDP
    x.y64(x.rt + 0x20 + 0x10, erst.as_u64()); // ERSTBA (en son)
    // çalıştır (kesme kapalı)
    x.y32(x.op, x.o32(x.op) | 1);
    let bitis = gorev::simdi_ms() + 500;
    while x.o32(x.op + 4) & 1 != 0 && gorev::simdi_ms() < bitis {
        core::hint::spin_loop();
    }
    if x.o32(x.op + 4) & 1 != 0 {
        return Err("denetleyici başlamadı");
    }

    // portlar
    for p in 0..x.max_port {
        let mut sc = x.o32(x.portsc(p));
        if sc & 1 == 0 {
            continue;
        }
        if sc & 2 == 0 {
            // etkin değil: sıfırla (RW1C bitlerini koru: 17..23 ve PED)
            let temiz = sc & !(0x00FE_0000 | 2);
            x.y32(x.portsc(p), temiz | (1 << 4));
            let bitis = gorev::simdi_ms() + 600;
            while x.o32(x.portsc(p)) & (1 << 21) == 0 && gorev::simdi_ms() < bitis {
                core::hint::spin_loop();
            }
            let s = x.o32(x.portsc(p));
            x.y32(x.portsc(p), (s & !(0x00FE_0000 | 2)) | 0x00FE_0000 & s);
            bekle_ms(15);
            sc = x.o32(x.portsc(p));
            if sc & 2 == 0 {
                x.notlar.push_str(&format!(" port{}:etkinleşmedi", p + 1));
                continue;
            }
        }
        let hiz = (sc >> 10) & 0xF;
        let k = Konum { kok_port: p, rota: 0, derinlik: 0, hiz, tt_slot: 0, tt_port: 0 };
        match x.numarala(k, ayirici) {
            Ok(true) => {}
            Ok(false) => x.notlar.push_str(&format!(" port{}:desteklenmeyen aygıt", p + 1)),
            Err(e) => x.notlar.push_str(&format!(" port{}:{}", p + 1, e)),
        }
    }
    if !x.notlar.is_empty() {
        crate::seri_yazdirln!("[usb] {}:{}", x.ad, x.notlar);
        crate::yazdirln!("[usb] {}:{}", x.ad, x.notlar);
    }
    x.oku_baslat();
    Ok(x)
}

/// Tüm xHCI denetleyicilerini bulup kurar. Dönüş: kısa özet (açılış günlüğü için).
pub fn baslat(esleyici: &mut impl Mapper<Size4KiB>, ayirici: &mut KareAyirici, ofset: VirtAddr) -> String {
    let adaylar: Vec<pci::Aygit> = pci::tara().into_iter().filter(|a| a.sinif == 0x0C && a.alt_sinif == 0x03 && a.arayuz == 0x30).collect();
    if adaylar.is_empty() {
        let s = String::from("xHCI denetleyicisi yok");
        *OZET.lock() = s.clone();
        return s;
    }
    let mut klavye = 0;
    let mut fare_s = 0;
    let mut hub_s = 0;
    let mut hatalar = String::new();
    for (i, a) in adaylar.iter().take(EN_COK_DENETLEYICI).enumerate() {
        match dene(esleyici, ayirici, ofset, a, i) {
            Ok(x) => {
                hub_s += x.hub_sayisi;
                for c in &x.cihazlar {
                    for u in &c.uclar {
                        match u.tur {
                            Tur::Klavye => klavye += 1,
                            Tur::Fare => fare_s += 1,
                        }
                    }
                }
                DENETLEYICILER.lock().push(x);
            }
            Err(e) => hatalar.push_str(&format!(" [{:04x}:{:04x}: {}]", a.satici, a.urun, e)),
        }
    }
    let ozet = format!("{} xHCI, {} USB klavye, {} USB fare, {} hub{}", adaylar.len(), klavye, fare_s, hub_s, hatalar);
    *OZET.lock() = ozet.clone();
    if klavye + fare_s > 0 {
        gorev::baslat(async {
            loop {
                gorev::uyku_ms(10).await;
                yokla();
            }
        });
    }
    ozet
}

pub fn ozet() -> String {
    OZET.lock().clone()
}

pub fn fare_var() -> bool {
    DENETLEYICILER.lock().iter().any(|x| x.cihazlar.iter().any(|c| c.uclar.iter().any(|u| u.tur == Tur::Fare)))
}

/// Gizli veri silmeden önce denetleyicileri durdurur (DMA kesilsin).
pub fn durdur() {
    if let Some(d) = DENETLEYICILER.try_lock() {
        for x in d.iter() {
            let cmd = x.o32(x.op);
            x.y32(x.op, cmd & !1);
            x.y32(x.op, x.o32(x.op) | 2);
        }
    }
}

// ---------------------------------------------------------------------------------------------------- HID

fn hid_kodu(k: u8) -> Option<KeyCode> {
    use KeyCode::*;
    Some(match k {
        0x04 => A, 0x05 => B, 0x06 => C, 0x07 => D, 0x08 => E, 0x09 => F, 0x0A => G, 0x0B => H, 0x0C => I,
        0x0D => J, 0x0E => K, 0x0F => L, 0x10 => M, 0x11 => N, 0x12 => O, 0x13 => P, 0x14 => Q, 0x15 => R,
        0x16 => S, 0x17 => T, 0x18 => U, 0x19 => V, 0x1A => W, 0x1B => X, 0x1C => Y, 0x1D => Z,
        0x1E => Key1, 0x1F => Key2, 0x20 => Key3, 0x21 => Key4, 0x22 => Key5, 0x23 => Key6, 0x24 => Key7,
        0x25 => Key8, 0x26 => Key9, 0x27 => Key0,
        0x28 => Return, 0x29 => Escape, 0x2A => Backspace, 0x2B => Tab, 0x2C => Spacebar,
        0x2D => OemMinus, 0x2E => OemPlus, 0x2F => Oem4, 0x30 => Oem6, 0x31 => Oem7, 0x32 => Oem7,
        0x33 => Oem1, 0x34 => Oem3, 0x35 => Oem8, 0x36 => OemComma, 0x37 => OemPeriod, 0x38 => Oem2,
        0x4A => Home, 0x4B => PageUp, 0x4C => Delete, 0x4D => End, 0x4E => PageDown,
        0x4F => ArrowRight, 0x50 => ArrowLeft, 0x51 => ArrowDown, 0x52 => ArrowUp,
        0x64 => Oem5,
        _ => return None,
    })
}

fn klavye_raporu(u: &mut UcNokta, r: &[u8; 8]) {
    if r[2] == 1 {
        return; // çok tuş (rollover) hatası
    }
    let m = r[0];
    let mods = Modifiers {
        lshift: m & 0x02 != 0,
        rshift: m & 0x20 != 0,
        lctrl: m & 0x01 != 0,
        rctrl: m & 0x10 != 0,
        numlock: false,
        capslock: u.capslock,
        lalt: m & 0x04 != 0,
        ralt: m & 0x40 != 0,
        rctrl2: false,
    };
    let mut son_tus = None;
    for &k in &r[2..8] {
        if k == 0 || u.onceki[2..8].contains(&k) {
            continue;
        }
        if k == 0x39 {
            u.capslock = !u.capslock;
            continue;
        }
        if let Some(kod) = hid_kodu(k) {
            let mods2 = Modifiers { capslock: u.capslock, ..mods };
            let cozulen: DecodedKey = TurkceQ.map_keycode(kod, &mods2, HandleControl::Ignore);
            if let Some(t) = klavye::tus_cevir(cozulen) {
                kesme::tus_ekle(t);
                son_tus = Some(t);
            }
        }
    }
    // otomatik tekrar: son basılan tuş hâlâ basılıysa 400 ms sonra 40 ms aralıkla
    let basili = r[2..8].iter().any(|&k| k != 0);
    if let Some(t) = son_tus {
        u.tekrar = Some((t, gorev::simdi_ms() + 400));
    } else if !basili {
        u.tekrar = None;
    }
    u.onceki = *r;
}

fn fare_raporu(r: &[u8; 8], uzunluk: usize) {
    if uzunluk < 3 {
        return;
    }
    let tekerlek = if uzunluk >= 4 { -(r[3] as i8 as i32) } else { 0 };
    fare::olay_ekle(fare::Olay { dx: r[1] as i8 as i32, dy: r[2] as i8 as i32, tekerlek, dugme: r[0] & 7 });
}

/// Olay halkasını işler (görev döngüsünden her 10 ms).
pub fn yokla() {
    let Some(mut d) = DENETLEYICILER.try_lock() else { return };
    for x in d.iter_mut() {
        let mut zillenecek: Vec<(u8, u32)> = Vec::new();
        while let Some(o) = x.olay_al() {
            if (o[3] >> 10) & 0x3F != OLAY_TRANSFER {
                continue;
            }
            let slot = (o[3] >> 24) as u8;
            let dci = ((o[3] >> 16) & 0x1F) as u8;
            let kod = o[2] >> 24;
            let kalan = (o[2] & 0x00FF_FFFF) as usize;
            let Some(c) = x.cihazlar.iter_mut().find(|c| c.slot == slot) else { continue };
            let Some(u) = c.uclar.iter_mut().find(|u| u.dci == dci) else { continue };
            if kod == 1 || kod == 13 {
                u.hatalar = 0;
                let alinan = (u.mps.min(8) as usize).saturating_sub(kalan);
                let mut r = [0u8; 8];
                for (i, b) in r.iter_mut().enumerate().take(alinan.min(8)) {
                    *b = unsafe { read_volatile(u.tampon_sanal.add(i)) };
                }
                match u.tur {
                    Tur::Klavye => klavye_raporu(u, &r),
                    Tur::Fare => fare_raporu(&r, alinan),
                }
            } else {
                u.hatalar = u.hatalar.saturating_add(1);
                if u.hatalar > 8 {
                    continue; // uç nokta kalıcı hatalı: yeniden kuyruklama (sessizce devre dışı)
                }
            }
            let uzunluk = u.mps.min(8) as u32;
            u.halka.ekle(u.tampon_fiz, uzunluk, (TRB_NORMAL << 10) | (1 << 5) | (1 << 2));
            zillenecek.push((slot, dci as u32));
        }
        // klavye otomatik tekrarı
        let simdi = gorev::simdi_ms();
        for c in x.cihazlar.iter_mut() {
            for u in c.uclar.iter_mut() {
                if let Some((t, sonraki)) = u.tekrar {
                    if simdi >= sonraki {
                        kesme::tus_ekle(t);
                        u.tekrar = Some((t, simdi + 40));
                    }
                }
            }
        }
        fence(Ordering::SeqCst);
        for (s, dc) in zillenecek {
            x.zil(s, dc);
        }
    }
}
