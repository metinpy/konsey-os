//! Yerel APIC: "sanal kablo" (virtual wire) kipi. UEFI üretici yazılımı yerel APIC'i açık bırakır ve eski 8259
//! PIC'in kesme çıkışı işlemciye bağlı olmayabilir (LINT0 maskeli); bu durumda zamanlayıcı ve klavye kesmeleri
//! hiç gelmez. LINT0'ı "ExtINT" (dış kesme: PIC) olarak açarak PIC kesmelerini işlemciye ulaştırırız.
//!
//! SINIR: Bu geçici bir köprüdür. Gerçek donanımda doğru çözüm IOAPIC + APIC zamanlayıcısı + ACPI (MADT) okumaktır;
//! o iş yapılmadı. x2APIC kipinde MSR yolu kullanılır; her iki yol da yalnızca QEMU'da denendi.
use x86_64::registers::model_specific::Msr;
use x86_64::structures::paging::{FrameAllocator, Mapper, Page, PageTableFlags, PhysFrame, Size4KiB};
use x86_64::{PhysAddr, VirtAddr};

const IA32_APIC_BASE: u32 = 0x1B;
const LAPIC_SANAL: u64 = 0x_5555_0000_0000;

#[derive(Debug, Clone, Copy)]
pub struct Durum {
    pub taban_msr: u64,
    pub etkin: bool,
    pub x2apic: bool,
}

pub fn oku() -> Durum {
    let v = unsafe { Msr::new(IA32_APIC_BASE).read() };
    Durum { taban_msr: v, etkin: v & (1 << 11) != 0, x2apic: v & (1 << 10) != 0 }
}

/// LINT0'ı ExtINT (maskesiz) yapar ve APIC'i yazılımla etkinleştirir. Başarılıysa Ok(durum).
pub fn sanal_kablo_ac(
    esleyici: &mut impl Mapper<Size4KiB>,
    ayirici: &mut impl FrameAllocator<Size4KiB>,
) -> Result<Durum, &'static str> {
    let d = oku();
    if !d.etkin {
        return Err("yerel APIC kapalı");
    }
    if d.x2apic {
        unsafe {
            // x2APIC: yazmaçlar MSR'dir. 0x80F=SVR, 0x835=LVT LINT0, 0x836=LVT LINT1
            let svr = Msr::new(0x80F).read();
            Msr::new(0x80F).write(svr | 0x100 | 0xFF);
            Msr::new(0x835).write(0x700); // ExtINT, maskesiz
            Msr::new(0x836).write(0x400); // NMI
        }
        return Ok(d);
    }
    let fiziksel = d.taban_msr & 0x_000F_FFFF_FFFF_F000;
    let sayfa = Page::<Size4KiB>::containing_address(VirtAddr::new(LAPIC_SANAL));
    let kare = PhysFrame::<Size4KiB>::containing_address(PhysAddr::new(fiziksel));
    let bayraklar = PageTableFlags::PRESENT
        | PageTableFlags::WRITABLE
        | PageTableFlags::NO_CACHE
        | PageTableFlags::WRITE_THROUGH
        | PageTableFlags::NO_EXECUTE;
    unsafe {
        esleyici.map_to(sayfa, kare, bayraklar, ayirici).map_err(|_| "APIC sayfası eşlenemedi")?.flush();
        let kayit = |ofs: u64| (LAPIC_SANAL + ofs) as *mut u32;
        let svr = core::ptr::read_volatile(kayit(0xF0));
        core::ptr::write_volatile(kayit(0xF0), svr | 0x100 | 0xFF); // APIC etkin, sahte kesme vektörü 0xFF
        core::ptr::write_volatile(kayit(0x350), 0x700); // LINT0: ExtINT (PIC), maskesiz
        core::ptr::write_volatile(kayit(0x360), 0x400); // LINT1: NMI
    }
    Ok(d)
}
