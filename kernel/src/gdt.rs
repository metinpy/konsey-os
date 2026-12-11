//! GDT ve TSS. Çift hata (double fault) istisnası için ayrı bir yığın tanımlar: yığın taşması
//! gibi durumlarda işlemci kendini sıfırlamak (triple fault) yerine düzgün bir hata verir.
use spin::LazyLock as Lazy;
use x86_64::instructions::segmentation::{Segment, CS, DS, ES, SS};
use x86_64::instructions::tables::load_tss;
use x86_64::structures::gdt::{Descriptor, GlobalDescriptorTable, SegmentSelector};
use x86_64::structures::tss::TaskStateSegment;
use x86_64::VirtAddr;

pub const CIFT_HATA_IST: u16 = 0;
const YIGIN_BOYUTU: usize = 4096 * 5;

static mut CIFT_HATA_YIGINI: [u8; YIGIN_BOYUTU] = [0; YIGIN_BOYUTU];

static TSS: Lazy<TaskStateSegment> = Lazy::new(|| {
    let mut tss = TaskStateSegment::new();
    tss.interrupt_stack_table[CIFT_HATA_IST as usize] = {
        let baslangic = VirtAddr::from_ptr(core::ptr::addr_of!(CIFT_HATA_YIGINI));
        baslangic + YIGIN_BOYUTU as u64 // yığın yüksek adresten alçağa büyür
    };
    tss
});

struct Secimler {
    kod: SegmentSelector,
    veri: SegmentSelector,
    tss: SegmentSelector,
}

static GDT: Lazy<(GlobalDescriptorTable, Secimler)> = Lazy::new(|| {
    let mut gdt = GlobalDescriptorTable::new();
    let kod = gdt.append(Descriptor::kernel_code_segment());
    let veri = gdt.append(Descriptor::kernel_data_segment());
    let tss = gdt.append(Descriptor::tss_segment(&TSS));
    (gdt, Secimler { kod, veri, tss })
});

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
