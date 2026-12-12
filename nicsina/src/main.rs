//! KonseyOS e1000 sürücüsünü Linux kullanıcı alanında GERÇEK kartta sınar (yalnızca IOMMU'suz makine, canlı sistem).
//! Kart önceden e1000e'den ayrılmış olmalı. `e1000.rs` çekirdektekiyle AYNI dosyadır; yalnızca ortam taklit edilir.
#![allow(dead_code)]
#[path = "../../kernel/src/e1000.rs"]
mod e1000;

mod bellek {
    use x86_64::PhysAddr;
    /// Tek bir 2 MiB'lik büyük sayfadan (fiziksel olarak bitişik) kare dağıtır.
    pub struct KareAyirici {
        pub sonraki: u64,
        pub son: u64,
    }
    impl KareAyirici {
        pub fn bitisik(&mut self, adet: usize) -> Option<PhysAddr> {
            let p = self.sonraki;
            let yeni = p + adet as u64 * 4096;
            if yeni > self.son {
                return None;
            }
            self.sonraki = yeni;
            Some(PhysAddr::new(p))
        }
    }
    unsafe impl x86_64::structures::paging::FrameAllocator<x86_64::structures::paging::Size4KiB> for KareAyirici {
        fn allocate_frame(&mut self) -> Option<x86_64::structures::paging::PhysFrame> {
            None
        }
    }
}

mod gorev {
    use std::sync::OnceLock;
    use std::time::Instant;
    static BAS: OnceLock<Instant> = OnceLock::new();
    pub fn simdi_ms() -> u64 {
        BAS.get_or_init(Instant::now).elapsed().as_millis() as u64
    }
}

mod rng {
    pub fn u64() -> u64 {
        let mut b = [0u8; 8];
        std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom").unwrap(), &mut b).unwrap();
        u64::from_le_bytes(b)
    }
}

mod pci {
    #[derive(Clone, Copy)]
    pub struct Aygit {
        pub satici: u16,
        pub urun: u16,
        pub sinif: u8,
    }
    pub fn tara() -> Vec<Aygit> {
        Vec::new()
    }
    pub fn bar(_: &Aygit, _: u8) -> u32 {
        0
    }
    pub fn komut_ekle(_: &Aygit, _: u16) {}
}

extern crate alloc;

use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;

extern "C" {
    fn mmap(adr: *mut u8, uz: usize, prot: i32, bayrak: i32, fd: i32, ofs: i64) -> *mut u8;
    fn mlock(adr: *const u8, uz: usize) -> i32;
}

const AYGIT: &str = "/sys/bus/pci/devices/0000:00:19.0";
const BUYUK: usize = 2 * 1024 * 1024;

/// Program hangi yoldan çıkarsa çıksın: alma/gönderme durur, veri yolu ana denetimi kapanır (DMA kesilir).
struct Kapat(*mut u8);

impl Drop for Kapat {
    fn drop(&mut self) {
        unsafe {
            std::ptr::write_volatile(self.0.add(0x100) as *mut u32, 0); // RCTL
            std::ptr::write_volatile(self.0.add(0x400) as *mut u32, 0); // TCTL
        }
        if let Ok(mut cfg) = std::fs::OpenOptions::new().read(true).write(true).open(format!("{AYGIT}/config")) {
            let mut k = [0u8; 6];
            if cfg.read_exact(&mut k).is_ok() {
                let komut = u16::from_le_bytes([k[4], k[5]]) & !0x4;
                let _ = cfg.seek(SeekFrom::Start(4));
                let _ = cfg.write_all(&komut.to_le_bytes());
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        println!("DMA kapatıldı");
    }
}

fn fiziksel_adres(sanal: u64) -> u64 {
    let mut f = std::fs::File::open("/proc/self/pagemap").expect("pagemap");
    f.seek(SeekFrom::Start(sanal / 4096 * 8)).unwrap();
    let mut b = [0u8; 8];
    f.read_exact(&mut b).unwrap();
    let g = u64::from_le_bytes(b);
    assert!(g & (1 << 63) != 0, "sayfa bellekte değil");
    let pfn = g & ((1 << 55) - 1);
    assert!(pfn != 0, "fiziksel adres okunamadı (root gerekir)");
    pfn * 4096 + sanal % 4096
}

fn dhcp_kesfet(mac: [u8; 6], xid: u32) -> Vec<u8> {
    let mut d = vec![0u8; 240];
    d[0] = 1;
    d[1] = 1;
    d[2] = 6;
    d[4..8].copy_from_slice(&xid.to_be_bytes());
    d[10] = 0x80; // yayınla yanıtla
    d[28..34].copy_from_slice(&mac);
    d[236..240].copy_from_slice(&[99, 130, 83, 99]);
    d.extend_from_slice(&[53, 1, 1, 55, 3, 1, 3, 6, 255]);
    let udp_uz = 8 + d.len();
    let mut ip = vec![0x45, 0, 0, 0, 0, 0, 0, 0, 64, 17, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255];
    ip[2..4].copy_from_slice(&((20 + udp_uz) as u16).to_be_bytes());
    let mut t: u32 = ip.chunks(2).map(|c| u32::from(u16::from_be_bytes([c[0], c[1]]))).sum();
    while t >> 16 != 0 {
        t = (t & 0xFFFF) + (t >> 16);
    }
    ip[10..12].copy_from_slice(&(!(t as u16)).to_be_bytes());
    let mut c = vec![0xFF; 6];
    c.extend_from_slice(&mac);
    c.extend_from_slice(&[8, 0]);
    c.extend(ip);
    c.extend_from_slice(&[0, 68, 0, 67]);
    c.extend_from_slice(&(udp_uz as u16).to_be_bytes());
    c.extend_from_slice(&[0, 0]);
    c.extend(d);
    while c.len() < 60 {
        c.push(0);
    }
    c
}

fn main() {
    // veri yolu ana denetimi + bellek erişimi (yapılandırma alanı, komut yazmacı)
    let mut cfg = std::fs::OpenOptions::new().read(true).write(true).open(format!("{AYGIT}/config")).expect("config");
    let mut k = [0u8; 8];
    cfg.read_exact(&mut k).unwrap();
    let urun = u16::from_le_bytes([k[2], k[3]]);
    let komut = u16::from_le_bytes([k[4], k[5]]) | 0x6;
    cfg.seek(SeekFrom::Start(4)).unwrap();
    cfg.write_all(&komut.to_le_bytes()).unwrap();
    println!("aygıt 8086:{urun:04x}, komut={komut:#06x}");

    let r = std::fs::OpenOptions::new().read(true).write(true).open(format!("{AYGIT}/resource0")).expect("resource0");
    let mmio = unsafe { mmap(std::ptr::null_mut(), 128 * 1024, 3, 1, r.as_raw_fd(), 0) };
    assert!(mmio as isize != -1, "BAR eşlenemedi");
    // MAP_PRIVATE | MAP_ANONYMOUS | MAP_HUGETLB | MAP_POPULATE
    let dma = unsafe { mmap(std::ptr::null_mut(), BUYUK, 3, 0x02 | 0x20 | 0x40000 | 0x8000, -1, 0) };
    assert!(dma as isize != -1, "büyük sayfa ayrılamadı");
    unsafe {
        mlock(dma, BUYUK);
        std::ptr::write_bytes(dma, 0, BUYUK);
    }
    let _kapat = Kapat(mmio);
    let fiz = fiziksel_adres(dma as u64);
    println!("DMA tamponu fiziksel {fiz:#x}");
    let ofset = x86_64::VirtAddr::new(dma as u64 - fiz);
    let mut ayirici = bellek::KareAyirici { sonraki: fiz, son: fiz + BUYUK as u64 };

    let t0 = gorev::simdi_ms();
    let Some(mut ag) = e1000::E1000::baslat_mmio(mmio as u64, ofset, urun, &mut ayirici) else {
        println!("SONUÇ: sürücü kartı kuramadı");
        return;
    };
    println!("kurulum {} ms; bağlantı: {:?}", gorev::simdi_ms() - t0, ag.canli_baglanti());
    println!("{}", ag.tanilama());

    let xid = rng::u64() as u32;
    let mut gelen = 0u32;
    let mut yanit = None;
    for deneme in 0..5 {
        ag.gonder_ham(&dhcp_kesfet(ag.mac, xid));
        let bitis = gorev::simdi_ms() + 3000;
        while gorev::simdi_ms() < bitis {
            if let Some(c) = ag.al() {
                gelen += 1;
                // UDP 67 -> 68, BOOTP yanıtı, bizim xid
                if c.len() > 282 && c[12..14] == [8, 0] && c[23] == 17 && c[34..38] == [0, 67, 0, 68] && c[42] == 2 && c[46..50] == xid.to_be_bytes() {
                    yanit = Some([c[58], c[59], c[60], c[61]]);
                    break;
                }
            }
        }
        if yanit.is_some() {
            break;
        }
        println!("DHCP denemesi {} yanıtsız (alınan çerçeve: {gelen})", deneme + 1);
    }
    match yanit {
        Some(ip) => println!("SONUÇ: ÇALIŞTI. DHCP teklifi {}.{}.{}.{}; alınan çerçeve {gelen}", ip[0], ip[1], ip[2], ip[3]),
        None => println!("SONUÇ: DHCP yanıtı yok; alınan çerçeve {gelen}"),
    }
    println!("{}", ag.tanilama());
}
