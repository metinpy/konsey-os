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
mod ekran;
mod gdt;
mod gorev;
mod kat;
mod kullanici;
mod kesme;
mod pci;
mod rng;
mod seri;
mod tcpip;
mod tls;
mod tor;
mod tor_sertifika;
mod tor_devre;
mod tor_akis;
mod tor_dizin;
mod tor_guven;
mod tor_uzlasi;
mod zaman;
mod sinama_roleleri;

pub fn _yazdir(args: fmt::Arguments) {
    let _ = seri::Seri.write_fmt(args);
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
    c.kernel_stack_size = 256 * 1024;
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

    yazdirln!("KonseyOS çekirdeği v0.4");
    yazdirln!("=======================");
    yazdirln!();

    // ---- Aşama 2: istisnalar ve kesmeler
    gdt::baslat();
    kesme::baslat();
    x86_64::instructions::interrupts::int3();
    yazdirln!("[tamam] GDT/IDT yüklendi, breakpoint istisnası işlendi");
    kesme::kesmeleri_ac();
    yazdirln!("[tamam] Zamanlayıcı {} Hz, klavye kesmesi açık", kesme::PIT_HZ);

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
    bellek::yigin_baslat(&mut esleyici, &mut ayirici).expect("yığın başlatılamadı");
    yazdirln!("[tamam] Çekirdek yığını hazır: {} KiB", bellek::YIGIN_BOYUTU / 1024);

    // ---- Kesme yolu: UEFI düzenlerinde eski PIC kesmeleri işlemciye ulaşmayabilir (LINT0 maskeli)
    match apic::sanal_kablo_ac(&mut esleyici, &mut ayirici) {
        Ok(d) => yazdirln!("[tamam] Yerel APIC sanal kablo kipi açıldı (x2apic={})", d.x2apic),
        Err(e) => yazdirln!("[uyarı] APIC ayarlanamadı: {}", e),
    }
    if !kesme::zamanlayici_calisiyor() {
        panic!("zamanlayıcı kesmesi gelmiyor: bu düzende kesme yolu (IOAPIC/APIC zamanlayıcısı) kurulmalı");
    }
    yazdirln!("[tamam] Zamanlayıcı kesmesi doğrulandı (tik geliyor)");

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
    let (toplam, gecen) = kat::calistir();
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
    kullanici::baslat();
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

    // ---- Aşama 5: ağ aygıtı. Kripto sınamaları geçmeden ve güvenilir rastgelelik olmadan AÇILMAZ
    // (başarısızlık anonimliği düşürmez: rastgele MAC/port ve ileride TLS/Tor anahtarları buna bağlı).
    let mut ag_acik = false;
    if kat_tamam && guvenli_rastgelelik {
        match ag::VirtioAg::baslat(&mut ayirici, ofset) {
            Some(aygit) => {
                yazdirln!("[tamam] virtio-net bulundu; donanım MAC kullanılmıyor, rastgele MAC: {:02x?}", aygit.mac);
                tcpip::kur(aygit);
                ag_acik = true;
            }
            None => yazdirln!("[uyarı] virtio-net aygıtı bulunamadı"),
        }
    } else {
        yazdirln!("[ENGEL] Ağ BAŞLATILMADI: kripto sınamaları veya güvenilir rastgelelik sağlanamadı.");
    }

    // ---- Aşama 4a: görevler
    yazdirln!();
    yazdirln!("Görevler başlatılıyor (işbirlikçi çoklu görev)...");
    gorev::baslat(kalp_atisi());
    gorev::baslat(klavye_gorevi());
    if ag_acik {
        gorev::baslat(ag_sinamasi());
        gorev::baslat(t5_sinamasi());
    }
    gorev::calistir()
}

/// Görev A: düzenli çalıştığını gösterir (ağ görevi beklerken de ilerlediğini kanıtlar).
async fn kalp_atisi() {
    for n in 1..=6 {
        gorev::uyku_ms(1000).await;
        yazdirln!("[görev A] kalp atışı {} (t={} ms)", n, gorev::simdi_ms());
    }
}

/// Görev B: klavyeden gelen tuşları ekrana yazar.
async fn klavye_gorevi() {
    loop {
        while let Some(c) = kesme::tus_oku() {
            yazdir!("{}", c);
        }
        gorev::sira_ver().await;
    }
}

/// Görev C: DHCP ile adres al, ana makinedeki sunucuya bağlan, veri alışverişi yap, bağlantıyı kapat.
async fn ag_sinamasi() {
    match tcpip::adres_bekle(15_000).await {
        Ok(a) => yazdirln!("[görev C] DHCP adresi: {}", a),
        Err(e) => {
            yazdirln!("[görev C] adres alınamadı: {:?}", e);
            return;
        }
    }
    let mut akis = match tcpip::baglan([10, 0, 2, 2], 7777).await {
        Ok(a) => a,
        Err(e) => {
            yazdirln!("[görev C] bağlantı kurulamadı: {:?}", e);
            return;
        }
    };
    yazdirln!("[görev C] TCP bağlantısı kuruldu");
    if akis.yaz_hepsi("merhaba KonseyOS çekirdeği\n".as_bytes()).await.is_err() {
        yazdirln!("[görev C] gönderme hatası");
        return;
    }
    let mut tampon = [0u8; 256];
    let mut toplam = Vec::new();
    loop {
        match akis.oku(&mut tampon).await {
            Ok(0) | Err(_) => break,
            Ok(n) => toplam.extend_from_slice(&tampon[..n]),
        }
    }
    match core::str::from_utf8(&toplam) {
        Ok(m) => yazdirln!("[görev C] yanıt: {}", m.trim_end()),
        Err(_) => yazdirln!("[görev C] yanıt: {} bayt", toplam.len()),
    }
    akis.kapat().await;
    yazdirln!("[görev C] bağlantı kapatıldı; ağ sınaması tamam");
}

/// GELİŞTİRME SINAMASI (T1): gerçek Tor rölelerine TLS el sıkışması. Bu adresler yerel Tor önbelleğinden
/// (role_sec.py) alınmış, DOĞRULANMAMIŞ sınama röleleridir. Güvenilir röle listesi DEĞİLDİR (bkz. T4).
/// (IP, port, beklenen RSA kimlik parmak izi hex) — parmak izleri de aynı yerel önbellekten.
const SINAMA_ROLELERI: [([u8; 4], u16, &str); 5] = [
    ([96, 9, 98, 148], 443, "0024fbf8aa8ece3bac3e0c4383955c4bdd2b9866"),
    ([64, 65, 62, 145], 443, "0040e1791755d340ba8109f4c1849666582cf56c"),
    ([31, 207, 35, 64], 443, "0044397fcd618da67a4ef686c00593aa3445f3c6"),
    ([185, 103, 110, 237], 443, "0053506547b7501a0b8c330ae4adc2ec9a3af94f"),
    ([192, 42, 116, 65], 443, "0055db090820d7c08999ec1598fd6ea6365861ad"),
];

fn parmak_izi(hex: &str) -> [u8; 20] {
    tor::hex_coz(hex).and_then(|v| <[u8; 20]>::try_from(v).ok()).expect("sınama parmak izi bozuk")
}

/// Gerçek rölenin CERTS verisini bilerek bozar; her bozulma REDDEDİLMELİ. Dönüş: (reddedilen, toplam).
fn certs_olumsuz_sinama(certs_yuku: &[u8], tls_sert: &[u8], beklenen: &[u8; 20]) -> (usize, usize) {
    use crate::tor_sertifika::{certs_ayristir, kimlik_dogrula};
    let simdi = (crate::zaman::simdi_unix() / 3600) as u32;
    let mut reddedilen = 0;
    let mut toplam = 0;
    let temel = certs_ayristir(certs_yuku).expect("kendi CERTS verisi ayrıştırılamadı");
    // 0) bozulmamış hâli kabul edilmeli (aksi halde diğer testler anlamsız)
    assert!(kimlik_dogrula(&temel, tls_sert, simdi, Some(beklenen)).is_ok(), "bozulmamış CERTS reddedildi");
    // 1) her sertifika türünün ortasındaki bir baytı ve son baytını çevir
    for i in 0..temel.len() {
        // Yalnızca kimlik zincirinde KULLANILAN türler (2, 4, 5, 7). Tür 1 (eski RSA bağlantı sertifikası)
        // bu istemcide hiç kullanılmaz; bozulması kimlik kanıtını etkilemez.
        if !matches!(temel[i].0, 2 | 4 | 5 | 7) {
            continue;
        }
        for yer in [0usize, 1] {
            let mut kopya = temel.clone();
            let uz = kopya[i].1.len();
            let konum = if yer == 0 { uz / 2 } else { uz - 1 };
            kopya[i].1[konum] ^= 0x01;
            toplam += 1;
            if kimlik_dogrula(&kopya, tls_sert, simdi, Some(beklenen)).is_err() {
                reddedilen += 1;
            } else {
                yazdirln!("[görev D]   UYARI: tür {} sertifikasında {}. bayt bozuldu, yine de kabul edildi", kopya[i].0, konum);
            }
        }
    }
    // 2) başka bir TLS sertifikası (saldırgan kendi TLS anahtarıyla bağlanıyor)
    let mut baska = tls_sert.to_vec();
    let son = baska.len() - 1;
    baska[son] ^= 0x01;
    toplam += 1;
    if kimlik_dogrula(&temel, &baska, simdi, Some(beklenen)).is_err() {
        reddedilen += 1;
    }
    // 3) yanlış beklenen kimlik
    let mut yanlis = *beklenen;
    yanlis[0] ^= 0x01;
    toplam += 1;
    if matches!(kimlik_dogrula(&temel, tls_sert, simdi, Some(&yanlis)), Err(tor_sertifika::Hata::KimlikUyusmuyor)) {
        reddedilen += 1;
    }
    // 4) süresi dolmuş sayılan zaman (çok ileri bir tarih)
    toplam += 1;
    if kimlik_dogrula(&temel, tls_sert, u32::MAX / 2, Some(beklenen)).is_err() {
        reddedilen += 1;
    }
    // 5) eksik sertifika (tür 7 çıkarıldı)
    let mut eksik = temel.clone();
    eksik.retain(|(t, _)| *t != 7);
    toplam += 1;
    if kimlik_dogrula(&eksik, tls_sert, simdi, Some(beklenen)).is_err() {
        reddedilen += 1;
    }
    (reddedilen, toplam)
}

/// 3 atlamalı devre kurar (yeni TCP + TLS + Tor bağlantısı; her dizin isteği için ayrı devre).
async fn devre_kur() -> Result<tor_devre::Devre, alloc::string::String> {
    use sinama_roleleri::SINAMA_DEVRESI as R;
    let akis = tcpip::baglan(R[0].ip, R[0].port).await.map_err(|e| alloc::format!("TCP: {:?}", e))?;
    let t = tls::baglan(akis).await.map_err(|e| alloc::format!("TLS: {:?}", e))?;
    let b = tor::baglan(t, R[0].ip, Some(&R[0].rsa)).await.map_err(|e| alloc::format!("Tor bağlantısı: {:?}", e))?;
    let mut devre = tor_devre::Devre::olustur(b, &R[0].rsa, &R[0].ntor).await.map_err(|e| alloc::format!("1. atlama: {:?}", e))?;
    for (n, r) in R.iter().enumerate().skip(1) {
        devre.uzat(r.ip, r.port, &r.rsa, &r.ed, &r.ntor).await.map_err(|e| alloc::format!("{}. atlama: {:?}", n + 1, e))?;
    }
    Ok(devre)
}

/// Görev D (T3 sınaması): olumsuz durumlar, 3 atlamalı devre, dizin indirme, bütünlük ve SENDME akış denetimi.
async fn devre_sinamasi() {
    use sinama_roleleri::{SINAMA_DEVRESI as R, SINAMA_MIKRO_OZETLERI as OZETLER};
    if tcpip::adres_bekle(20_000).await.is_err() {
        return;
    }
    yazdirln!("[görev D] ntor olumsuz sınaması (yanlış AUTH, sıfır nokta, kısa yanıt): {}",
        if tor_devre::ntor_olumsuz_sinama() { "tamam, hepsi reddedildi" } else { "BAŞARISIZ" });

    // 1) olumsuz: yanlış ntor anahtarı (B) ile devre kurulmaya çalışılırsa REDDEDİLMELİ
    {
        let ayar = async {
            let akis = tcpip::baglan(R[0].ip, R[0].port).await.ok()?;
            let t = tls::baglan(akis).await.ok()?;
            tor::baglan(t, R[0].ip, Some(&R[0].rsa)).await.ok()
        };
        match ayar.await {
            Some(b) => {
                let mut ntor = R[0].ntor;
                ntor[5] ^= 0x01;
                match tor_devre::Devre::olustur(b, &R[0].rsa, &ntor).await {
                    Err(e) => yazdirln!("[görev D] yanlış ntor anahtarıyla devre REDDEDİLDİ (beklenen): {:?}", e),
                    Ok(_) => yazdirln!("[görev D] BAŞARISIZ: yanlış ntor anahtarıyla devre kabul edildi!"),
                }
            }
            None => {
                yazdirln!("[görev D] röleye bağlanılamadı");
                return;
            }
        }
    }

    // 2) devre 1: küçük dizin isteği + bütünlük
    let mut devre = match devre_kur().await {
        Ok(d) => d,
        Err(e) => {
            yazdirln!("[görev D] devre kurulamadı: {}", e);
            return;
        }
    };
    yazdirln!("[görev D] DEVRE TAMAM: {} atlamalı (ntor + katmanlı şifreleme)", devre.atlama_sayisi());
    let mut yol = alloc::string::String::from("/tor/micro/d/");
    for (i, o) in OZETLER.iter().enumerate() {
        if i > 0 {
            yol.push('-');
        }
        yol.push_str(o);
    }
    let istek = alloc::format!("GET {} HTTP/1.0\r\nAccept-Encoding: identity\r\n\r\n", yol);
    match devre.dizin_istegi(istek.as_bytes(), 2 * 1024 * 1024, 2 * 1024 * 1024).await {
        Ok((yanit, _toplam, sendme)) => {
            let ilk = yanit.iter().position(|&c| c == b'\r').unwrap_or(0).min(60);
            yazdirln!(
                "[görev D] DİZİN YANITI: {} bayt (~{} hücre), {} devre SENDME'i gönderildi; ilk satır: {}",
                yanit.len(),
                yanit.len() / 498 + 1,
                sendme,
                core::str::from_utf8(&yanit[..ilk]).unwrap_or("?")
            );
            // bütünlük: gövdedeki her mikro-tanımlayıcının SHA-256'sı, istediğimiz özetlerden biri olmalı
            let govde_basi = yanit.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4).unwrap_or(0);
            let metin = core::str::from_utf8(&yanit[govde_basi..]).unwrap_or("");
            let mut eslesen = 0;
            let mut eslesmeyen = 0;
            let mut baslangiclar: alloc::vec::Vec<usize> = metin.match_indices("onion-key\n").map(|(i, _)| i).collect();
            baslangiclar.push(metin.len());
            for w in baslangiclar.windows(2) {
                use sha2::Digest;
                let ozet = tor_devre::base64_dolgusuz(&sha2::Sha256::digest(metin[w[0]..w[1]].as_bytes()));
                if OZETLER.contains(&ozet.as_str()) {
                    eslesen += 1;
                } else {
                    eslesmeyen += 1;
                }
            }
            yazdirln!("[görev D] BÜTÜNLÜK: {} mikro-tanımlayıcı istenen özetle eşleşti, {} eşleşmedi", eslesen, eslesmeyen);
        }
        Err(e) => yazdirln!("[görev D] dizin isteği başarısız: {:?}", e),
    }
    devre.kapat().await;

    // 3) devre 2 (taze): tüm sıkıştırılmış uzlaşı. Devre penceresi 1000 hücre; SENDME doğru değilse röle
    // göndermeyi keser ve bu istek TAKILIR.
    let mut devre = match devre_kur().await {
        Ok(d) => d,
        Err(e) => {
            yazdirln!("[görev D] 2. devre kurulamadı: {}", e);
            return;
        }
    };
    let t0 = gorev::simdi_ms();
    let istek2 = "GET /tor/status-vote/current/consensus-microdesc.z HTTP/1.0\r\nAccept-Encoding: deflate\r\n\r\n";
    match devre.dizin_istegi(istek2.as_bytes(), 16 * 1024 * 1024, 512).await {
        Ok((bas, toplam, sendme)) => {
            let ilk = bas.iter().position(|&c| c == b'\r').unwrap_or(0).min(60);
            yazdirln!(
                "[görev D] UZLAŞI İNDİRİLDİ: {} bayt (~{} hücre), {} devre SENDME'i gönderildi, {} sn; ilk satır: {}",
                toplam,
                toplam / 498 + 1,
                sendme,
                (gorev::simdi_ms() - t0) / 1000,
                core::str::from_utf8(&bas[..ilk]).unwrap_or("?")
            );
        }
        Err(e) => yazdirln!("[görev D] uzlaşı indirilemedi: {:?}", e),
    }
    devre.kapat().await;
    yazdirln!("[görev D] T3 sınaması bitti");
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

/// Görev D (T5 sınaması): doğrulanmış uzlaşıyla Tor üzerinden gerçek bir hedefe bağlan; olumsuz durumları dene.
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

/// Görev D (T2 sınaması, artık kullanılmıyor): bir Tor rölesiyle TLS + Tor bağlantı el sıkışması.
#[allow(dead_code)]
async fn tls_sinamasi() {
    if tcpip::adres_bekle(20_000).await.is_err() {
        return;
    }
    for (ip, port, kimlik_hex) in SINAMA_ROLELERI {
        let beklenen = parmak_izi(kimlik_hex);
        yazdirln!("[görev D] röle {}.{}.{}.{}:{} için TLS+Tor deneniyor...", ip[0], ip[1], ip[2], ip[3], port);
        let akis = match tcpip::baglan(ip, port).await {
            Ok(a) => a,
            Err(e) => {
                yazdirln!("[görev D]   TCP kurulamadı: {:?}", e);
                continue;
            }
        };
        let t = match tls::baglan(akis).await {
            Ok(t) => t,
            Err(e) => {
                yazdirln!("[görev D]   TLS hatası: {:?}", e);
                continue;
            }
        };
        let tls_sert = tls::son_sertifika().unwrap_or_default();
        yazdirln!("[görev D] TLS tamam: {} ; uç sertifika {} bayt", tls::son_surum(), tls_sert.len());
        match tor::baglan(t, ip, Some(&beklenen)).await {
            Ok(b) => {
                yazdirln!(
                    "[görev D] TOR BAĞLANTISI TAMAM: sürüm {} ; RSA kimlik {} ; Ed25519 kimlik {}",
                    b.surum,
                    tor::hex(&b.kimlik.rsa_parmak_izi),
                    tor::hex(&b.kimlik.ed25519_kimlik)
                );
                if let Some(a) = b.gorulen_adresimiz {
                    yazdirln!("[görev D]   röle bizi şu adreste görüyor: {}.{}.{}.{}", a[0], a[1], a[2], a[3]);
                }
                let (red, toplam) = certs_olumsuz_sinama(&b.certs_yuku, &tls_sert, &beklenen);
                yazdirln!("[görev D] OLUMSUZ SINAMA: {}/{} bozulma reddedildi", red, toplam);
                if red != toplam {
                    yazdirln!("[görev D] BAŞARISIZ: bozuk kimlik kanıtı kabul edildi!");
                }
                b.kapat().await;
                // yanlış beklenen kimlikle aynı röleye bağlanmak REDDEDİLMELİ
                if let Ok(akis2) = tcpip::baglan(ip, port).await {
                    if let Ok(t2) = tls::baglan(akis2).await {
                        let mut yanlis = beklenen;
                        yanlis[19] ^= 0x80;
                        match tor::baglan(t2, ip, Some(&yanlis)).await {
                            Err(e) => yazdirln!("[görev D] yanlış kimlikle bağlantı REDDEDİLDİ (beklenen): {:?}", e),
                            Ok(_) => yazdirln!("[görev D] BAŞARISIZ: yanlış kimlikle bağlantı kabul edildi!"),
                        }
                    }
                }
                return;
            }
            Err(e) => yazdirln!("[görev D]   Tor el sıkışması başarısız: {:?}", e),
        }
    }
    yazdirln!("[görev D] HİÇBİR röleyle Tor bağlantısı kurulamadı");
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
            let _ = writeln!(e, "\nÇEKİRDEK PANİĞİ: {}", bilgi);
        }
    }
    loop {
        x86_64::instructions::hlt();
    }
}
