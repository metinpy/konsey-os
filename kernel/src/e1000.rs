//! Intel e1000 ailesi ağ sürücüsü (MMIO + yoklama): 82540EM ("e1000"), 82574L ("e1000e"), 82577/78/79 ve I217/I218
//! (ör. Fujitsu Lifebook E751'deki 82579LM). Kesme kullanılmaz; RX/TX halkaları yoklanır.
//! Anonimlik (SARTNAME G4): aygıtın donanım MAC adresi KULLANILMAZ; her açılışta yeni rastgele, yerel yönetilen MAC.
//!
//! DURUM (dürüst): QEMU'nun e1000/e1000e taklitlerinde sınanır. GERÇEK I217-LM'de (Fujitsu Lifebook E754, 8086:153a)
//! `nicsina` programıyla Linux altında sınandı: kurulum, bağlantı ve DHCP teklifi alındı (PHY adresi 2 çıktı). O sınamada
//! kart daha önce Linux tarafından başlatılmıştı; SOĞUK açılışta çekirdeğin kendisiyle henüz denenmedi. 82579LM (Fujitsu E751) üzerinde ağ ve Tor çalıştı.
//! K1/ULP/EEE ince ayarları yoktur.
use crate::{bellek::KareAyirici, gorev, pci, rng};
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{fence, Ordering};
use x86_64::structures::paging::{Mapper, Page, PageTableFlags, PhysFrame, Size4KiB};
use x86_64::{PhysAddr, VirtAddr};

const MMIO_SANAL: u64 = 0x5555_0001_0000;
const MDIC: u64 = 0x0020;
const EXTCNF_CTRL: u64 = 0x0F00;
const CTRL_EXT: u64 = 0x0018;
const FEXTNVM3: u64 = 0x003C;
const FWSM: u64 = 0x5B54;
const CTRL_LANPHYPC_OVERRIDE: u32 = 1 << 16;
const CTRL_LANPHYPC_VALUE: u32 = 1 << 17;
const CTRL_EXT_FORCE_SMBUS: u32 = 1 << 11;
const CTRL_EXT_DRV_LOAD: u32 = 1 << 28;
const FWSM_RSPCIPHY: u32 = 1 << 6; // PHY sıfırlamaya izin var
const FWSM_FW_VALID: u32 = 1 << 15; // ME üretici yazılımı etkin
const STATUS_LAN_INIT_DONE: u32 = 1 << 9;
const FEXTNVM3_SAYAC_MASKE: u32 = 0x0C00_0000;
const FEXTNVM3_SAYAC_50MS: u32 = 0x0800_0000;
const MMIO_SAYFA: u64 = 32; // 128 KiB
const RX_ADET: usize = 32;
const TX_ADET: usize = 16;
const TAMPON: usize = 2048;

const CTRL: u64 = 0x0000;
const STATUS: u64 = 0x0008;
const ICR: u64 = 0x00C0;
const IMC: u64 = 0x00D8;
const RCTL: u64 = 0x0100;
const TCTL: u64 = 0x0400;
const TIPG: u64 = 0x0410;
const RDBAL: u64 = 0x2800;
const RDBAH: u64 = 0x2804;
const RDLEN: u64 = 0x2808;
const RDH: u64 = 0x2810;
const RDT: u64 = 0x2818;
const RXDCTL: u64 = 0x2828;
const TDBAL: u64 = 0x3800;
const TDBAH: u64 = 0x3804;
const TDLEN: u64 = 0x3808;
const TDH: u64 = 0x3810;
const TDT: u64 = 0x3818;
const TXDCTL: u64 = 0x3828;
const MTA: u64 = 0x5200;
const RAL0: u64 = 0x5400;
const RAH0: u64 = 0x5404;

const CTRL_SLU: u32 = 1 << 6;
const CTRL_ASDE: u32 = 1 << 5;
const CTRL_LRST: u32 = 1 << 3;
const CTRL_ILOS: u32 = 1 << 7;
const CTRL_RST: u32 = 1 << 26;
const CTRL_VME: u32 = 1 << 30;
const CTRL_PHY_RST: u32 = 1 << 31;
const STATUS_LU: u32 = 1 << 1;

/// Tanınan Intel aygıt kimlikleri.
const KIMLIKLER: &[u16] = &[
    0x100E, 0x100F, // 82540EM / 82545EM (QEMU "e1000")
    0x10D3, // 82574L (QEMU "e1000e")
    0x10EA, 0x10EB, 0x10EF, 0x10F0, // 82577/82578
    0x1502, 0x1503, // 82579LM / 82579V (Lifebook E751)
    0x153A, 0x153B, // I217-LM / I217-V
    0x155A, 0x1559, // I218-LM / I218-V
];

/// Yonga setine gömülü (PCH) MAC + ayrı PHY kullanan aygıtlar: ek başlatma adımları gerekir.
fn pch_mi(urun: u16) -> bool {
    matches!(urun, 0x10EA | 0x10EB | 0x10EF | 0x10F0 | 0x1502 | 0x1503 | 0x153A | 0x153B | 0x155A | 0x1559)
}

fn bekle(ms: u64) {
    let bitis = gorev::simdi_ms() + ms + 1;
    while gorev::simdi_ms() < bitis {
        core::hint::spin_loop();
    }
}

pub struct E1000 {
    mmio: u64,
    ofset: VirtAddr,
    rx_desc: *mut u8,
    tx_desc: *mut u8,
    rx_tampon: PhysAddr,
    tx_tampon: PhysAddr,
    rx_sira: usize,
    tx_sira: usize,
    pub mac: [u8; 6],
    pub donanim_mac: [u8; 6],
    pub baglanti: bool,
    pub urun: u16,
    /// MDIO üzerindeki PHY adresi (PCH ailesinde 1 ya da 2; kimlik okunarak bulunur).
    phy_adres: u32,
}

// Güvenlik: tek işlemcili, işbirlikçi çekirdek; aygıta yalnızca ağ yığınının kilidi altında erişilir (bkz. ag.rs).
unsafe impl Send for E1000 {}

impl E1000 {
    fn oku(&self, ofs: u64) -> u32 {
        unsafe { read_volatile((self.mmio + ofs) as *const u32) }
    }
    fn yaz(&self, ofs: u64, v: u32) {
        unsafe { write_volatile((self.mmio + ofs) as *mut u32, v) }
    }

    fn sifirla_bellek(&self, fiziksel: PhysAddr, bayt: usize) {
        let p = (self.ofset + fiziksel.as_u64()).as_mut_ptr::<u8>();
        unsafe { core::ptr::write_bytes(p, 0, bayt) };
    }

    /// e1000 ailesi aygıtını bulur ve kurar. Bulunamazsa ya da kurulamazsa None.
    pub fn baslat(esleyici: &mut impl Mapper<Size4KiB>, ayirici: &mut KareAyirici, ofset: VirtAddr) -> Option<E1000> {
        let aygit = *pci::tara().iter().find(|a| a.satici == 0x8086 && a.sinif == 0x02 && KIMLIKLER.contains(&a.urun))?;
        let dusuk = pci::bar(&aygit, 0);
        if dusuk & 1 != 0 {
            return None; // bellek BAR'ı bekleniyordu
        }
        let fiziksel = if (dusuk >> 1) & 3 == 2 {
            ((pci::bar(&aygit, 1) as u64) << 32) | (dusuk & !0xF) as u64
        } else {
            (dusuk & !0xF) as u64
        };
        if fiziksel == 0 {
            return None;
        }
        pci::komut_ekle(&aygit, 0x2 | 0x4); // bellek erişimi + veri yolu ana denetimi (DMA)

        // MMIO bölgesi: önbelleksiz eşleme (128 KiB)
        let bayraklar = PageTableFlags::PRESENT
            | PageTableFlags::WRITABLE
            | PageTableFlags::NO_CACHE
            | PageTableFlags::WRITE_THROUGH
            | PageTableFlags::NO_EXECUTE;
        for i in 0..MMIO_SAYFA {
            let sayfa = Page::<Size4KiB>::containing_address(VirtAddr::new(MMIO_SANAL + i * 4096));
            let kare = PhysFrame::<Size4KiB>::containing_address(PhysAddr::new(fiziksel + i * 4096));
            unsafe { esleyici.map_to(sayfa, kare, bayraklar, ayirici).ok()?.flush() };
        }

        Self::baslat_mmio(MMIO_SANAL, ofset, aygit.urun, ayirici)
    }

    /// Kayıt penceresi (`mmio`) eşlenmiş bir aygıtı kurar. Donanım sınama programı (`nicsina`) da bunu kullanır.
    pub fn baslat_mmio(mmio: u64, ofset: VirtAddr, urun: u16, ayirici: &mut KareAyirici) -> Option<E1000> {
        let mut ag = E1000 {
            mmio,
            ofset,
            rx_desc: core::ptr::null_mut(),
            tx_desc: core::ptr::null_mut(),
            rx_tampon: PhysAddr::new(0),
            tx_tampon: PhysAddr::new(0),
            rx_sira: 0,
            tx_sira: 0,
            mac: [0; 6],
            donanim_mac: [0; 6],
            baglanti: false,
            urun,
            phy_adres: 1,
        };

        // sıfırla: kesmeler kapalı, alma/gönderme kapalı, sonra aygıt sıfırlaması
        ag.yaz(IMC, 0xFFFF_FFFF);
        ag.yaz(RCTL, 0);
        ag.yaz(TCTL, 0x8);
        if pch_mi(ag.urun) {
            ag.pch_sifirla();
        } else {
            let ctrl = ag.oku(CTRL);
            ag.yaz(CTRL, ctrl | CTRL_RST);
            for _ in 0..2_000_000 {
                if ag.oku(CTRL) & CTRL_RST == 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            bekle(20);
        }
        ag.yaz(IMC, 0xFFFF_FFFF);
        let _ = ag.oku(ICR);

        // donanım MAC (yalnızca kayıt için okunur, KULLANILMAZ)
        let ral = ag.oku(RAL0);
        let rah = ag.oku(RAH0);
        ag.donanim_mac = [ral as u8, (ral >> 8) as u8, (ral >> 16) as u8, (ral >> 24) as u8, rah as u8, (rah >> 8) as u8];
        // Kimlik gizleme: rastgele, yerel yönetilen, tekil MAC
        let r = rng::u64().to_le_bytes();
        ag.mac = [(r[0] & 0xFC) | 0x02, r[1], r[2], r[3], r[4], r[5]];
        ag.yaz(RAL0, u32::from_le_bytes([ag.mac[0], ag.mac[1], ag.mac[2], ag.mac[3]]));
        ag.yaz(RAH0, (1 << 31) | u32::from(ag.mac[4]) | (u32::from(ag.mac[5]) << 8));
        for i in 0..128u64 {
            ag.yaz(MTA + i * 4, 0); // çok noktaya yayın filtre tablosu boş
        }

        // bağlantı: yazılımla yukarı al, otomatik hız algılama
        let ctrl = (ag.oku(CTRL) | CTRL_SLU | CTRL_ASDE) & !(CTRL_LRST | CTRL_ILOS | CTRL_PHY_RST | CTRL_VME);
        ag.yaz(CTRL, ctrl);

        // RX halkası
        let rx_sayfa = (RX_ADET * 16 + 4095) / 4096;
        let rx_halka = ayirici.bitisik(rx_sayfa)?;
        ag.sifirla_bellek(rx_halka, rx_sayfa * 4096);
        ag.rx_tampon = ayirici.bitisik(RX_ADET * TAMPON / 4096)?;
        ag.sifirla_bellek(ag.rx_tampon, RX_ADET * TAMPON);
        ag.rx_desc = (ofset + rx_halka.as_u64()).as_mut_ptr::<u8>();
        unsafe {
            for i in 0..RX_ADET {
                write_volatile(ag.rx_desc.add(i * 16) as *mut u64, ag.rx_tampon.as_u64() + (i * TAMPON) as u64);
            }
        }
        ag.yaz(RDBAL, rx_halka.as_u64() as u32);
        ag.yaz(RDBAH, (rx_halka.as_u64() >> 32) as u32);
        ag.yaz(RDLEN, (RX_ADET * 16) as u32);
        ag.yaz(RDH, 0);
        ag.yaz(RDT, 0);
        ag.yaz(RXDCTL, (1 << 25) | (1 << 24) | (1 << 16)); // kuyruk etkin, tanecik=tanım, geri yazma eşiği 1
        // RCTL: etkin | geniş yayın kabul | 2048 bayt tampon | CRC'yi at
        ag.yaz(RCTL, (1 << 1) | (1 << 15) | (1 << 26));
        ag.yaz(RDT, (RX_ADET - 1) as u32);

        // TX halkası
        let tx_sayfa = (TX_ADET * 16 + 4095) / 4096;
        let tx_halka = ayirici.bitisik(tx_sayfa)?;
        ag.sifirla_bellek(tx_halka, tx_sayfa * 4096);
        ag.tx_tampon = ayirici.bitisik(TX_ADET * TAMPON / 4096)?;
        ag.sifirla_bellek(ag.tx_tampon, TX_ADET * TAMPON);
        ag.tx_desc = (ofset + tx_halka.as_u64()).as_mut_ptr::<u8>();
        ag.yaz(TDBAL, tx_halka.as_u64() as u32);
        ag.yaz(TDBAH, (tx_halka.as_u64() >> 32) as u32);
        ag.yaz(TDLEN, (TX_ADET * 16) as u32);
        ag.yaz(TDH, 0);
        ag.yaz(TDT, 0);
        ag.yaz(TXDCTL, 0x0141_0000 | (1 << 25));
        ag.yaz(TIPG, 0x0060_200A);
        // TCTL: etkin | dolgu | çarpışma eşiği 15 | çarpışma mesafesi 63
        ag.yaz(TCTL, (1 << 1) | (1 << 3) | (0x0F << 4) | (0x3F << 12));

        ag.phy_bul();

        // bağlantı bekle (otomatik anlaşma birkaç saniye sürebilir)
        let bitis = gorev::simdi_ms() + 5_000;
        while gorev::simdi_ms() < bitis {
            if ag.oku(STATUS) & STATUS_LU != 0 {
                ag.baglanti = true;
                break;
            }
            core::hint::spin_loop();
        }
        if !ag.baglanti {
            // bağlantı yok: PHY güç kapalı/anlaşma durmuş olabilir; PHY'yi uyandır, otomatik anlaşmayı yeniden başlat, tekrar bekle
            ag.phy_uyandir();
            let bitis = gorev::simdi_ms() + 5_000;
            while gorev::simdi_ms() < bitis {
                if ag.oku(STATUS) & STATUS_LU != 0 {
                    ag.baglanti = true;
                    break;
                }
                core::hint::spin_loop();
            }
        }
        Some(ag)
    }

    /// PCH aygıtı sıfırlama: ME izin veriyorsa PHY de sıfırlanır.
    fn pch_sifirla(&self) {
        bekle(10);
        let mut izin = false;
        for _ in 0..30 {
            if self.oku(FWSM) & FWSM_RSPCIPHY != 0 {
                izin = true;
                break;
            }
            bekle(10);
        }
        let mut ctrl = self.oku(CTRL) | CTRL_RST;
        if izin {
            ctrl |= CTRL_PHY_RST;
        }
        let kilit = self.phy_kilit_al();
        self.yaz(CTRL, ctrl); // ardından hemen okuma YOK: sıfırlama sırasında okumak donanımı kilitleyebilir
        bekle(20);
        let f = self.oku(FEXTNVM3);
        self.yaz(FEXTNVM3, (f & !FEXTNVM3_SAYAC_MASKE) | FEXTNVM3_SAYAC_50MS);
        if kilit {
            self.phy_kilit_birak();
        }
        if izin {
            let bitis = gorev::simdi_ms() + 200;
            while self.oku(STATUS) & STATUS_LAN_INIT_DONE == 0 && gorev::simdi_ms() < bitis {
                core::hint::spin_loop();
            }
            self.yaz(STATUS, self.oku(STATUS) & !STATUS_LAN_INIT_DONE);
            bekle(10);
        }
    }

    /// PHY'yi adres 1 ve 2'de arar (geçerli kimlik döneni seçer).
    fn phy_adres_dene(&mut self) -> bool {
        if !self.phy_kilit_al() {
            return false;
        }
        let mut bulundu = false;
        for adres in [1, 2] {
            self.phy_adres = adres;
            if self.phy_oku(2).is_some_and(|id| id != 0 && id != 0xFFFF) {
                bulundu = true;
                break;
            }
        }
        if !bulundu {
            self.phy_adres = 1;
        }
        self.phy_kilit_birak();
        bulundu
    }

    /// Sürücünün yüklendiğini ME'ye bildirir ve PHY'ye erişilemiyorsa SMBus kipinden çıkarmayı dener.
    fn phy_bul(&mut self) {
        if !pch_mi(self.urun) {
            self.phy_adres_dene();
            return;
        }
        let e = self.oku(CTRL_EXT);
        self.yaz(CTRL_EXT, (e & !CTRL_EXT_FORCE_SMBUS) | CTRL_EXT_DRV_LOAD);
        bekle(10);
        if self.phy_adres_dene() {
            return;
        }
        // PHY yanıt vermiyor: ME yoksa ve sıfırlamaya izin varsa PHY'nin güç hattını yeniden çevir (LANPHYPC)
        let fwsm = self.oku(FWSM);
        if fwsm & FWSM_FW_VALID == 0 && fwsm & FWSM_RSPCIPHY != 0 {
            let f = self.oku(FEXTNVM3);
            self.yaz(FEXTNVM3, (f & !FEXTNVM3_SAYAC_MASKE) | FEXTNVM3_SAYAC_50MS);
            let c = self.oku(CTRL);
            self.yaz(CTRL, (c | CTRL_LANPHYPC_OVERRIDE) & !CTRL_LANPHYPC_VALUE);
            let _ = self.oku(STATUS);
            bekle(1);
            self.yaz(CTRL, self.oku(CTRL) & !CTRL_LANPHYPC_OVERRIDE);
            let _ = self.oku(STATUS);
            bekle(50);
            self.phy_adres_dene();
        }
    }

    /// Canlı bağlantı durumu: (bağlantı var, hız Mb/s, tam çift yönlü).
    pub fn canli_baglanti(&self) -> (bool, u32, bool) {
        let s = self.oku(STATUS);
        let hiz = match (s >> 6) & 3 {
            0 => 10,
            1 => 100,
            _ => 1000,
        };
        (s & STATUS_LU != 0, hiz, s & 1 != 0)
    }

    /// PHY yazmacı okur (MDIC). ICH/PCH ailesinde yazılım bayrağı (EXTCNF_CTRL.SWFLAG) alınmış olmalıdır.
    fn phy_oku(&self, reg: u32) -> Option<u16> {
        self.yaz(MDIC, (reg << 16) | (self.phy_adres << 21) | (2 << 26));
        let bitis = gorev::simdi_ms() + 20;
        while gorev::simdi_ms() < bitis {
            let v = self.oku(MDIC);
            if v & (1 << 28) != 0 {
                return if v & (1 << 30) != 0 { None } else { Some(v as u16) };
            }
            core::hint::spin_loop();
        }
        None
    }

    fn phy_yaz(&self, reg: u32, deger: u16) -> bool {
        self.yaz(MDIC, deger as u32 | (reg << 16) | (self.phy_adres << 21) | (1 << 26));
        let bitis = gorev::simdi_ms() + 20;
        while gorev::simdi_ms() < bitis {
            let v = self.oku(MDIC);
            if v & (1 << 28) != 0 {
                return v & (1 << 30) == 0;
            }
            core::hint::spin_loop();
        }
        false
    }

    fn phy_kilit_al(&self) -> bool {
        let c = self.oku(EXTCNF_CTRL);
        self.yaz(EXTCNF_CTRL, c | 0x20);
        let bitis = gorev::simdi_ms() + 1000;
        while gorev::simdi_ms() < bitis {
            if self.oku(EXTCNF_CTRL) & 0x20 != 0 {
                return true;
            }
            core::hint::spin_loop();
        }
        false
    }

    fn phy_kilit_birak(&self) {
        let c = self.oku(EXTCNF_CTRL);
        self.yaz(EXTCNF_CTRL, c & !0x20);
    }

    /// PHY güç kapatma bitini temizler ve otomatik anlaşmayı yeniden başlatır (bağlantı kurulamadığında bir kez denenir).
    fn phy_uyandir(&self) {
        if !self.phy_kilit_al() {
            return;
        }
        if let Some(ctl) = self.phy_oku(0) {
            let yeni = (ctl & !(1 << 11)) | (1 << 12) | (1 << 9); // güç açık, otomatik anlaşma etkin, yeniden başlat
            let _ = self.phy_yaz(0, yeni);
        }
        self.phy_kilit_birak();
    }

    /// İnsan okur tanılama: gerçek donanımda "bağlantı yok" sorununu fotoğraftan teşhis edebilmek için.
    pub fn tanilama(&self) -> alloc::string::String {
        use alloc::format;
        let (lu, hiz, fd) = self.canli_baglanti();
        let mut s = format!(
            "Ağ kartı: Intel 8086:{:04x}  STATUS={:#010x} CTRL={:#010x}  bağlantı: {}{}",
            self.urun,
            self.oku(STATUS),
            self.oku(CTRL),
            if lu { "VAR" } else { "YOK" },
            if lu { format!(", {} Mb/s, {} çift yönlü", hiz, if fd { "tam" } else { "yarım" }) } else { alloc::string::String::new() },
        );
        if pch_mi(self.urun) {
            s.push_str(&format!("\nPCH: FWSM={:#010x} CTRL_EXT={:#010x} PHY adresi {}", self.oku(FWSM), self.oku(CTRL_EXT), self.phy_adres));
        }
        if self.phy_kilit_al() {
            let id1 = self.phy_oku(2);
            let id2 = self.phy_oku(3);
            let ctl = self.phy_oku(0);
            let dur = self.phy_oku(1);
            self.phy_kilit_birak();
            match (id1, id2, ctl, dur) {
                (Some(a), Some(b), Some(c), Some(d)) => {
                    s.push_str(&format!(
                        "\nPHY: kimlik {:04x}:{:04x} ctl={:#06x} durum={:#06x} (güç kapalı: {}, otomatik anlaşma tamam: {}, bağlantı biti: {})",
                        a, b, c, d,
                        if c & (1 << 11) != 0 { "EVET" } else { "hayır" },
                        if d & (1 << 5) != 0 { "evet" } else { "hayır" },
                        if d & (1 << 2) != 0 { "var" } else { "yok" },
                    ));
                    if !lu {
                        s.push_str("\nİpucu: kablo/anahtar portu/ışıklar; bağlantı yoksa bu iki satırı fotoğraflayıp gönderin.");
                    }
                }
                _ => s.push_str("\nPHY: MDIC okunamadı (sürücü bu PHY'ye erişemiyor)."),
            }
        } else {
            s.push_str("\nPHY: yazılım bayrağı alınamadı (üretici yazılımı/ME PHY'yi kullanıyor olabilir).");
        }
        s
    }

    /// Alınmış bir çerçeve varsa döndürür ve tamponu aygıta geri verir.
    pub fn al(&mut self) -> Option<Vec<u8>> {
        unsafe {
            let sira = self.rx_sira;
            let d = self.rx_desc.add(sira * 16);
            let durum = read_volatile(d.add(12));
            if durum & 1 == 0 {
                return None;
            }
            fence(Ordering::Acquire);
            let uzunluk = read_volatile(d.add(8) as *const u16) as usize;
            let hata = read_volatile(d.add(13));
            let tampon = (self.ofset + self.rx_tampon.as_u64() + (sira * TAMPON) as u64).as_ptr::<u8>();
            let cerceve = if durum & 2 != 0 && hata == 0 && uzunluk > 0 && uzunluk <= TAMPON {
                core::slice::from_raw_parts(tampon, uzunluk).to_vec()
            } else {
                Vec::new()
            };
            write_volatile(d.add(12), 0);
            fence(Ordering::SeqCst);
            self.yaz(RDT, sira as u32);
            self.rx_sira = (sira + 1) % RX_ADET;
            if cerceve.is_empty() { None } else { Some(cerceve) }
        }
    }

    /// HAM gönderim: filtreleme YAPMAZ; yalnızca `ag::Ag::gonder` (çıkış filtresinden sonra) çağırmalıdır.
    pub(crate) fn gonder_ham(&mut self, cerceve: &[u8]) {
        if cerceve.is_empty() || cerceve.len() > TAMPON {
            return;
        }
        unsafe {
            let i = self.tx_sira;
            let tampon = (self.ofset + self.tx_tampon.as_u64() + (i * TAMPON) as u64).as_mut_ptr::<u8>();
            core::ptr::copy_nonoverlapping(cerceve.as_ptr(), tampon, cerceve.len());
            let d = self.tx_desc.add(i * 16);
            write_volatile(d as *mut u64, self.tx_tampon.as_u64() + (i * TAMPON) as u64);
            write_volatile(d.add(8) as *mut u16, cerceve.len() as u16);
            write_volatile(d.add(10), 0); // cso
            write_volatile(d.add(11), 0x0B); // EOP | IFCS | RS
            write_volatile(d.add(12), 0); // durum
            fence(Ordering::SeqCst);
            self.tx_sira = (i + 1) % TX_ADET;
            self.yaz(TDT, self.tx_sira as u32);
            for _ in 0..5_000_000 {
                if read_volatile(d.add(12)) & 1 != 0 {
                    break;
                }
                core::hint::spin_loop();
            }
        }
    }
}
