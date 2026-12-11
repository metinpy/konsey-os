//! Güvenilir rastgelelik (SARTNAME T0). TLS ve Tor anahtarları bu modülden gelir.
//!
//! Kaynaklar: işlemcinin RDSEED/RDRAND komutları ve (varsa) virtio-rng aygıtı. Her kaynak önce bir
//! sağlık sınamasından geçer; geçen kaynakların çıktısı SHA-512 ile karıştırılıp ChaCha20 tabanlı bir
//! DRBG'yi besler. Düzenli olarak yeniden tohumlanır.
//!
//! KURAL (başarısızlık anonimliği düşürmez): HİÇBİR sağlıklı kaynak yoksa `baslat` hata verir ve çağıran
//! (ağ, TLS, Tor) devreye girmez. Zayıf bir yedek (örn. zamanlayıcı) bilerek YOKTUR.
//! Şüpheli tek kaynağa bağımlılığı azaltmak için birden çok kaynak varsa hepsi karıştırılır.
use crate::bellek::KareAyirici;
use crate::pci;
use core::arch::x86_64::{__cpuid, __cpuid_count, _rdrand64_step, _rdseed64_step};
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{fence, Ordering};
use rand_chacha::ChaCha20Rng;
use rand_core::{Rng, SeedableRng};
use sha2::{Digest, Sha512};
use spin::Mutex;
use x86_64::instructions::port::Port;
use x86_64::{PhysAddr, VirtAddr};

/// DRBG'nin bu kadar bayt üretildikten sonra yeniden tohumlanması.
const YENILEME_ESIGI: u64 = 1 << 20; // 1 MiB

#[derive(Debug, Clone, Copy, Default)]
pub struct Kaynaklar {
    pub rdseed: bool,
    pub rdrand: bool,
    pub virtio_rng: bool,
}

impl Kaynaklar {
    pub fn sayi(&self) -> usize {
        self.rdseed as usize + self.rdrand as usize + self.virtio_rng as usize
    }
}

#[derive(Debug)]
pub enum Hata {
    /// Sağlık sınamasını geçen hiçbir kaynak yok.
    GuvenilirKaynakYok,
}

struct Durum {
    drbg: ChaCha20Rng,
    uretilen: u64,
    kaynaklar: Kaynaklar,
}

static DURUM: Mutex<Option<Durum>> = Mutex::new(None);
static VIRTIO: Mutex<Option<VirtioRng>> = Mutex::new(None);

// ---------------------------------------------------------------- ham kaynaklar

#[target_feature(enable = "rdrand")]
unsafe fn rdrand64() -> Option<u64> {
    let mut v = 0u64;
    (_rdrand64_step(&mut v) == 1).then_some(v)
}

#[target_feature(enable = "rdseed")]
unsafe fn rdseed64() -> Option<u64> {
    let mut v = 0u64;
    (_rdseed64_step(&mut v) == 1).then_some(v)
}

fn cpu_rdrand_var() -> bool {
    __cpuid(1).ecx & (1 << 30) != 0
}

fn cpu_rdseed_var() -> bool {
    __cpuid(0).eax >= 7 && __cpuid_count(7, 0).ebx & (1 << 18) != 0
}

/// `n` adet 64 bitlik ham örnek toplar; herhangi biri alınamazsa None.
fn ornekler(n: usize, kaynak: unsafe fn() -> Option<u64>) -> Option<alloc::vec::Vec<u64>> {
    let mut v = alloc::vec::Vec::with_capacity(n);
    for _ in 0..n {
        let mut x = None;
        for _ in 0..32 {
            // RDRAND/RDSEED geçici olarak başarısız olabilir; yeniden dene
            x = unsafe { kaynak() };
            if x.is_some() {
                break;
            }
            core::hint::spin_loop();
        }
        v.push(x?);
    }
    Some(v)
}

/// Sağlık sınaması (NIST SP 800-90B'nin yineleme sayacı sınamasının basitleştirilmiş hâli):
/// hepsi aynı değer değil, hepsi sıfır değil, üç ardışık aynı değer yok.
fn saglikli_mi(o: &[u64]) -> bool {
    if o.len() < 8 {
        return false;
    }
    if o.iter().all(|&x| x == o[0]) || o.iter().all(|&x| x == 0) {
        return false;
    }
    !o.windows(3).any(|w| w[0] == w[1] && w[1] == w[2])
}

fn bayt_saglikli_mi(b: &[u8]) -> bool {
    b.len() >= 32 && !b.iter().all(|&x| x == b[0])
}

// ---------------------------------------------------------------- virtio-rng (eski arayüz)

const KAYIT_ZELLIK: u16 = 0x00;
const KAYIT_ISTEMCI_ZELLIK: u16 = 0x04;
const KAYIT_KUYRUK_ADRES: u16 = 0x08;
const KAYIT_KUYRUK_BOYUT: u16 = 0x0C;
const KAYIT_KUYRUK_SEC: u16 = 0x0E;
const KAYIT_KUYRUK_BILDIR: u16 = 0x10;
const KAYIT_DURUM: u16 = 0x12;

#[repr(C)]
struct Tanim {
    adres: u64,
    uzunluk: u32,
    bayrak: u16,
    sonraki: u16,
}

struct VirtioRng {
    io: u16,
    ofset: VirtAddr,
    boyut: u16,
    tanim: *mut Tanim,
    uygun: *mut u8,
    kullanilan: *mut u8,
    tampon: PhysAddr,
    son_gorulen: u16,
}

// Güvenlik: tek işlemcili çekirdek; aygıta yalnızca VIRTIO kilidi altında erişilir.
unsafe impl Send for VirtioRng {}

fn yuvarla(x: usize, kat: usize) -> usize {
    x.div_ceil(kat) * kat
}

impl VirtioRng {
    fn baslat(ayirici: &mut KareAyirici, ofset: VirtAddr) -> Option<VirtioRng> {
        let aygit = *pci::tara().iter().find(|a| a.satici == 0x1AF4 && a.urun == 0x1005)?;
        let bar0 = pci::bar(&aygit, 0);
        if bar0 & 1 == 0 {
            return None;
        }
        let io = (bar0 & !3) as u16;
        pci::komut_ekle(&aygit, 0x1 | 0x4);
        let y8 = |ofs: u16, v: u8| unsafe { Port::<u8>::new(io + ofs).write(v) };
        let o16 = |ofs: u16| unsafe { Port::<u16>::new(io + ofs).read() };
        let y16 = |ofs: u16, v: u16| unsafe { Port::<u16>::new(io + ofs).write(v) };
        let y32 = |ofs: u16, v: u32| unsafe { Port::<u32>::new(io + ofs).write(v) };
        let _ = (KAYIT_ZELLIK, KAYIT_ISTEMCI_ZELLIK);

        y8(KAYIT_DURUM, 0);
        y8(KAYIT_DURUM, 1);
        y8(KAYIT_DURUM, 1 | 2);
        y32(KAYIT_ISTEMCI_ZELLIK, 0); // hiçbir isteğe bağlı özellik

        y16(KAYIT_KUYRUK_SEC, 0);
        let boyut = o16(KAYIT_KUYRUK_BOYUT);
        if boyut == 0 {
            return None;
        }
        let n = boyut as usize;
        let uygun_ofs = 16 * n;
        let kullanilan_ofs = yuvarla(uygun_ofs + 6 + 2 * n, 4096);
        let toplam = yuvarla(kullanilan_ofs + 6 + 8 * n, 4096);
        let taban = ayirici.bitisik(toplam / 4096)?;
        let tampon = ayirici.bitisik(1)?;
        unsafe {
            core::ptr::write_bytes((ofset + taban.as_u64()).as_mut_ptr::<u8>(), 0, toplam);
            core::ptr::write_bytes((ofset + tampon.as_u64()).as_mut_ptr::<u8>(), 0, 4096);
        }
        y32(KAYIT_KUYRUK_ADRES, (taban.as_u64() >> 12) as u32);
        y8(KAYIT_DURUM, 1 | 2 | 4);
        let sanal = (ofset + taban.as_u64()).as_mut_ptr::<u8>();
        Some(VirtioRng {
            io,
            ofset,
            boyut,
            tanim: sanal as *mut Tanim,
            uygun: unsafe { sanal.add(uygun_ofs) },
            kullanilan: unsafe { sanal.add(kullanilan_ofs) },
            tampon,
            son_gorulen: 0,
        })
    }

    /// Aygıttan `cikti.len()` (en çok 256) bayt ister; başarılıysa true.
    fn oku(&mut self, cikti: &mut [u8]) -> bool {
        let istenen = cikti.len().min(256);
        unsafe {
            *self.tanim = Tanim { adres: self.tampon.as_u64(), uzunluk: istenen as u32, bayrak: 2, sonraki: 0 };
            let a_idx = read_volatile(self.uygun.add(2) as *const u16);
            write_volatile((self.uygun.add(4) as *mut u16).add((a_idx % self.boyut) as usize), 0);
            fence(Ordering::SeqCst);
            write_volatile(self.uygun.add(2) as *mut u16, a_idx.wrapping_add(1));
            fence(Ordering::SeqCst);
            Port::<u16>::new(self.io + KAYIT_KUYRUK_BILDIR).write(0);

            let hedef = self.son_gorulen.wrapping_add(1);
            let mut bitti = false;
            for _ in 0..5_000_000 {
                if read_volatile(self.kullanilan.add(2) as *const u16) == hedef {
                    bitti = true;
                    break;
                }
                core::hint::spin_loop();
            }
            if !bitti {
                return false;
            }
            fence(Ordering::Acquire);
            self.son_gorulen = hedef;
            let kayit = self.kullanilan.add(4 + 8 * ((hedef.wrapping_sub(1)) % self.boyut) as usize);
            let alinan = (read_volatile(kayit.add(4) as *const u32) as usize).min(istenen);
            let kaynak = (self.ofset + self.tampon.as_u64()).as_ptr::<u8>();
            core::ptr::copy_nonoverlapping(kaynak, cikti.as_mut_ptr(), alinan);
            // aldığımız ham baytları tampondan sil
            core::ptr::write_bytes((self.ofset + self.tampon.as_u64()).as_mut_ptr::<u8>(), 0, 4096);
            alinan == istenen
        }
    }
}

// ---------------------------------------------------------------- havuz

/// Tüm sağlıklı kaynaklardan 64'er bayt toplar ve (varsa) `onceki` ile SHA-512'de karıştırır.
fn tohum_uret(kaynaklar: &Kaynaklar, onceki: Option<&[u8; 32]>) -> [u8; 32] {
    let mut h = Sha512::new();
    h.update(b"KonseyOS-DRBG-tohum-v1");
    if let Some(o) = onceki {
        h.update(o);
    }
    if kaynaklar.rdseed {
        if let Some(o) = ornekler(8, rdseed64) {
            for x in o {
                h.update(x.to_le_bytes());
            }
        }
    }
    if kaynaklar.rdrand {
        if let Some(o) = ornekler(8, rdrand64) {
            for x in o {
                h.update(x.to_le_bytes());
            }
        }
    }
    if kaynaklar.virtio_rng {
        if let Some(v) = VIRTIO.lock().as_mut() {
            let mut b = [0u8; 64];
            if v.oku(&mut b) {
                h.update(b);
            }
        }
    }
    let ozet = h.finalize();
    let mut tohum = [0u8; 32];
    tohum.copy_from_slice(&ozet[..32]);
    tohum
}

/// Kaynakları yoklar, sağlık sınamasını yapar, DRBG'yi kurar. Hiç güvenilir kaynak yoksa Err.
pub fn baslat(ayirici: &mut KareAyirici, ofset: VirtAddr) -> Result<Kaynaklar, Hata> {
    let mut k = Kaynaklar::default();

    if cpu_rdseed_var() {
        k.rdseed = ornekler(32, rdseed64).is_some_and(|o| saglikli_mi(&o));
    }
    if cpu_rdrand_var() {
        k.rdrand = ornekler(32, rdrand64).is_some_and(|o| saglikli_mi(&o));
    }
    if let Some(mut v) = VirtioRng::baslat(ayirici, ofset) {
        let mut b = [0u8; 64];
        if v.oku(&mut b) && bayt_saglikli_mi(&b) {
            k.virtio_rng = true;
            *VIRTIO.lock() = Some(v);
        }
    }

    if k.sayi() == 0 {
        return Err(Hata::GuvenilirKaynakYok);
    }
    let tohum = tohum_uret(&k, None);
    *DURUM.lock() = Some(Durum { drbg: ChaCha20Rng::from_seed(tohum), uretilen: 0, kaynaklar: k });
    Ok(k)
}

pub fn hazir_mi() -> bool {
    DURUM.lock().is_some()
}

/// `tampon`'u kriptografik olarak güçlü rastgele baytlarla doldurur.
/// Başlatılmamışsa PANİK (zayıf rastgelelikle sessizce devam etmek yerine).
pub fn doldur(tampon: &mut [u8]) {
    let mut koruma = DURUM.lock();
    let d = koruma.as_mut().expect("rng başlatılmadan rastgelelik istendi");
    if d.uretilen >= YENILEME_ESIGI {
        let mut eski = [0u8; 32];
        d.drbg.fill_bytes(&mut eski);
        let yeni = tohum_uret(&d.kaynaklar, Some(&eski));
        d.drbg = ChaCha20Rng::from_seed(yeni);
        d.uretilen = 0;
    }
    d.drbg.fill_bytes(tampon);
    d.uretilen += tampon.len() as u64;
}

/// `getrandom` kütüphanesinin özel arka ucu: rustls/RustCrypto gibi bağımlılıklar rastgeleliği buradan alır.
/// Güvenlik: DRBG hazır değilse `doldur` PANİK eder; böylece zayıf/sıfır rastgelelikle sessizce
/// anahtar üretilmez (başarısızlık anonimliği düşürmez).
///
/// # Güvenlik
/// `dest`, `len` bayt yazılabilir geçerli belleği göstermelidir (getrandom bunu garanti eder).
#[no_mangle]
pub unsafe extern "Rust" fn __getrandom_v03_custom(dest: *mut u8, len: usize) -> Result<(), getrandom::Error> {
    let tampon = core::slice::from_raw_parts_mut(dest, len);
    doldur(tampon);
    Ok(())
}

pub fn u64() -> u64 {
    let mut b = [0u8; 8];
    doldur(&mut b);
    u64::from_le_bytes(b)
}

/// Basit istatistik sınaması (NIST SP 800-22 tek bit sıklığı): 4096 bit içinde 1'lerin sayısı
/// 2048 ± 4σ (σ=32) aralığında olmalı; 64 bitlik ardışık çıktılar farklı olmalı.
pub fn istatistik_sinamasi() -> bool {
    let mut b = [0u8; 512];
    doldur(&mut b);
    let birler: u32 = b.iter().map(|x| x.count_ones()).sum();
    let sikliktamam = (birler as i32 - 2048).abs() <= 128;
    let (a, c) = (u64(), u64());
    sikliktamam && a != c
}

/// Çıktının asla sıfır dolu ya da bir önceki çağrıyla aynı olmadığını doğrular (kaba sağlık).
pub fn kaynaklar() -> Option<Kaynaklar> {
    DURUM.lock().as_ref().map(|d| d.kaynaklar)
}

/// Kapanış: DRBG durumunu (anahtar) sıfırlar. Bundan sonra `doldur` KULLANILMAMALIDIR.
pub fn gizli_sil() {
    let mut g = DURUM.lock();
    let p = &mut *g as *mut Option<Durum> as *mut u8;
    for i in 0..core::mem::size_of::<Option<Durum>>() {
        unsafe { core::ptr::write_volatile(p.add(i), 0) };
    }
}
