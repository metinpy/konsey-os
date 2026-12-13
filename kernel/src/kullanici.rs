//! Kullanıcı modu (ring 3), süreçler ve sistem çağrıları (SARTNAME: tek çıkış yolu ilkesi için temel).
//!
//! Tasarım:
//! - Her süreç KENDİ 4. düzey (L4) sayfa tablosunu alır. Çekirdeğin L4 girdileri kopyalanır (çekirdek
//!   her adres uzayında erişilebilir ama yalnızca ring 0'dan: sayfalarda USER biti yoktur). Kullanıcı
//!   belleği yalnızca L4[511] altındadır (0xFFFF_FFFF_8000_0000 ...) ve süreçler arasında paylaşılmaz.
//! - Çekirdek, kullanıcının verdiği işaretçileri kullanmadan önce kullanıcı sayfa tablosunda gezip
//!   doğrular (USER, gerekirse WRITABLE bitleri); aksi hâlde çekirdek hatası/bilgi sızıntısı olurdu.
//! - Süreç çıkınca ya da ihlal edince (kötü erişim, yasak komut) çekirdek ayakta kalır; sürecin TÜM
//!   fiziksel kareleri (veri, yığın, sayfa tabloları) sıfırlanır (SARTNAME G6).
//!
//! SINIRLAR (dürüst): tek süreç, işbirlikçi; zamanlayıcı yok. Çekirdek eşlemeleri kullanıcı tablolarında da
//! bulunur ve KPTI (Meltdown önlemi) YOKTUR: Meltdown'a açık işlemcilerde bu izolasyon yan kanalla delinebilir.
//! NX/SMEP/SMAP CPU destekliyorsa açılır (KPTI yok). Gerçek donanımda denenmedi.
use crate::bellek::KareAyirici;
use crate::{gdt, gorev, rng, seri_yazdirln, yazdirln};
use alloc::vec::Vec;
use core::arch::global_asm;
use spin::Mutex;
use x86_64::instructions::interrupts;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use x86_64::registers::control::{Cr0, Cr0Flags, Cr3, Cr3Flags, Cr4, Cr4Flags, Efer, EferFlags};
use x86_64::registers::model_specific::{LStar, SFMask, Star};
use x86_64::registers::rflags::RFlags;
use x86_64::structures::paging::mapper::MapToError;
use x86_64::structures::paging::{
    FrameAllocator, Mapper, OffsetPageTable, Page, PageTable, PageTableFlags, PhysFrame, Size4KiB, Translate,
};
use x86_64::structures::paging::mapper::TranslateResult;
use x86_64::{PhysAddr, VirtAddr};

pub const KULLANICI_BASI: u64 = 0xFFFF_FFFF_8000_0000;
pub const KULLANICI_SONU: u64 = 0xFFFF_FFFF_C000_0000;
const KULLANICI_L4: usize = 511;
const YIGIN_SAYFA: u64 = 16; // 64 KiB kullanıcı yığını
const YIGIN_USTU: u64 = KULLANICI_SONU - 0x10_0000; // yığının en üst adresi (dışlayıcı)

/// `cekirdege_don`'a verilen ihlal kodlarının tabanı: 0x1_0000_0000 + istisna vektörü
pub const IHLAL_TABANI: u64 = 0x1_0000_0000;

// asm tarafından kullanılan genel durum (tek işlemci; kesmeler SYSCALL girişinde kapalıdır)
static mut KULLANICI_RSP: u64 = 0;
static mut CEKIRDEK_RSP: u64 = 0;
static mut GERI_RSP: u64 = 0;

global_asm!(
    r#"
.global konsey_syscall_giris
konsey_syscall_giris:
    mov [rip + {kul_rsp}], rsp
    mov rsp, [rip + {cek_rsp}]
    push rcx
    push r11
    push rbp
    push rbx
    push r12
    push r13
    push r14
    push r15
    mov r9, r8
    mov r8, r10
    mov rcx, rdx
    mov rdx, rsi
    mov rsi, rdi
    mov rdi, rax
    call {isleyici}
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    pop rbp
    pop r11
    pop rcx
    # çekirdek verisinin kullanıcıya sızmaması için bağımsız yazmaçları temizle (rax dönüş değeri)
    xor edi, edi
    xor esi, esi
    xor edx, edx
    xor r8d, r8d
    xor r9d, r9d
    xor r10d, r10d
    mov rsp, [rip + {kul_rsp}]
    sysretq

.global konsey_kullaniciya_gec
konsey_kullaniciya_gec:
    push rbp
    push rbx
    push r12
    push r13
    push r14
    push r15
    mov [rip + {geri_rsp}], rsp
    mov r8, rdx
    push 0x1b
    push rsi
    push 0x202
    push 0x23
    push rdi
    mov rdi, r8
    xor eax, eax
    xor ebx, ebx
    xor ecx, ecx
    xor edx, edx
    xor esi, esi
    xor ebp, ebp
    xor r8d, r8d
    xor r9d, r9d
    xor r10d, r10d
    xor r11d, r11d
    xor r12d, r12d
    xor r13d, r13d
    xor r14d, r14d
    xor r15d, r15d
    iretq

.global konsey_cekirdege_don
konsey_cekirdege_don:
    mov rsp, [rip + {geri_rsp}]
    mov rax, rdi
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    pop rbp
    ret
"#,
    kul_rsp = sym KULLANICI_RSP,
    cek_rsp = sym CEKIRDEK_RSP,
    geri_rsp = sym GERI_RSP,
    isleyici = sym sistem_cagrisi,
);

extern "C" {
    fn konsey_syscall_giris();
    fn konsey_kullaniciya_gec(giris: u64, yigin: u64, arguman: u64) -> u64;
    fn konsey_cekirdege_don(kod: u64) -> !;
}

struct Aktif {
    tablo: OffsetPageTable<'static>,
}
// Güvenlik: tek işlemcili çekirdek; yalnızca sistem çağrısı/süreç kodu bu kilidi kısa süre tutar.
unsafe impl Send for Aktif {}
static AKTIF: Mutex<Option<Aktif>> = Mutex::new(None);
static CEKIRDEK_CR3: Mutex<Option<PhysFrame>> = Mutex::new(None);

static SMAP_ACIK: AtomicBool = AtomicBool::new(false);
static SMEP_ACIK: AtomicBool = AtomicBool::new(false);

/// (NX, SMEP, SMAP) durumu: gerçekten açık olanlar (CR4/EFER geri okunarak).
pub fn korumalar() -> (bool, bool, bool) {
    (
        Efer::read().contains(EferFlags::NO_EXECUTE_ENABLE),
        Cr4::read().contains(Cr4Flags::SUPERVISOR_MODE_EXECUTION_PROTECTION),
        Cr4::read().contains(Cr4Flags::SUPERVISOR_MODE_ACCESS_PREVENTION),
    )
}

/// CPU'nun desteklediği sertleştirmeleri açar: NX (EFER.NXE), SMEP (çekirdek, kullanıcı sayfasından kod ÇALIŞTIRAMAZ),
/// SMAP (çekirdek, `stac`/`clac` ile açıkça izin vermedikçe kullanıcı belleğine ERİŞEMEZ).
fn sertlestir() {
    let l7 = unsafe { core::arch::x86_64::__cpuid_count(7, 0) };
    unsafe {
        Efer::update(|f| f.insert(EferFlags::NO_EXECUTE_ENABLE));
        // JavaScript motoru (ring 3) SSE kullanır; çekirdek kullanmaz
        Cr0::update(|f| {
            f.remove(Cr0Flags::EMULATE_COPROCESSOR | Cr0Flags::TASK_SWITCHED);
            f.insert(Cr0Flags::MONITOR_COPROCESSOR);
        });
        Cr4::update(|f| f.insert(Cr4Flags::OSFXSR | Cr4Flags::OSXMMEXCPT_ENABLE));
        if l7.ebx >> 7 & 1 == 1 {
            Cr4::update(|f| f.insert(Cr4Flags::SUPERVISOR_MODE_EXECUTION_PROTECTION));
            SMEP_ACIK.store(true, Ordering::SeqCst);
        }
        if l7.ebx >> 20 & 1 == 1 {
            Cr4::update(|f| f.insert(Cr4Flags::SUPERVISOR_MODE_ACCESS_PREVENTION));
            SMAP_ACIK.store(true, Ordering::SeqCst);
        }
    }
}

/// Kullanıcı belleğinden çekirdek tamponuna kopyalar (SMAP açıksa yalnızca bu pencerede AC bayrağı açılır).
/// Güvenlik: çağıran, aralığı `kullanici_araligi_gecerli` ile doğrulamış olmalıdır.
unsafe fn kullanicidan_kopyala(kaynak: u64, hedef: &mut [u8]) {
    let smap = SMAP_ACIK.load(Ordering::Relaxed);
    if smap {
        core::arch::asm!("stac", options(nomem, nostack));
    }
    core::ptr::copy_nonoverlapping(kaynak as *const u8, hedef.as_mut_ptr(), hedef.len());
    if smap {
        core::arch::asm!("clac", options(nomem, nostack));
    }
}

/// Çekirdek tamponundan kullanıcı belleğine kopyalar (bkz. `kullanicidan_kopyala`).
unsafe fn kullaniciya_kopyala(kaynak: &[u8], hedef: u64) {
    let smap = SMAP_ACIK.load(Ordering::Relaxed);
    if smap {
        core::arch::asm!("stac", options(nomem, nostack));
    }
    core::ptr::copy_nonoverlapping(kaynak.as_ptr(), hedef as *mut u8, kaynak.len());
    if smap {
        core::arch::asm!("clac", options(nomem, nostack));
    }
}

/// SYSCALL/SYSRET'i etkinleştirir. Çekirdek L4 tablosunu hatırlar.
pub fn baslat() {
    sertlestir();
    let s = gdt::secimler();
    unsafe {
        Efer::update(|f| f.insert(EferFlags::SYSTEM_CALL_EXTENSIONS));
        Star::write(s.kullanici_kod, s.kullanici_veri, s.kod, s.veri).expect("STAR yazılamadı");
        LStar::write(VirtAddr::new(konsey_syscall_giris as usize as u64));
        // SYSCALL girişinde kesmeler, yön bayrağı ve tuzak bayrağı kapatılır
        SFMask::write(RFlags::INTERRUPT_FLAG | RFlags::DIRECTION_FLAG | RFlags::TRAP_FLAG);
        CEKIRDEK_RSP = gdt::ring0_yigin_ustu() & !0xF;
    }
    *CEKIRDEK_CR3.lock() = Some(Cr3::read().0);
}

// ---------------------------------------------------------------- süreç oluşturma

/// Tahsis ettiği her kareyi sıfırlayıp kaydeden kare ayırıcı sarmalayıcısı.
struct Kayitci<'a> {
    ic: &'a mut dyn FrameAllocator<Size4KiB>,
    ofset: VirtAddr,
    kareler: Vec<PhysFrame>,
}

unsafe impl FrameAllocator<Size4KiB> for Kayitci<'_> {
    fn allocate_frame(&mut self) -> Option<PhysFrame> {
        let k = self.ic.allocate_frame()?;
        sifirla(self.ofset, k);
        self.kareler.push(k);
        Some(k)
    }
}

fn sifirla(ofset: VirtAddr, kare: PhysFrame) {
    let p = (ofset + kare.start_address().as_u64()).as_mut_ptr::<u8>();
    for i in 0..4096 {
        unsafe { core::ptr::write_volatile(p.add(i), 0) };
    }
}

#[derive(Debug)]
pub enum Hata {
    GecersizElf(&'static str),
    BellekYetersiz,
    HaritalamaHatasi,
}

fn oku_u16(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn oku_u32(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn oku_u64(b: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?))
}

fn sayfa_esle(
    tablo: &mut OffsetPageTable<'static>,
    kayitci: &mut Kayitci,
    sanal: u64,
    bayraklar: PageTableFlags,
) -> Result<PhysFrame, Hata> {
    let kare = kayitci.allocate_frame().ok_or(Hata::BellekYetersiz)?;
    let sayfa = Page::<Size4KiB>::containing_address(VirtAddr::new(sanal));
    // Ara tablolara da USER biti gerekir
    let ust = PageTableFlags::PRESENT | PageTableFlags::WRITABLE | PageTableFlags::USER_ACCESSIBLE;
    unsafe {
        tablo
            .map_to_with_table_flags(sayfa, kare, bayraklar, ust, kayitci)
            .map_err(|e: MapToError<Size4KiB>| {
                let _ = e;
                Hata::HaritalamaHatasi
            })?
            .ignore();
    }
    Ok(kare)
}

/// ELF64 (x86-64, statik) yükler: PT_LOAD bölümlerini kullanıcı alanına eşler. W^X zorunlu.
fn elf_yukle(elf: &[u8], tablo: &mut OffsetPageTable<'static>, kayitci: &mut Kayitci) -> Result<u64, Hata> {
    if elf.get(0..4) != Some(b"\x7fELF") || elf.get(4) != Some(&2) || elf.get(5) != Some(&1) {
        return Err(Hata::GecersizElf("ELF64 küçük-endian değil"));
    }
    if oku_u16(elf, 18) != Some(62) {
        return Err(Hata::GecersizElf("x86-64 değil"));
    }
    let giris = oku_u64(elf, 24).ok_or(Hata::GecersizElf("başlık"))?;
    let ph_ofs = oku_u64(elf, 32).ok_or(Hata::GecersizElf("başlık"))? as usize;
    let ph_boyut = oku_u16(elf, 54).ok_or(Hata::GecersizElf("başlık"))? as usize;
    let ph_say = oku_u16(elf, 56).ok_or(Hata::GecersizElf("başlık"))? as usize;
    if ph_boyut < 56 || ph_say == 0 || ph_say > 16 {
        return Err(Hata::GecersizElf("program başlıkları"));
    }
    if !(KULLANICI_BASI..KULLANICI_SONU).contains(&giris) {
        return Err(Hata::GecersizElf("giriş noktası kullanıcı alanı dışında"));
    }
    for i in 0..ph_say {
        let p = ph_ofs + i * ph_boyut;
        if oku_u32(elf, p) != Some(1) {
            continue; // yalnızca PT_LOAD
        }
        let bayrak = oku_u32(elf, p + 4).ok_or(Hata::GecersizElf("bölüm"))?;
        let dosya_ofs = oku_u64(elf, p + 8).ok_or(Hata::GecersizElf("bölüm"))? as usize;
        let sanal = oku_u64(elf, p + 16).ok_or(Hata::GecersizElf("bölüm"))?;
        let dosya_boyut = oku_u64(elf, p + 32).ok_or(Hata::GecersizElf("bölüm"))? as usize;
        let bellek_boyut = oku_u64(elf, p + 40).ok_or(Hata::GecersizElf("bölüm"))?;
        let son = sanal.checked_add(bellek_boyut).ok_or(Hata::GecersizElf("taşma"))?;
        if sanal < KULLANICI_BASI || son > YIGIN_USTU - YIGIN_SAYFA * 4096 - 0x1000 || dosya_boyut as u64 > bellek_boyut {
            return Err(Hata::GecersizElf("bölüm kullanıcı alanı dışında"));
        }
        let yazilabilir = bayrak & 2 != 0;
        let calistirilabilir = bayrak & 1 != 0;
        if yazilabilir && calistirilabilir {
            return Err(Hata::GecersizElf("W^X ihlali: hem yazılabilir hem çalıştırılabilir"));
        }
        let mut bayraklar = PageTableFlags::PRESENT | PageTableFlags::USER_ACCESSIBLE;
        if yazilabilir {
            bayraklar |= PageTableFlags::WRITABLE;
        }
        if !calistirilabilir {
            bayraklar |= PageTableFlags::NO_EXECUTE;
        }
        let ilk_sayfa = sanal & !0xFFF;
        let mut adres = ilk_sayfa;
        while adres < son {
            // Bağlayıcı bazı segmentleri aynı sayfaya yerleştirebilir (örn. kod + salt okunur veri).
            // Sayfa zaten eşlenmişse çerçevesini yeniden kullan; ancak yazılabilir bir segment bir sayfayı
            // başka bir segmentle paylaşamaz (W^X'i korumak için).
            let sayfa = Page::<Size4KiB>::containing_address(VirtAddr::new(adres));
            let kare = match tablo.translate_page(sayfa) {
                Ok(k) => {
                    if yazilabilir {
                        return Err(Hata::GecersizElf("yazılabilir segment sayfa paylaşıyor"));
                    }
                    k
                }
                Err(_) => sayfa_esle(tablo, kayitci, adres, bayraklar)?,
            };
            // bu sayfaya düşen dosya baytlarını kopyala
            let hedef = (kayitci.ofset + kare.start_address().as_u64()).as_mut_ptr::<u8>();
            for ofs in 0..4096u64 {
                let a = adres + ofs;
                if a >= sanal && a < sanal + dosya_boyut as u64 {
                    let b = *elf.get(dosya_ofs + (a - sanal) as usize).ok_or(Hata::GecersizElf("dosya sonu"))?;
                    unsafe { *hedef.add(ofs as usize) = b };
                }
            }
            adres += 4096;
        }
    }
    Ok(giris)
}

#[derive(Debug)]
pub enum Sonuc {
    /// Süreç `cikis(kod)` çağırdı.
    Cikti(u64),
    /// Süreç yasak bir şey yaptı (istisna vektörü) ve çekirdek tarafından sonlandırıldı.
    Ihlal(u64),
}

/// Sürece önceden eşlenen ek bellek.
pub struct Bolge<'a> {
    pub adres: u64,
    pub boyut: u64,
    pub icerik: &'a [u8],
    pub yazilabilir: bool,
}

/// ELF programını kendi adres uzayında çalıştırır; süreç bitene (ya da sonlandırılana) kadar döner.
pub fn calistir(elf: &[u8], arguman: u64, ayirici: &mut KareAyirici, ofset: VirtAddr) -> Result<Sonuc, Hata> {
    calistir_ozel(elf, arguman, ayirici, ofset, YIGIN_SAYFA, &[], |_, _| {})
}

/// `bitince`: süreç bittikten sonra, bellek silinmeden önce sonucu okumak için.
fn calistir_ozel(
    elf: &[u8],
    arguman: u64,
    ayirici: &mut dyn FrameAllocator<Size4KiB>,
    ofset: VirtAddr,
    yigin_sayfa: u64,
    bolgeler: &[Bolge],
    bitince: impl FnOnce(&Sonuc, &OffsetPageTable<'static>),
) -> Result<Sonuc, Hata> {
    let mut kayitci = Kayitci { ic: ayirici, ofset, kareler: Vec::new() };

    // Yeni L4: çekirdek girdilerini kopyala, kullanıcı girdisini boş bırak
    let l4_kare = kayitci.allocate_frame().ok_or(Hata::BellekYetersiz)?;
    let yeni: &'static mut PageTable = unsafe { &mut *(ofset + l4_kare.start_address().as_u64()).as_mut_ptr() };
    let cek = CEKIRDEK_CR3.lock().expect("kullanici::baslat çağrılmadı");
    let mevcut: &PageTable = unsafe { &*(ofset + cek.start_address().as_u64()).as_ptr() };
    for i in 0..512 {
        if i != KULLANICI_L4 {
            yeni[i] = mevcut[i].clone();
        }
    }
    let mut tablo = unsafe { OffsetPageTable::new(yeni, ofset) };

    let giris = elf_yukle(elf, &mut tablo, &mut kayitci)?;
    // yığın (alt sayfa korumasız bırakılır: taşma sayfa hatası verir)
    let yigin_tabani = YIGIN_USTU - yigin_sayfa * 4096;
    for i in 0..yigin_sayfa {
        let bayrak = PageTableFlags::PRESENT
            | PageTableFlags::WRITABLE
            | PageTableFlags::USER_ACCESSIBLE
            | PageTableFlags::NO_EXECUTE;
        sayfa_esle(&mut tablo, &mut kayitci, yigin_tabani + i * 4096, bayrak)?;
    }

    for b in bolgeler {
        let mut bayrak = PageTableFlags::PRESENT | PageTableFlags::USER_ACCESSIBLE | PageTableFlags::NO_EXECUTE;
        if b.yazilabilir {
            bayrak |= PageTableFlags::WRITABLE;
        }
        for (n, ofs) in (0..b.boyut).step_by(4096).enumerate() {
            let kare = sayfa_esle(&mut tablo, &mut kayitci, b.adres + ofs, bayrak)?;
            if let Some(parca) = b.icerik.chunks(4096).nth(n) {
                let hedef = (kayitci.ofset + kare.start_address().as_u64()).as_mut_ptr::<u8>();
                unsafe { core::ptr::copy_nonoverlapping(parca.as_ptr(), hedef, parca.len()) };
            }
        }
    }

    *AKTIF.lock() = Some(Aktif { tablo });
    let kod = unsafe {
        Cr3::write(l4_kare, Cr3Flags::empty());
        let k = konsey_kullaniciya_gec(giris, YIGIN_USTU - 8, arguman);
        Cr3::write(cek, Cr3Flags::empty());
        k
    };
    interrupts::enable();
    let sonuc = if kod >= IHLAL_TABANI { Sonuc::Ihlal(kod - IHLAL_TABANI) } else { Sonuc::Cikti(kod) };
    if let Some(a) = AKTIF.lock().take() {
        bitince(&sonuc, &a.tablo);
    }

    // Sürecin tüm fiziksel karelerini sıfırla (veri, yığın ve sayfa tabloları)
    for &k in &kayitci.kareler {
        sifirla(ofset, k);
    }
    Ok(sonuc)
}

// ---------------------------------------------------------------- JavaScript motoru süreci

static MOTOR: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/motor.elf"));
const GIRDI_ADRESI: u64 = 0xFFFF_FFFF_9000_0000;
const CIKTI_ADRESI: u64 = 0xFFFF_FFFF_9800_0000;
const CIKTI_BOYU: u64 = 4 << 20;
const YIGIT_ADRESI: u64 = 0xFFFF_FFFF_A000_0000;
const YIGIT_BOYU: u64 = 64 << 20;
const MOTOR_YIGIN_SAYFA: u64 = 1024; // 4 MiB
pub const EN_COK_GIRDI: usize = 8 << 20;
/// Motorun havuzu: yığıt, çıktı, girdi, yığın, program ve sayfa tabloları. Açılışta bir kez ayrılır ve
/// her çalıştırmada yeniden kullanılır (kare ayırıcı geri alamıyor).
const HAVUZ_KARE: usize = (((64 + 4 + 8 + 4 + 4 + 2) << 20) / 4096) as usize;
/// Betik bu süreden uzun sürerse süreç zorla sonlandırılır.
const SERT_SINIR_MS: u64 = 12_000;

static HAVUZ: Mutex<(Vec<PhysFrame>, u64)> = Mutex::new((Vec::new(), 0));
static SON_TARIH: AtomicU64 = AtomicU64::new(0);
static MOTORDA: AtomicBool = AtomicBool::new(false);

/// Zamanlayıcı kesmesi kullanıcı modunu böldüğünde sorar.
pub fn sure_doldu() -> bool {
    let t = SON_TARIH.load(Ordering::Relaxed);
    t != 0 && gorev::simdi_ms() > t
}

pub fn havuz_ayir(ayirici: &mut KareAyirici, ofset: VirtAddr) {
    let mut h = HAVUZ.lock();
    h.0.reserve_exact(HAVUZ_KARE);
    for _ in 0..HAVUZ_KARE {
        match ayirici.allocate_frame() {
            Some(k) => h.0.push(k),
            None => {
                h.0.clear(); // bellek yetmiyorsa JavaScript kapalı kalır
                break;
            }
        }
    }
    h.1 = ofset.as_u64();
}

struct Havuzdan<'a> {
    kareler: &'a [PhysFrame],
    sonraki: usize,
}

unsafe impl FrameAllocator<Size4KiB> for Havuzdan<'_> {
    fn allocate_frame(&mut self) -> Option<PhysFrame> {
        let k = self.kareler.get(self.sonraki).copied()?;
        self.sonraki += 1;
        Some(k)
    }
}

/// Motoru çalıştırır; `girdi` biçimi js/motor.c ile ortaktır.
pub fn motor_calistir(girdi: &[u8], unix_ms: u64) -> Result<Vec<u8>, &'static str> {
    let havuz = HAVUZ.lock();
    if havuz.0.is_empty() {
        return Err("bellek yetersiz");
    }
    if girdi.len() > EN_COK_GIRDI {
        return Err("sayfa çok büyük");
    }
    let ofset = VirtAddr::new(havuz.1);
    let mut ayirici = Havuzdan { kareler: &havuz.0, sonraki: 0 };
    let bolgeler = [
        Bolge { adres: GIRDI_ADRESI, boyut: (girdi.len() as u64 + 4096) & !4095, icerik: girdi, yazilabilir: false },
        Bolge { adres: CIKTI_ADRESI, boyut: CIKTI_BOYU, icerik: &[], yazilabilir: true },
        Bolge { adres: YIGIT_ADRESI, boyut: YIGIT_BOYU, icerik: &[], yazilabilir: true },
    ];
    let mut cikan = Vec::new();
    SON_TARIH.store(gorev::simdi_ms() + SERT_SINIR_MS, Ordering::SeqCst);
    MOTORDA.store(true, Ordering::SeqCst);
    let s = calistir_ozel(MOTOR, unix_ms, &mut ayirici, ofset, MOTOR_YIGIN_SAYFA, &bolgeler, |s, tablo| {
        let Sonuc::Cikti(boy) = *s else { return };
        let boy = boy.min(CIKTI_BOYU);
        cikan.reserve_exact(boy as usize);
        for o in (0..boy).step_by(4096) {
            let Some(f) = tablo.translate_addr(VirtAddr::new(CIKTI_ADRESI + o)) else { break };
            let p = (ofset + f.as_u64()).as_ptr::<u8>();
            cikan.extend_from_slice(unsafe { core::slice::from_raw_parts(p, (boy - o).min(4096) as usize) });
        }
    });
    MOTORDA.store(false, Ordering::SeqCst);
    SON_TARIH.store(0, Ordering::SeqCst);
    match s {
        Ok(Sonuc::Cikti(0)) => Err("motor hata verdi"),
        Ok(Sonuc::Cikti(_)) => Ok(cikan),
        Ok(Sonuc::Ihlal(99)) => Err("betik süre sınırını aştı"),
        Ok(Sonuc::Ihlal(_)) => Err("motor çöktü (sistem etkilenmedi)"),
        Err(_) => Err("motor başlatılamadı"),
    }
}

/// Ring 3'te oluşan bir istisnada çağrılır: süreci sonlandırır, çekirdeğe döner (geri dönmez).
pub fn ihlal(vektor: u64) -> ! {
    unsafe { konsey_cekirdege_don(IHLAL_TABANI + vektor) }
}

// ---------------------------------------------------------------- sistem çağrıları

pub const SYS_CIKIS: u64 = 0;
pub const SYS_YAZ: u64 = 1;
pub const SYS_UYKU_MS: u64 = 2;
pub const SYS_ZAMAN_MS: u64 = 3;
pub const SYS_RASTGELE: u64 = 4;
const HATA: u64 = u64::MAX;

/// Kullanıcının verdiği [ptr, ptr+len) aralığının tamamen kullanıcı alanında ve eşlenmiş
/// (USER, gerekirse WRITABLE) olduğunu doğrular.
fn kullanici_araligi_gecerli(ptr: u64, len: u64, yazilacak: bool) -> bool {
    let Some(son) = ptr.checked_add(len) else { return false };
    if len == 0 || ptr < KULLANICI_BASI || son > KULLANICI_SONU {
        return false;
    }
    let koruma = AKTIF.lock();
    let Some(aktif) = koruma.as_ref() else { return false };
    let mut sayfa = ptr & !0xFFF;
    while sayfa < son {
        match aktif.tablo.translate(VirtAddr::new(sayfa)) {
            TranslateResult::Mapped { flags, .. } => {
                if !flags.contains(PageTableFlags::USER_ACCESSIBLE) || (yazilacak && !flags.contains(PageTableFlags::WRITABLE)) {
                    return false;
                }
            }
            _ => return false,
        }
        sayfa += 4096;
    }
    true
}

extern "C" fn sistem_cagrisi(no: u64, a1: u64, a2: u64, _a3: u64, _a4: u64, _a5: u64) -> u64 {
    match no {
        SYS_CIKIS => unsafe { konsey_cekirdege_don(a1) },
        SYS_YAZ => {
            if a2 > 4096 || !kullanici_araligi_gecerli(a1, a2, false) {
                return HATA;
            }
            let mut bayt = alloc::vec![0u8; a2 as usize];
            unsafe { kullanicidan_kopyala(a1, &mut bayt) };
            let metin = alloc::string::String::from_utf8_lossy(&bayt);
            // sayfa betiklerinin iletileri ekrana değil yalnızca seri porta
            if MOTORDA.load(Ordering::Relaxed) {
                seri_yazdirln!("{}", metin.trim_end());
            } else {
                crate::yazdir!("{}", metin);
            }
            a2
        }
        SYS_UYKU_MS => {
            let bitis = gorev::simdi_ms().saturating_add(a1.min(60_000));
            interrupts::enable();
            while gorev::simdi_ms() < bitis {
                x86_64::instructions::hlt();
            }
            interrupts::disable();
            0
        }
        SYS_ZAMAN_MS => gorev::simdi_ms(),
        SYS_RASTGELE => {
            if a2 > 256 || !kullanici_araligi_gecerli(a1, a2, true) {
                return HATA;
            }
            let mut gecici = [0u8; 256];
            rng::doldur(&mut gecici[..a2 as usize]);
            unsafe { kullaniciya_kopyala(&gecici[..a2 as usize], a1) };
            gecici.fill(0);
            0
        }
        _ => HATA,
    }
}

/// Seri porta yazar: süreç sonlandırma bildirimi için (ekran kilidine dokunmaz).
pub fn ihlal_gunlugu(vektor: u64, ayrinti: core::fmt::Arguments) {
    seri_yazdirln!("[kullanıcı süreci ihlali] vektör {}: {}", vektor, ayrinti);
}

pub fn sonucu_yazdir(ad: &str, s: &Sonuc) {
    match s {
        Sonuc::Cikti(k) => yazdirln!("[süreç {}] normal çıktı, kod {}", ad, k),
        Sonuc::Ihlal(v) => yazdirln!("[süreç {}] İHLAL: istisna vektörü {} -> süreç sonlandırıldı, çekirdek ayakta", ad, v),
    }
}

#[allow(dead_code)]
fn _kullanilmayanlar(_: PhysAddr) {}

/// Açılış sınaması: küçük bir sayfanın betiği sayfayı değiştirebiliyor mu, matematik doğru mu?
pub fn motor_sinamasi() -> bool {
    const SAYFA: &str = "<html><body><p id=a></p></body></html>";
    const KOD: &str = "document.getElementById('a').textContent=[Math.pow(2,10),Math.sin(1).toFixed(6),Math.sqrt(16),Math.floor(-1.5),0.1+0.2,(1234.5678).toFixed(2),Math.log(Math.E),7%3,parseFloat('3.14')*2,Math.pow(2,0.5).toFixed(8)].join(' ')";
    let mut girdi = Vec::new();
    for s in [include_str!("../../js/dom.js"), SAYFA, "https://sinama.test/"] {
        girdi.extend_from_slice(&(s.len() as u32).to_le_bytes());
        girdi.extend_from_slice(s.as_bytes());
        girdi.push(0);
    }
    girdi.extend_from_slice(&1u32.to_le_bytes());
    girdi.extend_from_slice(&(KOD.len() as u32).to_le_bytes());
    girdi.extend_from_slice(KOD.as_bytes());
    girdi.push(0);
    girdi.extend_from_slice(&[0; 8]); // yanıt ve tıklama yok
    match motor_calistir(&girdi, 1_700_000_000_000) {
        Ok(v) => {
            let v = alloc::string::String::from_utf8_lossy(&v);
            seri_yazdirln!("[js sınama] {}", v);
            v.contains("<p id=\"a\">1024 0.841471 4 -2 0.30000000000000004 1234.57 1 1 6.28 1.41421356</p>")
        }
        Err(e) => {
            seri_yazdirln!("[js sınama] {}", e);
            false
        }
    }
}
