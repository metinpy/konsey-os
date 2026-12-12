//! virtio-net sürücüsü (eski/"legacy" G/Ç portu arayüzü, yoklama ile).
//! Anonimlik (SARTNAME G4): aygıtın donanım MAC adresi KULLANILMAZ; her açılışta yeni rastgele,
//! yerel yönetilen bir MAC üretilir ve tüm çerçeveler bununla gönderilir.
use crate::{bellek::KareAyirici, pci, rng};
use alloc::vec;
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{fence, Ordering};
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::time::Instant;
use x86_64::instructions::port::Port;
use x86_64::structures::paging::{Mapper, Size4KiB};
use x86_64::{PhysAddr, VirtAddr};

const RX_ADET: usize = 16;
const TX_ADET: usize = 4;
const TAMPON: usize = 2048;
const BASLIK: usize = 10; // virtio_net_hdr (birleştirme özelliği olmadan)

const KAYIT_ZELLIK: u16 = 0x00;
const KAYIT_ISTEMCI_ZELLIK: u16 = 0x04;
const KAYIT_KUYRUK_ADRES: u16 = 0x08;
const KAYIT_KUYRUK_BOYUT: u16 = 0x0C;
const KAYIT_KUYRUK_SEC: u16 = 0x0E;
const KAYIT_KUYRUK_BILDIR: u16 = 0x10;
const KAYIT_DURUM: u16 = 0x12;
const KAYIT_MAC: u16 = 0x14;

const DURUM_ACK: u8 = 1;
const DURUM_SURUCU: u8 = 2;
const DURUM_SURUCU_TAMAM: u8 = 4;
const ZELLIK_MAC: u32 = 1 << 5;

#[repr(C)]
#[derive(Clone, Copy)]
struct Tanim {
    adres: u64,
    uzunluk: u32,
    bayrak: u16,
    sonraki: u16,
}
const TANIM_YAZILABILIR: u16 = 2;

struct Kuyruk {
    boyut: u16,
    tanim: *mut Tanim,
    uygun: *mut u8,    // flags u16 @0, idx u16 @2, ring u16[] @4
    kullanilan: *mut u8, // flags u16 @0, idx u16 @2, ring {id u32, len u32}[] @4
    son_gorulen: u16,
}

pub struct VirtioAg {
    io: u16,
    ofset: VirtAddr,
    rx: Kuyruk,
    tx: Kuyruk,
    rx_tampon: PhysAddr,
    tx_tampon: PhysAddr,
    pub mac: [u8; 6],
    pub donanim_mac: [u8; 6],
}

// Güvenlik: çekirdek tek işlemcili ve işbirlikçi çalışır; aygıta yalnızca ağ yığınının kilidi altında,
// kesme işleyicilerinden bağımsız olarak erişilir. Ham işaretçiler bu yüzden iş parçacıkları arası
// taşınabilir sayılır. Çok işlemcili (SMP) desteğe geçilirse bu varsayım yeniden gözden geçirilmeli.
unsafe impl Send for VirtioAg {}

fn yukari_yuvarla(x: usize, kat: usize) -> usize {
    (x + kat - 1) / kat * kat
}

impl VirtioAg {
    fn o8(&self, ofs: u16) -> u8 {
        unsafe { Port::<u8>::new(self.io + ofs).read() }
    }
    fn y8(&self, ofs: u16, v: u8) {
        unsafe { Port::<u8>::new(self.io + ofs).write(v) }
    }
    fn o16(&self, ofs: u16) -> u16 {
        unsafe { Port::<u16>::new(self.io + ofs).read() }
    }
    fn y16(&self, ofs: u16, v: u16) {
        unsafe { Port::<u16>::new(self.io + ofs).write(v) }
    }
    fn o32(&self, ofs: u16) -> u32 {
        unsafe { Port::<u32>::new(self.io + ofs).read() }
    }
    fn y32(&self, ofs: u16, v: u32) {
        unsafe { Port::<u32>::new(self.io + ofs).write(v) }
    }

    fn bildir(&self, kuyruk_no: u16) {
        fence(Ordering::SeqCst);
        self.y16(KAYIT_KUYRUK_BILDIR, kuyruk_no);
    }

    /// virtio-net aygıtını bulur ve kurar. Bulunamazsa None.
    pub fn baslat(ayirici: &mut KareAyirici, ofset: VirtAddr) -> Option<VirtioAg> {
        let aygit = *pci::tara()
            .iter()
            .find(|a| a.satici == 0x1AF4 && a.urun == 0x1000)?;
        let bar0 = pci::bar(&aygit, 0);
        if bar0 & 1 == 0 {
            return None; // G/Ç BAR'ı bekleniyordu
        }
        let io = (bar0 & !3) as u16;
        pci::komut_ekle(&aygit, 0x1 | 0x4); // G/Ç + DMA (veri yolu ana denetimi)

        let mut ag = VirtioAg {
            io,
            ofset,
            rx: Kuyruk { boyut: 0, tanim: core::ptr::null_mut(), uygun: core::ptr::null_mut(), kullanilan: core::ptr::null_mut(), son_gorulen: 0 },
            tx: Kuyruk { boyut: 0, tanim: core::ptr::null_mut(), uygun: core::ptr::null_mut(), kullanilan: core::ptr::null_mut(), son_gorulen: 0 },
            rx_tampon: PhysAddr::new(0),
            tx_tampon: PhysAddr::new(0),
            mac: [0; 6],
            donanim_mac: [0; 6],
        };

        ag.y8(KAYIT_DURUM, 0); // sıfırla
        ag.y8(KAYIT_DURUM, DURUM_ACK);
        ag.y8(KAYIT_DURUM, DURUM_ACK | DURUM_SURUCU);
        let zellik = ag.o32(KAYIT_ZELLIK);
        ag.y32(KAYIT_ISTEMCI_ZELLIK, zellik & ZELLIK_MAC); // yalnızca MAC okuma özelliği

        for i in 0..6 {
            ag.donanim_mac[i] = ag.o8(KAYIT_MAC + i as u16);
        }
        // Kimlik gizleme: donanım MAC'i yerine rastgele, yerel yönetilen, tekil MAC.
        let r = rng::u64().to_le_bytes();
        ag.mac = [(r[0] & 0xFC) | 0x02, r[1], r[2], r[3], r[4], r[5]];

        ag.rx = ag.kuyruk_kur(ayirici, 0)?;
        ag.tx = ag.kuyruk_kur(ayirici, 1)?;

        // Tamponlar: RX_ADET + TX_ADET adet 2048 baytlık blok (sırayla bitişik)
        ag.rx_tampon = ayirici.bitisik(RX_ADET * TAMPON / 4096)?;
        ag.tx_tampon = ayirici.bitisik(TX_ADET * TAMPON / 4096)?;
        ag.sifirla_bellek(ag.rx_tampon, RX_ADET * TAMPON);
        ag.sifirla_bellek(ag.tx_tampon, TX_ADET * TAMPON);

        // RX: tüm tamponları aygıta ver
        unsafe {
            for i in 0..RX_ADET {
                *ag.rx.tanim.add(i) = Tanim {
                    adres: ag.rx_tampon.as_u64() + (i * TAMPON) as u64,
                    uzunluk: TAMPON as u32,
                    bayrak: TANIM_YAZILABILIR,
                    sonraki: 0,
                };
                write_volatile((ag.rx.uygun.add(4) as *mut u16).add(i), i as u16);
            }
            fence(Ordering::SeqCst);
            write_volatile(ag.rx.uygun.add(2) as *mut u16, RX_ADET as u16);
        }
        ag.y8(KAYIT_DURUM, DURUM_ACK | DURUM_SURUCU | DURUM_SURUCU_TAMAM);
        ag.bildir(0);
        Some(ag)
    }

    fn sifirla_bellek(&self, fiziksel: PhysAddr, bayt: usize) {
        let p = (self.ofset + fiziksel.as_u64()).as_mut_ptr::<u8>();
        unsafe { core::ptr::write_bytes(p, 0, bayt) };
    }

    fn kuyruk_kur(&mut self, ayirici: &mut KareAyirici, no: u16) -> Option<Kuyruk> {
        self.y16(KAYIT_KUYRUK_SEC, no);
        let boyut = self.o16(KAYIT_KUYRUK_BOYUT);
        if boyut == 0 {
            return None;
        }
        let n = boyut as usize;
        let uygun_ofs = 16 * n;
        let kullanilan_ofs = yukari_yuvarla(uygun_ofs + 6 + 2 * n, 4096);
        let toplam = yukari_yuvarla(kullanilan_ofs + 6 + 8 * n, 4096);
        let taban = ayirici.bitisik(toplam / 4096)?;
        self.sifirla_bellek(taban, toplam);
        let sanal = (self.ofset + taban.as_u64()).as_mut_ptr::<u8>();
        self.y32(KAYIT_KUYRUK_ADRES, (taban.as_u64() >> 12) as u32);
        Some(Kuyruk {
            boyut,
            tanim: sanal as *mut Tanim,
            uygun: unsafe { sanal.add(uygun_ofs) },
            kullanilan: unsafe { sanal.add(kullanilan_ofs) },
            son_gorulen: 0,
        })
    }

    /// Alınmış bir çerçeve varsa döndürür ve tamponu aygıta geri verir.
    pub fn al(&mut self) -> Option<Vec<u8>> {
        unsafe {
            let used_idx = read_volatile(self.rx.kullanilan.add(2) as *const u16);
            fence(Ordering::Acquire);
            if used_idx == self.rx.son_gorulen {
                return None;
            }
            let sira = (self.rx.son_gorulen % self.rx.boyut) as usize;
            let kayit = self.rx.kullanilan.add(4 + 8 * sira);
            let id = read_volatile(kayit as *const u32) as usize;
            let uzunluk = read_volatile(kayit.add(4) as *const u32) as usize;
            self.rx.son_gorulen = self.rx.son_gorulen.wrapping_add(1);

            let tampon = (self.ofset + self.rx_tampon.as_u64() + (id * TAMPON) as u64).as_ptr::<u8>();
            let cerceve = if uzunluk > BASLIK && uzunluk <= TAMPON {
                core::slice::from_raw_parts(tampon.add(BASLIK), uzunluk - BASLIK).to_vec()
            } else {
                Vec::new()
            };

            // tamponu yeniden ver
            let a_idx = read_volatile(self.rx.uygun.add(2) as *const u16);
            write_volatile((self.rx.uygun.add(4) as *mut u16).add((a_idx % self.rx.boyut) as usize), id as u16);
            fence(Ordering::SeqCst);
            write_volatile(self.rx.uygun.add(2) as *mut u16, a_idx.wrapping_add(1));
            self.bildir(0);
            if cerceve.is_empty() { None } else { Some(cerceve) }
        }
    }

    /// HAM gönderim (filtreleme YAPMAZ): yalnızca `Ag::gonder` çağırmalıdır. Aygıt tamamlayana kadar yoklar.
    pub(crate) fn gonder_ham(&mut self, cerceve: &[u8]) {
        if cerceve.len() + BASLIK > TAMPON {
            return;
        }
        unsafe {
            let tampon = (self.ofset + self.tx_tampon.as_u64()).as_mut_ptr::<u8>();
            core::ptr::write_bytes(tampon, 0, BASLIK);
            core::ptr::copy_nonoverlapping(cerceve.as_ptr(), tampon.add(BASLIK), cerceve.len());
            *self.tx.tanim = Tanim {
                adres: self.tx_tampon.as_u64(),
                uzunluk: (BASLIK + cerceve.len()) as u32,
                bayrak: 0,
                sonraki: 0,
            };
            let a_idx = read_volatile(self.tx.uygun.add(2) as *const u16);
            write_volatile((self.tx.uygun.add(4) as *mut u16).add((a_idx % self.tx.boyut) as usize), 0);
            fence(Ordering::SeqCst);
            write_volatile(self.tx.uygun.add(2) as *mut u16, a_idx.wrapping_add(1));
            self.bildir(1);

            let hedef = self.tx.son_gorulen.wrapping_add(1);
            for _ in 0..5_000_000 {
                if read_volatile(self.tx.kullanilan.add(2) as *const u16) == hedef {
                    break;
                }
                core::hint::spin_loop();
            }
            self.tx.son_gorulen = hedef;
        }
    }
}


// ---- ağ aygıtı soyutlaması

/// Ağ aygıtı: virtio-net (sanal makine) ya da Intel e1000 ailesi (gerçek donanım). TÜM çıkış çerçeveleri `gonder`
/// içindeki çıkış filtresinden geçer (T6 tek çıkış noktası); sürücülerin ham gönderimi dışarıya açık değildir.
pub enum Ag {
    Virtio(VirtioAg),
    E1000(crate::e1000::E1000),
}

impl Ag {
    /// Önce virtio-net, yoksa e1000 ailesi aranır.
    pub fn baslat(esleyici: &mut impl Mapper<Size4KiB>, ayirici: &mut KareAyirici, ofset: VirtAddr) -> Option<Ag> {
        if let Some(v) = VirtioAg::baslat(ayirici, ofset) {
            return Some(Ag::Virtio(v));
        }
        crate::e1000::E1000::baslat(esleyici, ayirici, ofset).map(Ag::E1000)
    }

    pub fn mac(&self) -> [u8; 6] {
        match self {
            Ag::Virtio(v) => v.mac,
            Ag::E1000(e) => e.mac,
        }
    }

    pub fn ad(&self) -> &'static str {
        match self {
            Ag::Virtio(_) => "virtio-net",
            Ag::E1000(_) => "Intel e1000 ailesi",
        }
    }

    /// Fiziksel bağlantı (kablo/anlaşma) var mı? virtio için her zaman evet.
    pub fn baglanti_var(&self) -> bool {
        match self {
            Ag::Virtio(_) => true,
            Ag::E1000(e) => e.baglanti,
        }
    }

    /// Canlı bağlantı durumu (kablo sonradan takılırsa da doğru). virtio için hep var.
    pub fn canli_baglanti(&self) -> bool {
        match self {
            Ag::Virtio(_) => true,
            Ag::E1000(e) => e.canli_baglanti().0,
        }
    }

    /// Tanılama metni (birden çok satır).
    pub fn tanilama(&self) -> alloc::string::String {
        match self {
            Ag::Virtio(_) => alloc::string::String::from("Ağ kartı: virtio-net (sanal), bağlantı her zaman var."),
            Ag::E1000(e) => e.tanilama(),
        }
    }

    pub fn al(&mut self) -> Option<Vec<u8>> {
        match self {
            Ag::Virtio(v) => v.al(),
            Ag::E1000(e) => e.al(),
        }
    }

    #[cfg(feature = "rapor")]
    pub(crate) fn suzgecsiz_gonder(&mut self, cerceve: &[u8]) {
        match self {
            Ag::Virtio(v) => v.gonder_ham(cerceve),
            Ag::E1000(e) => e.gonder_ham(cerceve),
        }
    }

    /// TEK ÇIKIŞ NOKTASI (T6): çıkış filtresinden geçemeyen çerçeve cihaza HİÇ verilmez.
    pub fn gonder(&mut self, cerceve: &[u8]) {
        if !crate::cikis::filtre(cerceve) {
            return;
        }
        match self {
            Ag::Virtio(v) => v.gonder_ham(cerceve),
            Ag::E1000(e) => e.gonder_ham(cerceve),
        }
    }
}

// ---- smoltcp bağlantısı

pub struct AlmaJetonu(Vec<u8>);
pub struct GondermeJetonu<'a>(&'a mut Ag);

impl RxToken for AlmaJetonu {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.0)
    }
}

impl<'a> TxToken for GondermeJetonu<'a> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, uzunluk: usize, f: F) -> R {
        let mut tampon = vec![0u8; uzunluk];
        let sonuc = f(&mut tampon);
        self.0.gonder(&tampon);
        sonuc
    }
}

impl Device for Ag {
    type RxToken<'a> = AlmaJetonu;
    type TxToken<'a> = GondermeJetonu<'a>;

    fn receive(&mut self, _t: Instant) -> Option<(AlmaJetonu, GondermeJetonu<'_>)> {
        let cerceve = self.al()?;
        Some((AlmaJetonu(cerceve), GondermeJetonu(self)))
    }

    fn transmit(&mut self, _t: Instant) -> Option<GondermeJetonu<'_>> {
        Some(GondermeJetonu(self))
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut c = DeviceCapabilities::default();
        c.medium = Medium::Ethernet;
        c.max_transmission_unit = 1514;
        c
    }
}
