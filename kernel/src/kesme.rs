//! Kesmeler ve istisnalar: IDT, 8259 PIC, 100 Hz PIT zamanlayıcı ve PS/2 klavye.
//! Kural: kesme işleyicileri ekrana yazmaz (ekran kilidi ana kodda tutuluyor olabilir, kilitlenme olur);
//! yalnızca sayaç artırır, tuş tamponuna yazar veya seri porta hata basar.
use crate::gdt;
use core::sync::atomic::{AtomicU64, Ordering};
use crate::klavye::{self, Tus, TurkceQ};
use pc_keyboard::{HandleControl, PS2Keyboard, ScancodeSet1};
use pic8259::ChainedPics;
use spin::{LazyLock as Lazy, Mutex};
use x86_64::instructions::interrupts;
use x86_64::instructions::port::Port;
use x86_64::structures::idt::{InterruptDescriptorTable, InterruptStackFrame, PageFaultErrorCode};
use x86_64::PrivilegeLevel;

pub const PIC1_OFSET: u8 = 32;
pub const PIC2_OFSET: u8 = PIC1_OFSET + 8;
const ZAMANLAYICI: u8 = PIC1_OFSET;
const KLAVYE: u8 = PIC1_OFSET + 1;
pub const PIT_HZ: u64 = 100;

pub static PICLER: Mutex<ChainedPics> = Mutex::new(unsafe { ChainedPics::new(PIC1_OFSET, PIC2_OFSET) });
pub static TIKLAR: AtomicU64 = AtomicU64::new(0);

static IDT: Lazy<InterruptDescriptorTable> = Lazy::new(|| {
    let mut idt = InterruptDescriptorTable::new();
    idt.breakpoint.set_handler_fn(kesme_breakpoint);
    unsafe {
        idt.double_fault.set_handler_fn(cift_hata).set_stack_index(gdt::CIFT_HATA_IST);
    }
    idt.page_fault.set_handler_fn(sayfa_hatasi);
    idt.general_protection_fault.set_handler_fn(genel_koruma_hatasi);
    idt.invalid_opcode.set_handler_fn(gecersiz_komut);
    idt.divide_error.set_handler_fn(sifira_bolme);
    idt[ZAMANLAYICI].set_handler_fn(zamanlayici);
    idt[KLAVYE].set_handler_fn(klavye);
    idt[crate::fare::FARE_VEKTOR].set_handler_fn(crate::fare::isleyici);
    idt
});

pub fn baslat() {
    IDT.load();
}

/// PIC'i ve PIT'i ayarlar, kesmeleri açar.
pub fn kesmeleri_ac() {
    unsafe {
        let mut p = PICLER.lock();
        p.initialize();
        // initialize() üretici yazılımın bıraktığı maskeleri korur; UEFI üretici yazılımları APIC'e geçtikleri için
        // tüm PIC hatlarını maskeli bırakabilir. Yalnızca zamanlayıcı (IRQ0), klavye (IRQ1) ve zincir (IRQ2) açılır.
        p.write_masks(0b1111_1000, 0xFF);
    }
    let bolen = (1_193_182 / PIT_HZ) as u16;
    unsafe {
        Port::<u8>::new(0x43).write(0x36); // kanal 0, kare dalga
        let mut veri = Port::<u8>::new(0x40);
        veri.write((bolen & 0xFF) as u8);
        veri.write((bolen >> 8) as u8);
    }
    interrupts::enable();
}

// ---- istisnalar

extern "x86-interrupt" fn kesme_breakpoint(cerceve: InterruptStackFrame) {
    seri_yazdirln!("İSTİSNA: breakpoint\n{:#?}", cerceve);
}

extern "x86-interrupt" fn cift_hata(cerceve: InterruptStackFrame, _hata: u64) -> ! {
    panic!("ÇİFT HATA\n{:#?}", cerceve);
}

/// İstisna ring 3'ten (kullanıcı sürecinden) mi geldi?
fn kullanicidan(c: &InterruptStackFrame) -> bool {
    c.code_segment.rpl() == PrivilegeLevel::Ring3
}

extern "x86-interrupt" fn genel_koruma_hatasi(cerceve: InterruptStackFrame, hata: u64) {
    if kullanicidan(&cerceve) {
        crate::kullanici::ihlal_gunlugu(13, format_args!("genel koruma hatası (kod {}), rip={:?}", hata, cerceve.instruction_pointer));
        crate::kullanici::ihlal(13);
    }
    panic!("GENEL KORUMA HATASI (kod {})\n{:#?}", hata, cerceve);
}

extern "x86-interrupt" fn sayfa_hatasi(cerceve: InterruptStackFrame, hata: PageFaultErrorCode) {
    use x86_64::registers::control::Cr2;
    if kullanicidan(&cerceve) {
        crate::kullanici::ihlal_gunlugu(
            14,
            format_args!("sayfa hatası adres={:?} neden={:?} rip={:?}", Cr2::read(), hata, cerceve.instruction_pointer),
        );
        crate::kullanici::ihlal(14);
    }
    panic!("SAYFA HATASI adres={:?} neden={:?}\n{:#?}", Cr2::read(), hata, cerceve);
}

extern "x86-interrupt" fn gecersiz_komut(cerceve: InterruptStackFrame) {
    if kullanicidan(&cerceve) {
        crate::kullanici::ihlal_gunlugu(6, format_args!("geçersiz komut, rip={:?}", cerceve.instruction_pointer));
        crate::kullanici::ihlal(6);
    }
    panic!("GEÇERSİZ KOMUT\n{:#?}", cerceve);
}

extern "x86-interrupt" fn sifira_bolme(cerceve: InterruptStackFrame) {
    if kullanicidan(&cerceve) {
        crate::kullanici::ihlal_gunlugu(0, format_args!("sıfıra bölme, rip={:?}", cerceve.instruction_pointer));
        crate::kullanici::ihlal(0);
    }
    panic!("SIFIRA BÖLME\n{:#?}", cerceve);
}

// ---- donanım kesmeleri

extern "x86-interrupt" fn zamanlayici(cerceve: InterruptStackFrame) {
    TIKLAR.fetch_add(1, Ordering::Relaxed);
    unsafe { PICLER.lock().notify_end_of_interrupt(ZAMANLAYICI) };
    if kullanicidan(&cerceve) && crate::kullanici::sure_doldu() {
        crate::kullanici::ihlal(99);
    }
}

static KLAVYE_COZUCU: Lazy<Mutex<PS2Keyboard<TurkceQ, ScancodeSet1>>> = Lazy::new(|| {
    Mutex::new(PS2Keyboard::new(ScancodeSet1::new(), TurkceQ, HandleControl::Ignore))
});

const TAMPON_BOYUTU: usize = 128;

struct Halka {
    veri: [Tus; TAMPON_BOYUTU],
    bas: usize,
    son: usize,
}

static TUS_TAMPONU: Mutex<Halka> = Mutex::new(Halka { veri: [Tus::Esc; TAMPON_BOYUTU], bas: 0, son: 0 });

extern "x86-interrupt" fn klavye(_cerceve: InterruptStackFrame) {
    let tarama: u8 = unsafe { Port::new(0x60).read() };
    let mut k = KLAVYE_COZUCU.lock();
    if let Ok(Some(olay)) = k.add_byte(tarama) {
        if let Some(tus) = k.process_keyevent(olay).and_then(klavye::tus_cevir) {
            let mut t = TUS_TAMPONU.lock();
            let sonraki = (t.son + 1) % TAMPON_BOYUTU;
            if sonraki != t.bas {
                let s = t.son;
                t.veri[s] = tus;
                t.son = sonraki;
            } // tampon doluysa tuş atılır
        }
    }
    unsafe { PICLER.lock().notify_end_of_interrupt(KLAVYE) };
}

/// Zamanlayıcı kesmesi gerçekten geliyor mu? (bir sonraki tike kadar, sınırlı süre bekler)
pub fn zamanlayici_calisiyor() -> bool {
    let baslangic = TIKLAR.load(Ordering::Relaxed);
    for _ in 0..400_000_000u64 {
        if TIKLAR.load(Ordering::Relaxed) > baslangic + 1 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// Tampondaki bir sonraki tuşu döndürür (yoksa None). Masaüstünde açılır pencere açıkken tuşlar kabuğa verilmez.
pub fn tus_oku() -> Option<Tus> {
    if crate::masaustu::MODAL.load(Ordering::Relaxed) {
        return None;
    }
    tus_modal_oku()
}

/// Masaüstü düğmeleri kabuğa tuş yazar (kesme işleyicisiyle aynı halkaya).
pub fn tus_ekle(tus: Tus) {
    interrupts::without_interrupts(|| {
        let mut t = TUS_TAMPONU.lock();
        let sonraki = (t.son + 1) % TAMPON_BOYUTU;
        if sonraki != t.bas {
            let s = t.son;
            t.veri[s] = tus;
            t.son = sonraki;
        }
    });
}

/// Açılır pencere dahil, tampondaki bir sonraki tuşu döndürür. Kesmeler kapatılarak kilitlenme önlenir.
pub fn tus_modal_oku() -> Option<Tus> {
    interrupts::without_interrupts(|| {
        let mut t = TUS_TAMPONU.lock();
        if t.bas == t.son {
            return None;
        }
        let c = t.veri[t.bas];
        t.bas = (t.bas + 1) % TAMPON_BOYUTU;
        #[cfg(feature = "rapor")]
        crate::rapor::TUS_SAYISI.fetch_add(1, Ordering::Relaxed);
        Some(c)
    })
}

/// Kapanış: tuş tamponunu siler (yazılan komutlar/adresler).
pub fn tus_tamponunu_sil() {
    interrupts::without_interrupts(|| {
        let mut t = TUS_TAMPONU.lock();
        for x in t.veri.iter_mut() {
            *x = Tus::Esc;
        }
        t.bas = 0;
        t.son = 0;
    });
}
