//! Bellek yönetimi: sayfa tablosu erişimi, fiziksel kare ayırıcı, çekirdek yığını (heap).
//! Anonimlik (SARTNAME G6): serbest bırakılan her bellek bloğu hemen SIFIRLANIR; böylece
//! bir sürecin verisi, bellek yeniden kullanılsa ya da bellek dökümü alınsa bile geride kalmaz.
use bootloader_api::info::{MemoryRegionKind, MemoryRegions};
use core::alloc::{GlobalAlloc, Layout};
use linked_list_allocator::LockedHeap;
use x86_64::registers::control::Cr3;
use x86_64::structures::paging::mapper::MapToError;
use x86_64::structures::paging::{
    FrameAllocator, Mapper, OffsetPageTable, Page, PageTable, PageTableFlags, PhysFrame, Size4KiB,
};
use x86_64::{PhysAddr, VirtAddr};

pub const YIGIN_BASI: usize = 0x_4444_4444_0000;
/// Yığın, kullanılabilir belleğin yarısıdır; bu sınırlar içinde (büyük pay video kareleri ve dosyası içindir).
const YIGIN_EN_AZ: usize = 32 * 1024 * 1024;
const YIGIN_EN_COK: usize = 192 * 1024 * 1024;
static YIGIN_BOYU: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

pub fn yigin_boyu() -> usize {
    YIGIN_BOYU.load(core::sync::atomic::Ordering::Relaxed)
}

/// Serbest bırakılan belleği sıfırlayan genel ayırıcı.
pub struct SifirlayanAyirici(LockedHeap);

unsafe impl GlobalAlloc for SifirlayanAyirici {
    unsafe fn alloc(&self, yerlesim: Layout) -> *mut u8 {
        self.0.alloc(yerlesim)
    }

    unsafe fn dealloc(&self, isaretci: *mut u8, yerlesim: Layout) {
        // Sıfırlama, ayırıcıya geri verilmeden ÖNCE yapılır. Toplu yazma (bayt bayt yazmaktan çok daha hızlı); ardından
        // gelen boş asm bloğu belleği "okuyor" sayıldığı için derleyici bu yazmayı ölü depo diye atamaz.
        core::ptr::write_bytes(isaretci, 0, yerlesim.size());
        core::arch::asm!("/* {0} */", in(reg) isaretci, options(nostack, preserves_flags));
        self.0.dealloc(isaretci, yerlesim)
    }
}

#[global_allocator]
static AYIRICI: SifirlayanAyirici = SifirlayanAyirici(LockedHeap::empty());

/// Kapanış: TÜM çekirdek yığınını (anahtarlar, uzlaşı, sayfa metinleri...) sıfırlar. Bundan sonra yığın KULLANILAMAZ
/// (ayırıcının kendi bağlı listesi de silinir): çağıran, bundan sonra ayırma/serbest bırakma yapmamalıdır.
pub fn yigin_sil() {
    let bas = YIGIN_BASI as *mut u64;
    for i in 0..(yigin_boyu() / 8) {
        unsafe { core::ptr::write_volatile(bas.add(i), 0) };
    }
}

/// (kullanılan, serbest) bayt: çekirdek yığını.
pub fn yigin_kullanim() -> (usize, usize) {
    let h = AYIRICI.0.lock();
    (h.used(), h.free())
}

/// Önyükleyicinin eşlediği tüm fiziksel belleğe `fiziksel_ofset` ile erişen sayfa tablosu.
///
/// # Güvenlik
/// `fiziksel_ofset`, tüm fiziksel belleğin eşlendiği doğru sanal ofset olmalı; yalnızca bir kez çağrılmalı.
pub unsafe fn sayfa_tablosu(fiziksel_ofset: VirtAddr) -> OffsetPageTable<'static> {
    let (dortuncu_duzey, _) = Cr3::read();
    let sanal = fiziksel_ofset + dortuncu_duzey.start_address().as_u64();
    let tablo: &'static mut PageTable = &mut *sanal.as_mut_ptr();
    OffsetPageTable::new(tablo, fiziksel_ofset)
}

/// Önyükleyicinin bellek haritasındaki "kullanılabilir" bölgelerden 4 KiB'lık kare verir.
pub struct KareAyirici {
    bolgeler: &'static MemoryRegions,
    sonraki: usize,
}

impl KareAyirici {
    /// # Güvenlik
    /// `bolgeler` doğru olmalı: "Usable" işaretli bölgeler gerçekten boş olmalı.
    pub unsafe fn yeni(bolgeler: &'static MemoryRegions) -> Self {
        KareAyirici { bolgeler, sonraki: 0 }
    }

    fn kullanilabilir_kareler(&self) -> impl Iterator<Item = PhysFrame> {
        self.bolgeler
            .iter()
            .filter(|b| b.kind == MemoryRegionKind::Usable)
            .map(|b| b.start..b.end)
            .flat_map(|aralik| aralik.step_by(4096))
            .map(|adres| PhysFrame::containing_address(PhysAddr::new(adres)))
    }
}

impl KareAyirici {
    /// `adet` kadar ARDIŞIK fiziksel kareyi (DMA için) ayırır ve ilkinin adresini döndürür.
    /// Atlanan, bitişik olmayan kareler kullanılmadan kalır (küçük bir israf).
    pub fn bitisik(&mut self, adet: usize) -> Option<PhysAddr> {
        let mut baslangic: Option<PhysAddr> = None;
        let mut say = 0usize;
        let mut onceki = 0u64;
        let mut gorulen = 0usize;
        for kare in self.kullanilabilir_kareler().skip(self.sonraki) {
            let a = kare.start_address().as_u64();
            gorulen += 1;
            if baslangic.is_some() && a == onceki + 4096 {
                say += 1;
            } else {
                baslangic = Some(kare.start_address());
                say = 1;
            }
            onceki = a;
            if say == adet {
                self.sonraki += gorulen;
                return baslangic;
            }
        }
        None
    }
}

unsafe impl FrameAllocator<Size4KiB> for KareAyirici {
    fn allocate_frame(&mut self) -> Option<PhysFrame> {
        let mut n = self.sonraki as u64;
        self.sonraki += 1;
        for b in self.bolgeler.iter().filter(|b| b.kind == MemoryRegionKind::Usable) {
            // `bitisik` ile aynı sıra: başlangıçtan 4096'şar adım
            let adet = (b.end - b.start).div_ceil(4096);
            if n < adet {
                return Some(PhysFrame::containing_address(PhysAddr::new(b.start + n * 4096)));
            }
            n -= adet;
        }
        None
    }
}

pub fn yigin_baslat(
    esleyici: &mut impl Mapper<Size4KiB>,
    ayirici: &mut impl FrameAllocator<Size4KiB>,
    kullanilabilir: u64,
) -> Result<(), MapToError<Size4KiB>> {
    let boy = (kullanilabilir as usize / 2).clamp(YIGIN_EN_AZ, YIGIN_EN_COK) & !0xFFF;
    YIGIN_BOYU.store(boy, core::sync::atomic::Ordering::Relaxed);
    let sayfalar = {
        let bas = VirtAddr::new(YIGIN_BASI as u64);
        let son = bas + boy as u64 - 1u64;
        Page::range_inclusive(Page::containing_address(bas), Page::containing_address(son))
    };
    for sayfa in sayfalar {
        let kare = ayirici.allocate_frame().ok_or(MapToError::FrameAllocationFailed)?;
        let bayraklar = PageTableFlags::PRESENT | PageTableFlags::WRITABLE | PageTableFlags::NO_EXECUTE;
        unsafe { esleyici.map_to(sayfa, kare, bayraklar, ayirici)?.flush() };
    }
    unsafe { AYIRICI.0.lock().init(YIGIN_BASI as *mut u8, boy) };
    Ok(())
}

/// Verilen sanal aralığı (çerçeve belleği) "yazma birleştirme" (write-combining) kipine alır. Donanım yazılımı bu
/// belleği çoğunlukla önbelleksiz bırakır; o durumda her yazma veri yoluna tek tek gider ve ekran çizimi çok yavaşlar.
///
/// PAT'in 1 numaralı girdisi (yalnız PWT biti) yazma birleştirme yapılır. Çekirdekteki aygıt eşlemeleri PWT ile
/// PCD'yi birlikte kullandığından (3 numara, önbelleksiz) etkilenmez. İşlemci PAT desteklemiyorsa `false`.
///
/// # Güvenlik
/// Aralık yalnızca yazılan bir aygıt belleği (çerçeve tamponu) olmalı ve geçerli sayfa tablosunda eşli olmalıdır.
pub unsafe fn yazma_birlestir(fiziksel_ofset: VirtAddr, bas: u64, boy: usize) -> bool {
    const IA32_PAT: u32 = 0x277;
    const YAZMA_BIRLESTIRME: u64 = 0x01;
    if core::arch::x86_64::__cpuid(1).edx & (1 << 16) == 0 || boy == 0 {
        return false;
    }
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut pat = x86_64::registers::model_specific::Msr::new(IA32_PAT);
        let mut deger = pat.read();
        for giris in [1u64, 5] {
            deger &= !(0xFF << (giris * 8));
            deger |= YAZMA_BIRLESTIRME << (giris * 8);
        }
        core::arch::asm!("wbinvd", options(nostack));
        pat.write(deger);

        let (l4, _) = Cr3::read();
        let mut adres = bas & !0xFFF;
        let son = bas + boy as u64;
        while adres < son {
            let mut tablo: *mut PageTable = (fiziksel_ofset + l4.start_address().as_u64()).as_mut_ptr();
            let mut adim = 4096u64;
            for duzey in (1..=4u32).rev() {
                let kayit = &mut (&mut *tablo)[((adres >> (12 + 9 * (duzey - 1))) & 511) as usize];
                let bayraklar = kayit.flags();
                if !bayraklar.contains(PageTableFlags::PRESENT) {
                    break;
                }
                let buyuk = duzey > 1 && bayraklar.contains(PageTableFlags::HUGE_PAGE);
                if duzey == 1 || buyuk {
                    let yeni = (bayraklar | PageTableFlags::WRITE_THROUGH) - PageTableFlags::NO_CACHE;
                    kayit.set_flags(yeni);
                    adim = 1u64 << (12 + 9 * (duzey - 1));
                    break;
                }
                tablo = (fiziksel_ofset + kayit.addr().as_u64()).as_mut_ptr();
            }
            x86_64::instructions::tlb::flush(VirtAddr::new(adres));
            adres = (adres & !(adim - 1)) + adim;
        }
        core::arch::asm!("wbinvd", options(nostack));
    });
    true
}
