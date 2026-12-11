//! GDT ve TSS.
//! - Çift hata (double fault) için ayrı bir yığın (IST 0): yığın taşmasında işlemci sıfırlanmaz.
//! - Ring 3 (kullanıcı modu) bölümleri ve ring 0 yığını (RSP0): kullanıcı kodu çalışırken bir kesme ya da
//!   istisna gelirse işlemci bu yığına geçer. SYSCALL/SYSRET için bölüm sırası önemlidir:
//!   0x08 çekirdek kodu, 0x10 çekirdek verisi, 0x18 kullanıcı verisi, 0x20 kullanıcı kodu, 0x28 TSS.
use spin::LazyLock as Lazy;
use x86_64::instructions::segmentation::{Segment, CS, DS, ES, SS};
use x86_64::instructions::tables::load_tss;
use x86_64::structures::gdt::{Descriptor, GlobalDescriptorTable, SegmentSelector};
use x86_64::structures::tss::TaskStateSegment;
use x86_64::VirtAddr;

pub const CIFT_HATA_IST: u16 = 0;
const YIGIN_BOYUTU: usize = 4096 * 5;
const RING0_YIGIN_BOYUTU: usize = 4096 * 16;

static mut CIFT_HATA_YIGINI: [u8; YIGIN_BOYUTU] = [0; YIGIN_BOYUTU];
static mut RING0_YIGINI: [u8; RING0_YIGIN_BOYUTU] = [0; RING0_YIGIN_BOYUTU];

static TSS: Lazy<TaskStateSegment> = Lazy::new(|| {
    let mut tss = TaskStateSegment::new();
    tss.interrupt_stack_table[CIFT_HATA_IST as usize] = {
        let baslangic = VirtAddr::from_ptr(core::ptr::addr_of!(CIFT_HATA_YIGINI));
        baslangic + YIGIN_BOYUTU as u64 // yığın yüksek adresten alçağa büyür
    };
    tss.privilege_stack_table[0] = {
        let baslangic = VirtAddr::from_ptr(core::ptr::addr_of!(RING0_YIGINI));
        baslangic + RING0_YIGIN_BOYUTU as u64
    };
    tss
});

pub struct Secimler {
    pub kod: SegmentSelector,
    pub veri: SegmentSelector,
    pub kullanici_veri: SegmentSelector,
    pub kullanici_kod: SegmentSelector,
    tss: SegmentSelector,
}

static GDT: Lazy<(GlobalDescriptorTable, Secimler)> = Lazy::new(|| {
    let mut gdt = GlobalDescriptorTable::new();
    let kod = gdt.append(Descriptor::kernel_code_segment());
    let veri = gdt.append(Descriptor::kernel_data_segment());
    let kullanici_veri = gdt.append(Descriptor::user_data_segment());
    let kullanici_kod = gdt.append(Descriptor::user_code_segment());
    let tss = gdt.append(Descriptor::tss_segment(&TSS));
    (gdt, Secimler { kod, veri, kullanici_veri, kullanici_kod, tss })
});

pub fn secimler() -> &'static Secimler {
    &GDT.1
}

/// Ring 0 yığınının en üst adresi (SYSCALL girişi de bunu kullanır).
pub fn ring0_yigin_ustu() -> u64 {
    TSS.privilege_stack_table[0].as_u64()
}

pub fn baslat() {
    GDT.0.load();
    unsafe {
        CS::set_reg(GDT.1.kod);
        // SS/DS/ES yeni GDT'deki veri segmentine ayarlanmazsa, kesmeden dönerken
        // geçersiz yığın segmenti yüzünden genel koruma hatası oluşur.
        SS::set_reg(GDT.1.veri);
        DS::set_reg(GDT.1.veri);
        ES::set_reg(GDT.1.veri);
        load_tss(GDT.1.tss);
    }
}
