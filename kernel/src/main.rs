//! KonseyOS çekirdeği (Rust, sıfırdan).
//! Aşama 1: açılış, seri günlük, Türkçe ekran yazısı, panik işleyicisi.
//! Aşama 2: GDT/IDT, istisnalar, 100 Hz zamanlayıcı, klavye.
//! Aşama 3: sayfa tablosu, kare ayırıcı, çekirdek yığını; serbest bırakılan bellek sıfırlanır.
//! Aşama 4a: async görev yürütücüsü (işbirlikçi çoklu görev).
//! Aşama 5: PCI, virtio-net (rastgele MAC), TCP/IP (smoltcp), async TCP arayüzü.
#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

extern crate alloc;

use alloc::{boxed::Box, string::String, vec::Vec};
use bootloader_api::{
    config::Mapping, entry_point, info::MemoryRegionKind, info::MemoryRegions, BootInfo, BootloaderConfig,
};
use core::fmt::{self, Write};
use core::panic::PanicInfo;
use x86_64::VirtAddr;

/// Yalnızca seri porta yazar (kesme işleyicilerinde güvenlidir; ekran kilidine dokunmaz).
#[macro_export]
macro_rules! seri_yazdirln {
    ($($arg:tt)*) => {{
        use core::fmt::Write as _;
        let _ = writeln!($crate::seri::Seri, $($arg)*);
    }};
}

#[macro_export]
macro_rules! yazdir {
    ($($arg:tt)*) => ($crate::_yazdir(format_args!($($arg)*)));
}

#[macro_export]
macro_rules! yazdirln {
    () => ($crate::yazdir!("\n"));
    ($($arg:tt)*) => ($crate::yazdir!("{}\n", format_args!($($arg)*)));
}

mod ag;
mod apic;
mod bellek;
mod cikis;
mod css;
mod e1000;
mod ekran;
mod fuzz;
mod fare;
mod gdt;
mod grafik;
mod gorev;
mod guc;
mod html;
mod kabuk;
mod kat;
mod klavye;
mod kullanici;
mod kesme;
mod masaustu;
mod pci;
#[cfg(feature = "rapor")]
mod rapor;
mod resim;
mod rng;
mod ses;
mod seri;
mod tarayici;
mod tanilama;
mod tcpip;
mod usb;
mod video;
mod tls;
mod tls_tor;
mod tor;
mod tor_sertifika;
mod tor_devre;
mod tor_akis;
mod tor_dizin;
mod tor_https;
mod tor_guven;
mod tor_uzlasi;
mod zaman;

/// Açılış (kabuk başlamadan önceki) çıktının kaydı;  komutu gösterir. Statik: yığın hazır olmadan da çalışır.
pub struct AcilisGunlugu {
    pub veri: [u8; 24_576],
    pub uzunluk: usize,
    pub acik: bool,
}

pub static ACILIS: spin::Mutex<AcilisGunlugu> = spin::Mutex::new(AcilisGunlugu { veri: [0; 24_576], uzunluk: 0, acik: true });

impl fmt::Write for AcilisGunlugu {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let n = s.len().min(self.veri.len() - self.uzunluk);
        self.veri[self.uzunluk..self.uzunluk + n].copy_from_slice(&s.as_bytes()[..n]);
        self.uzunluk += n;
        Ok(())
    }
}

impl AcilisGunlugu {
    pub fn metin(&self) -> String {
        String::from_utf8_lossy(&self.veri[..self.uzunluk]).into_owned()
    }
}

pub fn _yazdir(args: fmt::Arguments) {
    let _ = seri::Seri.write_fmt(args);
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut g = ACILIS.lock();
        if g.acik {
            let _ = g.write_fmt(args);
        }
    });
    // Ekran kilidi alınırken kesmeler kapatılır (kilitlenmeyi önlemek için).
    x86_64::instructions::interrupts::without_interrupts(|| {
        if let Some(e) = ekran::EKRAN.lock().as_mut() {
            let _ = e.write_fmt(args);
        }
    });
}

/// Kullanıcı modu programları (calistir.sh bunları önce derler).
static HELLO: &[u8] = include_bytes!("../../target/x86_64-unknown-none/release/hello");
static KOTU: &[u8] = include_bytes!("../../target/x86_64-unknown-none/release/kotu");

const AYAR: BootloaderConfig = {
    let mut c = BootloaderConfig::new_default();
    // video çözücü derin yığın kullanır (256 KiB taşıyordu: çift hata)
    c.kernel_stack_size = 2 * 1024 * 1024;
    // Tüm fiziksel belleği sanal adres uzayına eşle (sayfa tablosuna ve DMA tamponlarına erişmek için).
    c.mappings.physical_memory = Some(Mapping::Dynamic);
    c
};

entry_point!(cekirdek_ana, config = &AYAR);

fn cekirdek_ana(bilgi: &'static mut BootInfo) -> ! {
    seri::baslat();

    if let Some(fb) = bilgi.framebuffer.as_mut() {
        *ekran::EKRAN.lock() = Some(ekran::Ekran::yeni(fb));
    }
    #[cfg(not(feature = "tanilama"))]
    masaustu::acilis_ekrani();

    yazdirln!("KonseyOS çekirdeği v0.4");
    yazdirln!("=======================");
    yazdirln!();

    // ---- Aşama 2: istisnalar ve kesmeler
    gdt::baslat();
    kesme::baslat();
    x86_64::instructions::interrupts::int3();
    yazdirln!("[tamam] GDT/IDT yüklendi, breakpoint istisnası işlendi");
    masaustu::ilerleme(10, "Kesmeler ve zamanlayıcı");
    #[cfg(not(feature = "tanilama"))]
    {
        kesme::kesmeleri_ac();
        yazdirln!("[tamam] Zamanlayıcı {} Hz, klavye kesmesi açık", kesme::PIT_HZ);
    }

    // ---- Aşama 3: bellek
    let bolgeler: &'static MemoryRegions = &bilgi.memory_regions;
    let kullanilabilir: u64 = bolgeler
        .iter()
        .filter(|b| b.kind == MemoryRegionKind::Usable)
        .map(|b| b.end - b.start)
        .sum();
    yazdirln!("[tamam] Kullanılabilir bellek: {} MiB", kullanilabilir / (1024 * 1024));

    let ofset = VirtAddr::new(
        bilgi
            .physical_memory_offset
            .into_option()
            .expect("önyükleyici fiziksel bellek eşlemesini vermedi"),
    );
    guc::baslat(ofset.as_u64(), bilgi.rsdp_addr.into_option());
    {
        // Hangi 4. düzey (L4) girdileri dolu? Kullanıcı adres aralığı seçmek için gösterilir.
        use x86_64::registers::control::Cr3;
        use x86_64::structures::paging::PageTable;
        let (l4, _) = Cr3::read();
        let tablo: &PageTable = unsafe { &*(ofset + l4.start_address().as_u64()).as_ptr() };
        yazdir!("[bilgi] dolu L4 girdileri:");
        for i in 0..512 {
            if !tablo[i].is_unused() {
                yazdir!(" {}", i);
            }
        }
        yazdirln!();
    }
    let mut esleyici = unsafe { bellek::sayfa_tablosu(ofset) };
    let mut ayirici = unsafe { bellek::KareAyirici::yeni(bolgeler) };
    bellek::yigin_baslat(&mut esleyici, &mut ayirici, kullanilabilir).expect("yığın başlatılamadı");
    yazdirln!("[tamam] Çekirdek yığını hazır: {} KiB", bellek::yigin_boyu() / 1024);
    masaustu::ilerleme(25, "Bellek hazır");

    #[cfg(feature = "tanilama")]
    tanilama::calistir(ofset, bilgi.rsdp_addr.into_option(), bolgeler, &mut esleyici, &mut ayirici);

    // ---- Kesme yolu: UEFI düzenlerinde eski PIC kesmeleri işlemciye ulaşmayabilir (LINT0 maskeli)
    match apic::sanal_kablo_ac(&mut esleyici, &mut ayirici) {
        Ok(d) => yazdirln!("[tamam] Yerel APIC sanal kablo kipi açıldı (x2apic={})", d.x2apic),
        Err(e) => yazdirln!("[uyarı] APIC ayarlanamadı: {}", e),
    }
    if !kesme::zamanlayici_calisiyor() {
        panic!("zamanlayıcı kesmesi gelmiyor: bu düzende kesme yolu (IOAPIC/APIC zamanlayıcısı) kurulmalı");
    }
    yazdirln!("[tamam] Zamanlayıcı kesmesi doğrulandı (tik geliyor)");
    masaustu::ilerleme(35, "Zamanlayıcı doğrulandı");

    let kutu = Box::new(41);
    let mut sayilar = Vec::new();
    for i in 1..=8 {
        sayilar.push(i * i);
    }
    let metin = String::from("ığüşöç İĞÜŞÖÇ");
    yazdirln!("[tamam] Box={}  Vec={:?}  String={}", *kutu + 1, sayilar, metin);
    drop((kutu, sayilar, metin));

    yazdirln!(
        "[{}] Serbest bırakılan bellek sıfırlanıyor (SARTNAME G6)",
        if sifirlama_testi() { "tamam" } else { "BAŞARISIZ" }
    );

    // ---- T0: kripto kendi kendine sınamalar ve güvenilir rastgelelik
    yazdirln!();
    yazdirln!("Kripto bilinen-cevap sınamaları:");
    masaustu::ilerleme(45, "Kripto bilinen-cevap sınamaları");
    let (toplam, gecen) = kat::calistir();
    masaustu::ilerleme(60, "Rastgelelik kaynakları");
    let kat_tamam = toplam == gecen;
    let guvenli_rastgelelik = match rng::baslat(&mut ayirici, ofset) {
        Ok(k) => {
            yazdirln!(
                "[tamam] Rastgelelik kaynakları: RDSEED={} RDRAND={} virtio-rng={}",
                k.rdseed, k.rdrand, k.virtio_rng
            );
            let ist = rng::istatistik_sinamasi();
            yazdirln!("[{}] DRBG istatistik sınaması", if ist { "tamam" } else { "BAŞARISIZ" });
            ist
        }
        Err(e) => {
            yazdirln!("[ENGEL] güvenilir rastgelelik kaynağı yok: {:?}", e);
            false
        }
    };

    // ---- Aşama 4b: kullanıcı modu (ring 3), süreçler, sistem çağrıları, izolasyon sınamaları
    masaustu::ilerleme(70, "Süreç yalıtımı sınamaları");
    kullanici::baslat();
    kullanici::havuz_ayir(&mut ayirici, ofset);
    {
        let (nx, smep, smap) = kullanici::korumalar();
        yazdirln!("[{}] CPU korumaları (geri okundu): NX={} SMEP={} SMAP={}", if nx { "tamam" } else { "UYARI" }, nx, smep, smap);
    }
    yazdirln!();
    yazdirln!("Kullanıcı modu (ring 3) sınamaları:");
    let sinamalar: [(&str, &[u8], u64); 8] = [
        ("hello", HELLO, 0x1234),
        ("kotu/1 çekirdek yığınını oku", KOTU, 1),
        ("kotu/2 çekirdek kodunu oku", KOTU, 2),
        ("kotu/3 hlt", KOTU, 3),
        ("kotu/4 G/Ç portu", KOTU, 4),
        ("kotu/5 kod sayfasına yaz", KOTU, 5),
        ("kotu/6 kötü işaretçi", KOTU, 6),
        ("kotu/7 sıfıra böl", KOTU, 7),
    ];
    let mut izolasyon_tamam = true;
    for (ad, elf, arg) in sinamalar {
        yazdirln!("> {}", ad);
        match kullanici::calistir(elf, arg, &mut ayirici, ofset) {
            Ok(s) => {
                kullanici::sonucu_yazdir(ad, &s);
                // hello normal çıkmalı (42); kotu/6 normal çıkmalı (çağrılar reddedildi); diğer kotu'lar ihlalle bitmeli
                let beklenen_ok = match (ad.starts_with("hello"), ad.starts_with("kotu/6")) {
                    (true, _) => matches!(s, kullanici::Sonuc::Cikti(42)),
                    (_, true) => matches!(s, kullanici::Sonuc::Cikti(0)),
                    _ => matches!(s, kullanici::Sonuc::Ihlal(_)),
                };
                izolasyon_tamam &= beklenen_ok;
            }
            Err(e) => {
                yazdirln!("[süreç {}] yüklenemedi: {:?}", ad, e);
                izolasyon_tamam = false;
            }
        }
    }
    yazdirln!(
        "[{}] kullanıcı modu ve izolasyon sınamaları",
        if izolasyon_tamam { "tamam" } else { "BAŞARISIZ" }
    );
    {
        let ok = kullanici::motor_sinamasi();
        yazdirln!("  [{}] JavaScript motoru (ayrı süreçte: sayfayı değiştirme, matematik)", if ok { "tamam" } else { "BAŞARISIZ" });
    }

    // ---- Aşama 5: ağ aygıtı. Kripto sınamaları geçmeden ve güvenilir rastgelelik olmadan AÇILMAZ
    // (başarısızlık anonimliği düşürmez: rastgele MAC/port ve ileride TLS/Tor anahtarları buna bağlı).
    masaustu::ilerleme(88, "Ağ aygıtı aranıyor");
    let mut ag_acik = false;
    if kat_tamam && guvenli_rastgelelik {
        match ag::Ag::baslat(&mut esleyici, &mut ayirici, ofset) {
            Some(aygit) => {
                yazdirln!(
                    "[tamam] ağ aygıtı bulundu: {}; donanım MAC kullanılmıyor, rastgele MAC: {:02x?}",
                    aygit.ad(),
                    aygit.mac()
                );
                if !aygit.baglanti_var() {
                    yazdirln!("[uyarı] ağ kartında fiziksel bağlantı (link) YOK: kablo takılı mı? (ya da sürücü bu donanımı henüz başlatamıyor)");
                }
                tcpip::kur(aygit);
                ag_acik = true;
            }
            None => yazdirln!("[uyarı] desteklenen ağ aygıtı bulunamadı (virtio-net, Intel e1000 ailesi)"),
        }
    } else {
        yazdirln!("[ENGEL] Ağ BAŞLATILMADI: kripto sınamaları veya güvenilir rastgelelik sağlanamadı.");
    }

    // ---- USB klavye/fare (xHCI): PS/2 olmayan makineler için
    masaustu::ilerleme(92, "USB aygıtları");
    let usb_ozet = usb::baslat(&mut esleyici, &mut ayirici, ofset);
    yazdirln!("[bilgi] USB: {}", usb_ozet);

    // ---- ses çıkışı (yalnızca çalma; mikrofon yolu kurulmaz)
    let ses_ozet = ses::baslat(&mut esleyici, &mut ayirici, ofset);
    yazdirln!("[bilgi] ses: {}", ses_ozet);

    // ---- çift tampon: titremeyi ve yavaş çerçeve belleği okumalarını önler (ayrılamazsa doğrudan çizilir)
    {
        let boy = x86_64::instructions::interrupts::without_interrupts(|| ekran::EKRAN.lock().as_ref().map(|e| e.cerceve_boyu()).unwrap_or(0));
        match ayirici.bitisik(boy.div_ceil(4096)).filter(|_| boy > 0) {
            Some(p) => {
                let arka: &'static mut [u8] = unsafe { core::slice::from_raw_parts_mut((ofset + p.as_u64()).as_mut_ptr::<u8>(), boy) };
                x86_64::instructions::interrupts::without_interrupts(|| {
                    if let Some(e) = ekran::EKRAN.lock().as_mut() {
                        e.arka_ayarla(arka);
                    }
                });
                yazdirln!("[bilgi] çift tampon açık ({} KiB)", boy / 1024);
                // ekrana yazmayı hızlandır ve farkı ölç (gerçek donanımda görülebilsin)
                let hiz = x86_64::instructions::interrupts::without_interrupts(|| {
                    ekran::EKRAN.lock().as_mut().map(|e| {
                        let once = e.tam_kopya_cevrimi();
                        let (bas, uzunluk) = e.cerceve_araligi();
                        let acildi = unsafe { bellek::yazma_birlestir(ofset, bas, uzunluk) };
                        (acildi, once, e.tam_kopya_cevrimi())
                    })
                });
                if let Some((true, once, sonra)) = hiz {
                    yazdirln!("[bilgi] ekran yazma birleştirme açık: tam kare {} -> {} bin çevrim", once / 1000, sonra / 1000);
                }
            }
            None => seri_yazdirln!("[uyarı] çift tampon için bellek yok; doğrudan çizilecek"),
        }
    }

    // ---- Kabuk: açılış günlüğü kaydedilir, ekran silinir, geri kaydırma açılır, kabuk başlar
    masaustu::ilerleme(97, "Masaüstü hazırlanıyor");
    let sorun = !kat_tamam || !guvenli_rastgelelik || !izolasyon_tamam;
    let gunluk = ACILIS.lock().metin();
    ACILIS.lock().acik = false;
    #[cfg(not(feature = "tanilama"))]
    {
        // Sorun varsa (kripto sınaması, rastgelelik ya da yalıtım) masaüstü AÇILMAZ: açılış günlüğü metin kipinde gösterilir.
        if sorun || !masaustu::baslat() {
            masaustu::metin_kipine_don(if sorun { Some(gunluk) } else { None });
            if sorun {
                yazdirln!("\n\x04Açılış sınamalarından biri BAŞARISIZ: masaüstü açılmadı. Günlüğü yukarıda inceleyin.\x02\n");
            }
        }
    }
    #[cfg(feature = "tanilama")]
    let _ = (sorun, gunluk);
    if let Some(e) = ekran::EKRAN.lock().as_mut() {
        e.gecmis_ac();
        e.sil();
    }
    #[cfg(feature = "rapor")]
    {
        yazdirln!("\x04SINAMA SÜRÜMÜ: günlük ve donanım durumu yerel ağa yayınlanıyor. ANONİM DEĞİLDİR.\x02");
        gorev::baslat(rapor::gorev());
    }
    gorev::baslat(kabuk::calistir(ag_acik));
    gorev::calistir()
}

/// Görev C: DHCP ile adres al, ana makinedeki sunucuya bağlan, veri alışverişi yap, bağlantıyı kapat.
/// Görev C (T6 sınaması): DHCP ile adres al; çıkış filtresi uygulama yolunu ENGELLEMELİ.
/// (Önceki sürüm ana makinedeki sunucuya doğrudan TCP açardı; artık böyle bir yol YOKTUR.)
#[allow(dead_code)]
async fn ag_sinamasi() {
    match tcpip::adres_bekle(15_000).await {
        Ok(a) => yazdirln!("[görev C] DHCP adresi: {}", a),
        Err(e) => {
            yazdirln!("[görev C] adres alınamadı: {:?}", e);
            return;
        }
    }
    // 1) ham sızıntı çerçeveleri doğrudan cihaz katmanına verilir: hiçbiri ağa çıkmamalı
    let (gonderilen, dusen) = tcpip::sizinti_denemesi();
    yazdirln!(
        "[görev C] ÇIKIŞ FİLTRESİ: {} sızıntı çerçevesi denendi, {} düşürüldü{}",
        gonderilen,
        dusen,
        if gonderilen as u64 == dusen { " (hepsi)" } else { "  <-- BAŞARISIZ" }
    );
    // 2) uygulama yolundan izinsiz doğrudan TCP: SYN'ler düşer, bağlantı kurulamaz
    for hedef in [[10u8, 0, 2, 2], [1, 1, 1, 1]] {
        let port = if hedef[0] == 1 { 443 } else { 7777 };
        match tcpip::baglan(hedef, port).await {
            Ok(a) => {
                yazdirln!("[görev C] BAŞARISIZ: izinsiz doğrudan TCP bağlantısı kuruldu! {:?}:{}", hedef, port);
                a.kapat().await;
            }
            Err(e) => yazdirln!("[görev C] G2: doğrudan TCP {}.{}.{}.{}:{} ENGELLENDİ (beklenen): {:?}", hedef[0], hedef[1], hedef[2], hedef[3], port, e),
        }
    }
    yazdirln!(
        "[görev C] filtre özeti: geçen {} çerçeve, düşen {} ({})",
        cikis::GECEN.load(core::sync::atomic::Ordering::Relaxed),
        cikis::DUSEN.load(core::sync::atomic::Ordering::Relaxed),
        cikis::dusme_ozeti()
    );
}

/// Görev D (T4 sınaması): sabitlenmiş otoritelerle imzalı uzlaşıyı doğrula, olumsuz durumları dene, yolu kur.
async fn t4_sinamasi() {
    use tor_uzlasi as uz;
    if tcpip::adres_bekle(20_000).await.is_err() {
        return;
    }
    yazdirln!("[görev D] zaman sınaması: {}", if zaman::sinama() { "tamam" } else { "BAŞARISIZ" });
    yazdirln!("[görev D] RTC (UTC): {}", zaman::simdi_unix());
    let o = match tor_dizin::onyukle().await {
        Ok(o) => o,
        Err(e) => {
            yazdirln!("[görev D] AÇILIŞ BAŞARISIZ (güvensiz veri kullanılmadı): {}", e);
            return;
        }
    };
    yazdirln!(
        "[görev D] uzlaşı: geçerlilik {} .. {} (taze: {}), {} röle, {} imza",
        o.uzlasi.gecerli_baslangic, o.uzlasi.gecerlilik_sonu, o.uzlasi.taze_bitis, o.uzlasi.roleler.len(), o.uzlasi.gecerli_imza
    );
    let simdi = o.simdi;
    let mut tamam = 0;
    let mut toplam = 0;
    // a) imzalı bölgede tek karakter değişikliği: hiçbir imza tutmamalı
    {
        let mut m = o.uzlasi_metni.clone();
        let konum = m.find("\nr ").unwrap() + 4;
        let b = unsafe { m.as_bytes_mut() };
        b[konum] = if b[konum] == b'a' { b'b' } else { b'a' };
        toplam += 1;
        match uz::uzlasi_dogrula(&m, &o.sertifikalar, simdi) {
            Err(uz::Hata::ImzaYetersiz { gecerli: 0, .. }) => tamam += 1,
            r => yazdirln!("[görev D]   UYARI (a): bozuk uzlaşı beklenmedik sonuç: {:?}", r.map(|u| u.gecerli_imza)),
        }
    }
    // b) çoğunluktan az imza (ilk 4 imza bloğu)
    {
        let konumlar: alloc::vec::Vec<usize> = o.uzlasi_metni.match_indices("\ndirectory-signature ").map(|(i, _)| i).collect();
        toplam += 1;
        if konumlar.len() >= 5 {
            let m = &o.uzlasi_metni[..konumlar[4] + 1];
            match uz::uzlasi_dogrula(m, &o.sertifikalar, simdi) {
                Err(uz::Hata::ImzaYetersiz { gecerli, gerekli }) => {
                    yazdirln!("[görev D]   (b) {} < {} imza: reddedildi", gecerli, gerekli);
                    tamam += 1;
                }
                r => yazdirln!("[görev D]   UYARI (b): {:?}", r.map(|u| u.gecerli_imza)),
            }
        } else {
            yazdirln!("[görev D]   (b) atlandı: {} imza bloğu", konumlar.len());
            toplam -= 1;
        }
    }
    // c) sertifikasız (otorite anahtarı bilinmiyor)
    toplam += 1;
    if matches!(uz::uzlasi_dogrula(&o.uzlasi_metni, &[], simdi), Err(uz::Hata::ImzaYetersiz { gecerli: 0, .. })) {
        tamam += 1;
    }
    // d) saat çok ileri / çok geri
    toplam += 1;
    if matches!(uz::uzlasi_dogrula(&o.uzlasi_metni, &o.sertifikalar, simdi + 3 * 86400), Err(uz::Hata::Zaman(_))) {
        tamam += 1;
    }
    toplam += 1;
    if matches!(uz::uzlasi_dogrula(&o.uzlasi_metni, &o.sertifikalar, simdi.saturating_sub(3 * 86400)), Err(uz::Hata::Zaman(_))) {
        tamam += 1;
    }
    // e) bozulmuş otorite sertifikası: geçerli sertifika sayısı bir azalmalı
    {
        let (once, _) = uz::sertifikalari_dogrula(&o.sertifika_metni, simdi);
        let mut m = o.sertifika_metni.clone();
        // her sertifikanın yayın tarihini bozmak, imzalı metni değiştirir: hiçbiri geçerli kalmamalı
        let konumlar: alloc::vec::Vec<usize> =
            m.match_indices("dir-key-published ").map(|(i, _)| i + "dir-key-published ".len() + 2).collect();
        let b = unsafe { m.as_bytes_mut() };
        for k in konumlar {
            b[k] = if b[k] == b'2' { b'3' } else { b'2' };
        }
        let (sonra, _) = uz::sertifikalari_dogrula(&m, simdi);
        toplam += 1;
        if once.len() > 0 && sonra.is_empty() {
            tamam += 1;
        } else {
            yazdirln!("[görev D]   UYARI (e): sertifika sayısı {} -> {}", once.len(), sonra.len());
        }
    }
    yazdirln!("[görev D] OLUMSUZ SINAMA: {}/{} reddedildi", tamam, toplam);
    if tamam != toplam {
        yazdirln!("[görev D] BAŞARISIZ: bozuk girdi kabul edildi!");
    }
    match tor_dizin::yol_ve_devre(&o).await {
        Ok(s) => yazdirln!("[görev D] T4 UÇTAN UCA TAMAM: {}", s),
        Err(e) => yazdirln!("[görev D] yol/devre başarısız: {}", e),
    }
    yazdirln!("[görev D] T4 sınaması bitti");
}

/// Görev D (HTTPS sınaması): Tor üzerinden gerçek HTTPS; bilerek bozuk sertifikalı siteler REDDEDİLMELİ.
#[allow(dead_code)]
async fn https_sinamasi() {
    if tcpip::adres_bekle(20_000).await.is_err() {
        return;
    }
    let o = match tor_dizin::onyukle().await {
        Ok(o) => o,
        Err(e) => {
            yazdirln!("[görev D] AÇILIŞ BAŞARISIZ: {}", e);
            return;
        }
    };
    https_sinamalari(&o).await;
}

/// Hazır bir (doğrulanmış) Tor önyüklemesiyle HTTPS sınamalarını yapar (kabuktaki `sinama` komutu da bunu çağırır).
async fn https_sinamalari(o: &tor_dizin::Onyukleme) {
    let o = o;
    yazdirln!("[görev D] güvenilir saat: {:?}", zaman::guvenilir_simdi());
    // 1) olumlu: geçerli sertifikalı siteler
    for (ana, yol) in [("check.torproject.org", "/api/ip"), ("example.com", "/")] {
        match tor_https::https_getir(o, ana, yol).await {
            Ok(y) => {
                let govde = core::str::from_utf8(&y.govde).unwrap_or("(UTF-8 değil)");
                let ozet: alloc::string::String = govde.chars().take(120).collect();
                yazdirln!("[görev D] HTTPS {}{} -> {} | {} bayt | {}", ana, yol, y.durum, y.govde.len(), ozet.replace('\n', " "));
            }
            Err(e) => yazdirln!("[görev D] HTTPS {}{} BAŞARISIZ: {}", ana, yol, e),
        }
    }
    // 2) olumsuz: sertifikası geçersiz siteler (herkese açık test siteleri) REDDEDİLMELİ
    // Aynı GEÇERLİ example.com sertifikasına karşı üç farklı bozulma: her biri sertifika sebebiyle reddedilmeli.
    let mut reddedilen = 0;
    let mut toplam = 0;
    let sinamalar: [(&str, &str); 3] = [
        ("yanlış ad (wrong.host.badssl.com)", "ad"),
        ("saat 2 yıl ileride (süresi dolmuş olmalı)", "zaman"),
        ("tek alakasız kök (bilinmeyen yayıncı)", "kok"),
    ];
    for (aciklama, tur) in sinamalar {
        toplam += 1;
        let eski_saat = zaman::guvenilir_simdi();
        match tur {
            "zaman" => zaman::guvenilir_ayarla(eski_saat.unwrap_or(0) + 2 * 365 * 86_400),
            "kok" => tls::SINAMA_BOS_KOK.store(true, core::sync::atomic::Ordering::Relaxed),
            _ => {}
        }
        // ad sınaması: sertifikası bilerek başka bir ada verilmiş herkese açık test sitesi (SNI ile aynı ad)
        let ana = if tur == "ad" { "wrong.host.badssl.com" } else { "example.com" };
        let sonuc = tor_https::el_sikisma_dene(o, ana, ana).await;
        // eski duruma dön
        tls::SINAMA_BOS_KOK.store(false, core::sync::atomic::Ordering::Relaxed);
        if let Some(s) = eski_saat {
            zaman::guvenilir_ayarla(s);
        }
        match sonuc {
            Ok(s) => yazdirln!("[görev D] BAŞARISIZ: {} KABUL EDİLDİ ({})", aciklama, s),
            Err(e) if e.contains("InvalidCertificate") => {
                let kisa: alloc::string::String = e.chars().take(140).collect();
                yazdirln!("[görev D] {} REDDEDİLDİ (sertifika hatası): {}", aciklama, kisa);
                reddedilen += 1;
            }
            Err(e) => yazdirln!("[görev D] {}: sertifika dışı hata (sayılmadı): {}", aciklama, e),
        }
    }
    // doğru kontrol: sınama bitince normal bağlantı yine çalışmalı
    match tor_https::el_sikisma_dene(o, "example.com", "example.com").await {
        Ok(s) => yazdirln!("[görev D] kontrol: doğru ad/saat/kök ile example.com KABUL EDİLDİ ({})", s),
        Err(e) => yazdirln!("[görev D] BAŞARISIZ kontrol: {}", e),
    }
    yazdirln!("[görev D] OLUMSUZ SINAMA: {}/{} bozulma sertifika hatasıyla reddedildi", reddedilen, toplam);
    yazdirln!("[görev D] HTTPS sınaması bitti");
}

/// Görev D (T5 sınaması): doğrulanmış uzlaşıyla Tor üzerinden gerçek bir hedefe bağlan; olumsuz durumları dene.
#[allow(dead_code)]
async fn t5_sinamasi() {
    if tcpip::adres_bekle(20_000).await.is_err() {
        return;
    }
    let o = match tor_dizin::onyukle().await {
        Ok(o) => o,
        Err(e) => {
            yazdirln!("[görev D] AÇILIŞ BAŞARISIZ: {}", e);
            return;
        }
    };
    // 1) Tor üzerinden gerçek istek: check.torproject.org kendi görüş açısına göre IsTor söyler
    match tor_akis::tor_baglan(&o, "icanhazip.com", 80).await {
        Ok(mut a) => {
            let c = a.cikis_ip;
            yazdirln!("[görev D] AKIŞ AÇILDI (çıkış rölesi {}.{}.{}.{})", c[0], c[1], c[2], c[3]);
            let istek = "GET / HTTP/1.0\r\nHost: icanhazip.com\r\nConnection: close\r\n\r\n";
            if let Err(e) = a.yaz_hepsi(istek.as_bytes()).await {
                yazdirln!("[görev D] yazma hatası: {}", e);
            }
            let mut tum = alloc::vec::Vec::new();
            let mut buf = [0u8; 1024];
            loop {
                match a.oku(&mut buf).await {
                    Ok(0) => break,
                    Ok(n) => tum.extend_from_slice(&buf[..n]),
                    Err(e) => {
                        yazdirln!("[görev D] okuma hatası: {}", e);
                        break;
                    }
                }
                if tum.len() > 64 * 1024 {
                    break;
                }
            }
            let metin = core::str::from_utf8(&tum).unwrap_or("?");
            let ilk = metin.lines().next().unwrap_or("");
            let govde = metin.split("\r\n\r\n").nth(1).unwrap_or("");
            yazdirln!("[görev D] YANIT: {} | gövde: {}", ilk, govde.trim());
            a.kapat().await;
        }
        Err(e) => yazdirln!("[görev D] tor_baglan başarısız: {}", e),
    }
    // 2) olumsuz: çıkış özel adrese bağlanmayı reddetmeli; çözülemeyen ad hata dönmeli
    for (host, port) in [("127.0.0.1", 80u16), ("yok-boyle-bir-ad.invalid", 80)] {
        match tor_akis::tor_baglan(&o, host, port).await {
            Ok(a) => {
                yazdirln!("[görev D] BAŞARISIZ: {}:{} için akış açıldı!", host, port);
                a.kapat().await;
            }
            Err(e) => yazdirln!("[görev D] {}:{} REDDEDİLDİ (beklenen): {}", host, port, e),
        }
    }
    yazdirln!("[görev D] T5 sınaması bitti");
}

/// Bir bloğu 0xAA ile doldurup serbest bırakır, sonra aynı adresi okur: ayırıcının bağlı-liste
/// başlığı (ilk 16 bayt) dışındaki her bayt sıfır olmalıdır.
fn sifirlama_testi() -> bool {
    let mut v: Vec<u8> = Vec::with_capacity(256);
    v.resize(256, 0xAA);
    let isaretci = v.as_ptr();
    drop(v);
    // Serbest bırakılmış belleği okumak normalde yasaktır; bu bilinçli bir çekirdek öz-sınamasıdır.
    (16..256).all(|i| unsafe { core::ptr::read_volatile(isaretci.add(i)) } == 0)
}

#[panic_handler]
fn panik(bilgi: &PanicInfo) -> ! {
    x86_64::instructions::interrupts::disable();
    let _ = writeln!(seri::Seri, "\nÇEKİRDEK PANİĞİ: {}", bilgi);
    if let Some(mut ekran) = ekran::EKRAN.try_lock() {
        if let Some(e) = ekran.as_mut() {
            e.acil_metin_kipi();
            let _ = writeln!(e, "\nÇEKİRDEK PANİĞİ: {}", bilgi);
        }
    }
    #[cfg(feature = "rapor")]
    rapor::gonder();
    loop {
        x86_64::instructions::hlt();
    }
}
