//! Masaüstü: açılış ekranı, üst panel (logo, Tor/ağ/saat), alt dock (düğmeler), taşınabilir terminal penceresi, PS/2 fare ve
//! açılır pencereler (Sistem, Hakkında, kapatma onayı). Her şey çerçeve tamponuna kendi çizim katmanımızla (`grafik.rs`) çizilir;
//! tarayıcı, GPU ya da pencere kitaplığı yoktur. Düğmeler, kabuğa tuş yazarak çalışır (aynı komutlar, aynı güvenlik yolu).
//! Sınır: fare yalnızca PS/2'dir; yeniden boyutlandırma/küçültme/çok pencere yoktur; gerçek donanımda denenmedi.
use crate::ekran::{self, Ekran};
use crate::grafik::*;
use crate::klavye::Tus;
use crate::{fare, gorev, kesme};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use spin::Mutex;

/// Açılır pencere açıkken tuşlar kabuğa gitmez (Esc/Enter pencereyi kapatır).
pub static MODAL: AtomicBool = AtomicBool::new(false);
static ACILIS_AKTIF: AtomicBool = AtomicBool::new(false);

fn ekran_islem<R>(f: impl FnOnce(&mut Ekran) -> R) -> Option<R> {
    x86_64::instructions::interrupts::without_interrupts(|| ekran::EKRAN.lock().as_mut().map(f))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Eylem {
    Komut(&'static str),
    Onek(&'static str),
    Sistem,
    Hakkinda,
    Kapat,
    Yeniden,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ust {
    Yok,
    Sistem,
    Hakkinda,
    KapatOnay,
    YenidenOnay,
}

#[derive(Clone, Copy, PartialEq)]
enum UstEylem {
    Kapat,
    Evet,
}

#[derive(Clone)]
struct Dugme {
    x: usize,
    y: usize,
    g: usize,
    h: usize,
    etiket: &'static str,
    eylem: Eylem,
}

struct UstDugme {
    x: usize,
    y: usize,
    g: usize,
    h: usize,
    etiket: &'static str,
    eylem: UstEylem,
}

struct Durum {
    o: usize,
    w: usize,
    h: usize,
    panel_h: usize,
    dock_h: usize,
    pen_x: usize,
    pen_y: usize,
    pen_g: usize,
    pen_h: usize,
    baslik_h: usize,
    pad: usize,
    dugmeler: Vec<Dugme>,
    logo: (usize, usize, usize),
    ust: Ust,
    ust_satirlar: Vec<(String, u32)>,
    ust_dugmeler: Vec<UstDugme>,
    surukle: Option<(i32, i32)>,
    fx: i32,
    fy: i32,
    sol: bool,
    hover: Option<usize>,
    son_saniye: u64,
    son_panel: (bool, bool, bool),
}

static DURUM: Mutex<Option<Durum>> = Mutex::new(None);

// ------------------------------------------------------------------------------------------------ açılış ekranı

const ACILIS_UST: u32 = 0x040b08;
const ACILIS_ALT: u32 = 0x0a2219;

/// Açılış ekranını çizer ve metin çıktısını ekrandan gizler (metin yine ızgaraya yazılır ve seri porta gider).
pub fn acilis_ekrani() {
    ACILIS_AKTIF.store(true, Ordering::SeqCst);
    ekran_islem(|e| {
        e.cizim_kapat(true);
        e.cizim(|t, o| {
            let (w, h) = (t.genislik(), t.yukseklik());
            t.degrade(0, 0, w, h, ACILIS_UST, ACILIS_ALT);
            let s = (h * 40 / 100).min(256 * o).max(64);
            let toplam = s + 132 * o;
            let ust = h.saturating_sub(toplam) / 2;
            let logo: &[u8] = if s > 64 { LOGO_256 } else { LOGO_64 };
            let kg = if s > 64 { 256 } else { 64 };
            t.rgba((w - s) / 2, ust, logo, kg, kg, s, s);
            let baslik = "K O N S E Y O S";
            let by = ust + s + 24 * o;
            t.yazi_orta(0, w, by, baslik, BEYAZ, 3 * o);
            let alt = "anonimlik odaklı, Rust ile sıfırdan yazılmış işletim sistemi";
            t.yazi_orta(0, w, by + 56 * o, alt, GRI, o);
        });
    });
    ilerleme(2, "Çekirdek başlatılıyor");
}

/// Açılış çubuğunu ve durum satırını günceller (açılış ekranı yoksa hiçbir şey yapmaz).
pub fn ilerleme(yuzde: usize, metin: &str) {
    if !ACILIS_AKTIF.load(Ordering::SeqCst) {
        return;
    }
    ekran_islem(|e| {
        e.cizim(|t, o| {
            let (w, h) = (t.genislik(), t.yukseklik());
            let s = (h * 40 / 100).min(256 * o).max(64);
            let toplam = s + 132 * o;
            let ust = h.saturating_sub(toplam) / 2;
            let bar_y = ust + s + 24 * o + 56 * o + 28 * o;
            let bar_g = (360 * o).min(w.saturating_sub(40));
            let bar_x = (w - bar_g) / 2;
            let bar_h = 6 * o;
            t.dikdortgen(bar_x, bar_y, bar_g, bar_h, 0x12362a);
            t.dikdortgen(bar_x, bar_y, bar_g * yuzde.min(100) / 100, bar_h, YESIL);
            // durum satırı: arka plan degradesinin o satırdaki rengiyle silinir
            let ty = bar_y + bar_h + 14 * o;
            for i in 0..16 * o {
                let y = ty + i;
                let renk = karistir(ACILIS_UST, ACILIS_ALT, (y * 255 / h.max(1)) as u32);
                t.dikdortgen(0, y, w, 1, renk);
            }
            t.yazi_orta(0, w, ty, metin, GRI, o);
        });
    });
}

/// Metin kipine dönüş (sorun varsa ya da masaüstü kurulamadıysa): açılış günlüğü ekrana basılır.
pub fn metin_kipine_don(gunluk: Option<String>) {
    ACILIS_AKTIF.store(false, Ordering::SeqCst);
    ekran_islem(|e| {
        e.acil_metin_kipi();
        if let Some(g) = &gunluk {
            use core::fmt::Write;
            let _ = e.write_str(g);
        }
    });
}

// ------------------------------------------------------------------------------------------------ yerleşim ve çizim

fn dock_hesapla(d: &mut Durum) {
    let o = d.o;
    let bh = 32 * o;
    let by = d.h - d.dock_h + (d.dock_h - bh) / 2;
    let bosluk = 8 * o;
    let tanimlar: [(&'static str, Eylem); 9] = [
        ("Bağlan", Eylem::Komut("baglan")),
        ("IP'm", Eylem::Komut("ip")),
        ("Ara", Eylem::Onek("ara ")),
        ("Sayfa", Eylem::Onek("getir ")),
        ("Sistem", Eylem::Sistem),
        ("Yardım", Eylem::Komut("yardim")),
        ("Temizle", Eylem::Komut("temizle")),
        ("Yeniden", Eylem::Yeniden),
        ("Kapat", Eylem::Kapat),
    ];
    let logo_g = 40 * o;
    // dar ekranda düğme iç boşluğunu küçült (dock taşmasın)
    let mut pad_x = 14 * o;
    let mut toplam;
    loop {
        toplam = logo_g + bosluk;
        for (et, _) in tanimlar.iter() {
            toplam += Tuval::yazi_genislik(et, o) + 2 * pad_x + bosluk;
        }
        toplam -= bosluk;
        if toplam + 16 * o <= d.w || pad_x <= 3 * o {
            break;
        }
        pad_x -= o;
    }
    let mut x = d.w.saturating_sub(toplam) / 2;
    d.logo = (x, by + (bh - 32 * o) / 2, 32 * o);
    x += logo_g + bosluk;
    d.dugmeler.clear();
    for (et, ey) in tanimlar {
        let g = Tuval::yazi_genislik(et, o) + 2 * pad_x;
        d.dugmeler.push(Dugme { x, y: by, g, h: bh, etiket: et, eylem: ey });
        x += g + bosluk;
    }
}

fn saat_metni() -> (String, bool) {
    let (t, guvenli) = match crate::zaman::guvenilir_simdi() {
        Some(t) => (t, true),
        None => (crate::zaman::simdi_unix(), false),
    };
    let sn = t % 86400;
    (format!("{:02}:{:02}:{:02} UTC", sn / 3600, (sn % 3600) / 60, sn % 60), guvenli)
}

fn panel_durumu() -> (bool, bool, bool) {
    (crate::kabuk::tor_bagli(), crate::kabuk::tor_baglaniyor(), crate::tcpip::adres().is_some())
}

fn panel_ciz(t: &mut Tuval, d: &Durum) {
    let o = d.o;
    t.degrade(0, 0, d.w, d.panel_h, PANEL_UST, PANEL);
    t.dikdortgen(0, d.panel_h - o, d.w, o, YESIL_KOYU);
    let ly = (d.panel_h - 24 * o) / 2;
    t.rgba(10 * o, ly, LOGO_24, 24, 24, 24 * o, 24 * o);
    let ty = (d.panel_h - 16 * o) / 2;
    let gx = t.yazi(10 * o + 24 * o + 8 * o, ty, "KonseyOS", YESIL, o);
    t.yazi(10 * o + 24 * o + 8 * o + gx + 10 * o, ty, "anonimlik odaklı", GRI, o);

    let (tor, baglaniyor, ag) = panel_durumu();
    let (saat, guvenli) = saat_metni();
    let ag_metin = match crate::tcpip::adres() {
        Some(a) => format!("Ağ: {}", a.address()),
        None if !crate::tcpip::baglanti_var() => "Ağ: kablo yok".to_string(),
        None => "Ağ: adres bekleniyor".to_string(),
    };
    let (tor_metin, tor_renk) = if tor {
        ("Tor: bağlı", YESIL)
    } else if baglaniyor {
        ("Tor: bağlanıyor", SARI)
    } else {
        ("Tor: bağlı değil", KIRMIZI)
    };
    let saat_renk = if guvenli { BEYAZ } else { GRI };
    let bosluk = 22 * o;
    let nokta = 10 * o;
    let toplam = Tuval::yazi_genislik(&saat, o)
        + bosluk
        + Tuval::yazi_genislik(&ag_metin, o)
        + bosluk
        + nokta
        + 6 * o
        + Tuval::yazi_genislik(tor_metin, o);
    let mut x = d.w.saturating_sub(toplam + 12 * o);
    t.yuvarlak_dikdortgen(x, ty + 3 * o, nokta, nokta, 5 * o, tor_renk);
    x += nokta + 6 * o;
    x += t.yazi(x, ty, tor_metin, tor_renk, o) + bosluk;
    let agr = if ag { BEYAZ } else { GRI };
    x += t.yazi(x, ty, &ag_metin, agr, o) + bosluk;
    t.yazi(x, ty, &saat, saat_renk, o);
}

fn dock_ciz(t: &mut Tuval, d: &Durum) {
    let o = d.o;
    let y0 = d.h - d.dock_h;
    t.degrade(0, y0, d.w, d.dock_h, PANEL, 0x061510);
    t.dikdortgen(0, y0, d.w, o, YESIL_KOYU);
    let (lx, ly, ls) = d.logo;
    let secili = d.hover == Some(usize::MAX);
    if secili {
        t.yuvarlak_dikdortgen(lx - 4 * o, ly - 4 * o, ls + 8 * o, ls + 8 * o, 6 * o, YESIL_KOYU);
    }
    t.rgba(lx, ly, LOGO_64, 64, 64, ls, ls);
    for (i, b) in d.dugmeler.iter().enumerate() {
        let uzerinde = d.hover == Some(i);
        let dolgu = if uzerinde { YESIL_KOYU } else { PANEL_UST };
        t.yuvarlak_dikdortgen(b.x, b.y, b.g, b.h, 6 * o, if uzerinde { YESIL } else { YESIL_KOYU });
        t.yuvarlak_dikdortgen(b.x + o, b.y + o, b.g - 2 * o, b.h - 2 * o, 6 * o, dolgu);
        let renk = match b.eylem {
            Eylem::Kapat | Eylem::Yeniden => if uzerinde { BEYAZ } else { KIRMIZI },
            _ => BEYAZ,
        };
        t.yazi_orta(b.x, b.g, b.y + (b.h - 16 * o) / 2, b.etiket, renk, o);
    }
}

fn pencere_ciz(t: &mut Tuval, d: &Durum) {
    let o = d.o;
    // gölge
    t.dikdortgen(d.pen_x + 6 * o, d.pen_y + 6 * o, d.pen_g, d.pen_h, 0x020806);
    // gövde ve çerçeve
    t.dikdortgen(d.pen_x, d.pen_y, d.pen_g, d.pen_h, 0x000000);
    t.cerceve(d.pen_x, d.pen_y, d.pen_g, d.pen_h, o.max(1), YESIL_KOYU);
    t.degrade(d.pen_x + o, d.pen_y + o, d.pen_g - 2 * o, d.baslik_h - o, 0x145a43, 0x0c2e23);
    t.rgba(d.pen_x + 8 * o, d.pen_y + (d.baslik_h - 16 * o) / 2, LOGO_24, 24, 24, 16 * o, 16 * o);
    t.yazi(d.pen_x + 30 * o, d.pen_y + (d.baslik_h - 16 * o) / 2, "Kabuk: KonseyOS", BEYAZ, o);
    let ipucu = "başlığı sürükleyerek taşıyın";
    let w = Tuval::yazi_genislik(ipucu, o);
    t.yazi(d.pen_x + d.pen_g - w - 10 * o, d.pen_y + (d.baslik_h - 16 * o) / 2, ipucu, GRI, o);
}

fn ust_ciz(t: &mut Tuval, d: &Durum) {
    if d.ust == Ust::Yok {
        return;
    }
    let o = d.o;
    let mut kg = 0;
    for (s, _) in &d.ust_satirlar {
        kg = kg.max(Tuval::yazi_genislik(s, o));
    }
    let (bx, by, bg, bh) = ust_kutu(d);
    t.dikdortgen(bx + 8 * o, by + 8 * o, bg, bh, 0x010403);
    t.dikdortgen(bx, by, bg, bh, PANEL);
    t.cerceve(bx, by, bg, bh, 2 * o, YESIL);
    t.degrade(bx + 2 * o, by + 2 * o, bg - 4 * o, 30 * o, 0x145a43, 0x0c2e23);
    let baslik = match d.ust {
        Ust::Sistem => "Sistem durumu",
        Ust::Hakkinda => "KonseyOS hakkında",
        Ust::KapatOnay => "Kapat",
        _ => "Yeniden başlat",
    };
    t.yazi(bx + 14 * o, by + 7 * o, baslik, BEYAZ, o);
    let mut y = by + 44 * o;
    if d.ust == Ust::Hakkinda {
        let s = 96 * o;
        t.rgba(bx + (bg - s) / 2, y, LOGO_256, 256, 256, s, s);
        y += s + 12 * o;
    }
    for (s, r) in &d.ust_satirlar {
        t.yazi(bx + 16 * o, y, s, *r, o);
        y += 22 * o;
    }
    let _ = kg;
    for b in &d.ust_dugmeler {
        t.yuvarlak_dikdortgen(b.x, b.y, b.g, b.h, 6 * o, YESIL);
        t.yuvarlak_dikdortgen(b.x + o, b.y + o, b.g - 2 * o, b.h - 2 * o, 6 * o, PANEL_UST);
        let renk = if b.eylem == UstEylem::Evet { KIRMIZI } else { BEYAZ };
        t.yazi_orta(b.x, b.g, b.y + (b.h - 16 * o) / 2, b.etiket, renk, o);
    }
}

/// Açılır pencerenin (x, y, genişlik, yükseklik) dikdörtgeni.
fn ust_kutu(d: &Durum) -> (usize, usize, usize, usize) {
    let o = d.o;
    let mut kg = 0;
    for (s, _) in &d.ust_satirlar {
        kg = kg.max(Tuval::yazi_genislik(s, o));
    }
    let bg = (kg + 40 * o).max(360 * o).min(d.w - 20);
    let ekstra = if d.ust == Ust::Hakkinda { 96 * o + 12 * o } else { 0 };
    let bh = 44 * o + ekstra + d.ust_satirlar.len() * 22 * o + 64 * o;
    ((d.w - bg) / 2, (d.h.saturating_sub(bh)) / 2, bg, bh)
}

fn ust_dugmelerini_kur(d: &mut Durum) {
    let o = d.o;
    let (bx, by, bg, bh) = ust_kutu(d);
    d.ust_dugmeler.clear();
    let yy = by + bh - 48 * o;
    let h = 32 * o;
    match d.ust {
        Ust::Sistem | Ust::Hakkinda => {
            let g = Tuval::yazi_genislik("Kapat (Esc)", o) + 28 * o;
            d.ust_dugmeler.push(UstDugme { x: bx + (bg - g) / 2, y: yy, g, h, etiket: "Kapat (Esc)", eylem: UstEylem::Kapat });
        }
        Ust::KapatOnay | Ust::YenidenOnay => {
            let et_evet = if d.ust == Ust::KapatOnay { "Evet, kapat (e)" } else { "Evet, yeniden başlat (e)" };
            let g1 = Tuval::yazi_genislik(et_evet, o) + 28 * o;
            let g2 = Tuval::yazi_genislik("Vazgeç (Esc)", o) + 28 * o;
            let toplam = g1 + g2 + 12 * o;
            let x0 = bx + (bg - toplam) / 2;
            d.ust_dugmeler.push(UstDugme { x: x0, y: yy, g: g1, h, etiket: et_evet, eylem: UstEylem::Evet });
            d.ust_dugmeler.push(UstDugme { x: x0 + g1 + 12 * o, y: yy, g: g2, h, etiket: "Vazgeç (Esc)", eylem: UstEylem::Kapat });
        }
        Ust::Yok => {}
    }
}

/// Tüm masaüstünü sıfırdan çizer: duvar kâğıdı, panel, dock, pencere, terminal hücreleri, açılır pencere.
fn tum_ciz(d: &Durum) {
    ekran_islem(|e| {
        e.pencere_tasi(d.pen_x + d.pad, d.pen_y + d.baslik_h + d.pad);
        e.cizim(|t, _| {
            t.duvar_kagidi(0, 0, d.w, d.h);
            panel_ciz(t, d);
            dock_ciz(t, d);
            pencere_ciz(t, d);
        });
        e.hucreleri_yeniden_ciz();
        if d.ust != Ust::Yok {
            e.cizim(|t, _| ust_ciz(t, d));
        }
    });
}

fn panel_yenile(d: &Durum) {
    ekran_islem(|e| e.cizim(|t, _| panel_ciz(t, d)));
}

fn dock_yenile(d: &Durum) {
    ekran_islem(|e| e.cizim(|t, _| dock_ciz(t, d)));
}

// ------------------------------------------------------------------------------------------------ içerik

fn sistem_satirlari() -> Vec<(String, u32)> {
    let mut v: Vec<(String, u32)> = Vec::new();
    v.push((format!("KonseyOS {} (Rust, sıfırdan)", env!("CARGO_PKG_VERSION")), BEYAZ));
    if let Some((g, y, _, _, bicim, olcek)) = ekran_islem(|e| e.ozet()) {
        v.push((format!("Ekran: {}x{} {}, yazı ölçeği {}x", g, y, bicim, olcek), GRI));
    }
    v.push((format!("USB: {}", crate::usb::ozet()), GRI));
    let (nx, smep, smap) = crate::kullanici::korumalar();
    let ac = |b: bool| if b { "açık" } else { "KAPALI" };
    let koruma_renk = if nx && smep && smap { YESIL } else { SARI };
    v.push((format!("CPU korumaları: NX {}, SMEP {}, SMAP {}", ac(nx), ac(smep), ac(smap)), koruma_renk));
    v.push((
        if fare::var() {
            format!("Fare: PS/2 var{}", if fare::tekerlek_var() { " (tekerlek)" } else { "" })
        } else if crate::usb::fare_var() {
            "Fare: USB (xHCI)".to_string()
        } else {
            "Fare: yok (yalnızca klavye)".to_string()
        },
        GRI,
    ));
    match crate::tcpip::adres() {
        Some(a) => v.push((format!("IP adresi: {} (DHCP)", a), BEYAZ)),
        None => v.push(("IP adresi: yok".to_string(), SARI)),
    }
    for s in crate::tcpip::ag_tanilama().lines() {
        v.push((s.to_string(), if s.contains("YOK") { SARI } else { GRI }));
    }
    if let Some(m) = crate::tcpip::mac() {
        v.push((format!("MAC (her açılışta rastgele): {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}", m[0], m[1], m[2], m[3], m[4], m[5]), GRI));
    }
    if crate::kabuk::tor_bagli() {
        v.push(("Tor: bağlı (imzalı uzlaşı doğrulandı)".to_string(), YESIL));
    } else {
        v.push(("Tor: bağlı değil (Bağlan düğmesi)".to_string(), SARI));
    }
    let (g, dsn) = (crate::cikis::GECEN.load(Ordering::Relaxed), crate::cikis::DUSEN.load(Ordering::Relaxed));
    v.push((format!("Çıkış filtresi: {} çerçeve geçti, {} düşürüldü", g, dsn), GRI));
    let (kul, bos) = crate::bellek::yigin_kullanim();
    v.push((format!("Bellek: {} KiB kullanımda, {} KiB boş", kul / 1024, bos / 1024), GRI));
    let (saat, guvenli) = saat_metni();
    v.push((format!("Saat: {} ({})", saat, if guvenli { "doğrulanmış" } else { "donanım saati, güvenilmez" }), GRI));
    v.push(("Araştırma sürümü: denetlenmedi, gerçek donanımda denenmedi.".to_string(), SARI));
    // uzun satırları kelimelerden böl (pencere taşmasın)
    let mut sonuc: Vec<(String, u32)> = Vec::new();
    for (s, r) in v {
        let mut satir = String::new();
        for kelime in s.split(' ') {
            if !satir.is_empty() && satir.chars().count() + 1 + kelime.chars().count() > 62 {
                sonuc.push((core::mem::take(&mut satir), r));
            }
            if !satir.is_empty() {
                satir.push(' ');
            }
            satir.push_str(kelime);
        }
        sonuc.push((satir, r));
    }
    sonuc
}

fn hakkinda_satirlari() -> Vec<(String, u32)> {
    let mut v: Vec<(String, u32)> = Vec::new();
    v.push((format!("KonseyOS {}", env!("CARGO_PKG_VERSION")), YESIL));
    v.push(("Rust ile sıfırdan yazılmış, Türkçe, Tor üzerinden çalışan çekirdek.".to_string(), BEYAZ));
    v.push(("Tek çıkış yolu: Tor. Diğer tüm ağ trafiği çekirdekte süzülür.".to_string(), GRI));
    v.push(("Kapat/Yeniden başlat bilinen gizli verileri siler.".to_string(), GRI));
    v.push(("Araştırma amaçlıdır: gerçek anonimlik ihtiyacı için KULLANMAYIN.".to_string(), SARI));
    v
}

fn ust_ac(d: &mut Durum, ust: Ust) {
    d.ust = ust;
    d.ust_satirlar = match ust {
        Ust::Sistem => sistem_satirlari(),
        Ust::Hakkinda => hakkinda_satirlari(),
        Ust::KapatOnay => alloc::vec![
            ("Bilinen gizli veriler (yığın, anahtarlar, ekran, tuş tamponu) silinecek".to_string(), BEYAZ),
            ("ve cihaz kapatılacak.".to_string(), BEYAZ),
        ],
        Ust::YenidenOnay => alloc::vec![
            ("Bilinen gizli veriler (yığın, anahtarlar, ekran, tuş tamponu) silinecek".to_string(), BEYAZ),
            ("ve cihaz yeniden başlatılacak.".to_string(), BEYAZ),
        ],
        Ust::Yok => Vec::new(),
    };
    ust_dugmelerini_kur(d);
    MODAL.store(ust != Ust::Yok, Ordering::SeqCst);
    tum_ciz(d);
}

fn komut_yaz(s: &str, enter: bool) {
    for c in s.chars() {
        kesme::tus_ekle(Tus::Harf(c));
    }
    if enter {
        kesme::tus_ekle(Tus::Enter);
    }
}

fn eylem_calistir(d: &mut Durum, e: Eylem) {
    match e {
        Eylem::Komut(k) => komut_yaz(k, true),
        Eylem::Onek(k) => komut_yaz(k, false),
        Eylem::Sistem => ust_ac(d, Ust::Sistem),
        Eylem::Hakkinda => ust_ac(d, Ust::Hakkinda),
        Eylem::Kapat => ust_ac(d, Ust::KapatOnay),
        Eylem::Yeniden => ust_ac(d, Ust::YenidenOnay),
    }
}

fn icinde(x: i32, y: i32, rx: usize, ry: usize, rg: usize, rh: usize) -> bool {
    x >= rx as i32 && y >= ry as i32 && x < (rx + rg) as i32 && y < (ry + rh) as i32
}

fn hover_bul(d: &Durum) -> Option<usize> {
    let (x, y) = (d.fx, d.fy);
    if d.ust != Ust::Yok {
        return None;
    }
    for (i, b) in d.dugmeler.iter().enumerate() {
        if icinde(x, y, b.x, b.y, b.g, b.h) {
            return Some(i);
        }
    }
    let (lx, ly, ls) = d.logo;
    if icinde(x, y, lx, ly, ls, ls) {
        return Some(usize::MAX);
    }
    None
}

// ------------------------------------------------------------------------------------------------ kurulum ve görev

/// Masaüstünü kurar ve çizer. Dönüş false ise (ekran küçük) çağıran metin kipine döner.
pub fn baslat() -> bool {
    let Some((w, h, o, hg, hy)) = ekran_islem(|e| {
        let (w, h) = e.ekran_boyutu();
        let (hg, hy) = e.hucre_boyutu();
        (w, h, e.olcek(), hg, hy)
    }) else {
        return false;
    };
    if w < 640 || h < 400 {
        return false;
    }
    let panel_h = 32 * o;
    let dock_h = 56 * o;
    let kenar = 12 * o;
    let baslik_h = 28 * o;
    let pad = 8 * o;
    let kullanilabilir_y = h.saturating_sub(panel_h + dock_h + 2 * kenar);
    // pencere: ekranın ~%76 x %74'ü (duvar kâğıdı kenarlarda görünür); küçük ekranda daha büyük
    let hedef_g = (w * 76 / 100).max(w.min(720 * o)).min(w.saturating_sub(2 * kenar));
    let hedef_y = (kullanilabilir_y * 74 / 100).max(kullanilabilir_y.min(380 * o));
    let sutun = hedef_g.saturating_sub(2 * pad) / hg;
    let satir = hedef_y.saturating_sub(baslik_h + 2 * pad) / hy;
    if satir < 10 || sutun < 40 {
        return false;
    }
    let pen_g = sutun * hg + 2 * pad;
    let pen_h = baslik_h + satir * hy + 2 * pad;
    let pen_x = (w - pen_g) / 2;
    let pen_y = panel_h + kenar + kullanilabilir_y.saturating_sub(pen_h) / 2;
    let mut d = Durum {
        o,
        w,
        h,
        panel_h,
        dock_h,
        pen_x,
        pen_y,
        pen_g,
        pen_h,
        baslik_h,
        pad,
        dugmeler: Vec::new(),
        logo: (0, 0, 0),
        ust: Ust::Yok,
        ust_satirlar: Vec::new(),
        ust_dugmeler: Vec::new(),
        surukle: None,
        fx: (w / 2) as i32,
        fy: (h / 2) as i32,
        sol: false,
        hover: None,
        son_saniye: 0,
        son_panel: (false, false, false),
    };
    dock_hesapla(&mut d);
    ACILIS_AKTIF.store(false, Ordering::SeqCst);
    ekran_islem(|e| {
        e.cizim_kapat(false);
        e.pencere_ayarla(pen_x + pad, pen_y + baslik_h + pad, sutun, satir);
    });
    let fare_var = fare::baslat() || crate::usb::fare_var();
    ekran_islem(|e| {
        if fare_var {
            e.fare_ac(w / 2, h / 2);
        }
    });
    tum_ciz(&d);
    *DURUM.lock() = Some(d);
    gorev::baslat(gorev_dongusu());
    true
}

async fn gorev_dongusu() {
    loop {
        gorev::uyku_ms(10).await;
        isle();
    }
}

fn isle() {
    let mut g = DURUM.lock();
    let Some(d) = g.as_mut() else { return };

    // ---- klavye: açılır pencere açıkken tuşlar buraya gelir
    if MODAL.load(Ordering::SeqCst) {
        while let Some(t) = kesme::tus_modal_oku() {
            match (d.ust, t) {
                (_, Tus::Esc) | (Ust::Sistem, Tus::Enter) | (Ust::Hakkinda, Tus::Enter) => ust_ac(d, Ust::Yok),
                (Ust::KapatOnay, Tus::Harf('e')) | (Ust::KapatOnay, Tus::Harf('E')) => crate::guc::kapat(),
                (Ust::YenidenOnay, Tus::Harf('e')) | (Ust::YenidenOnay, Tus::Harf('E')) => crate::guc::yeniden_baslat(),
                (_, Tus::Enter) => ust_ac(d, Ust::Yok),
                _ => {}
            }
        }
    }

    // ---- fare
    let hiz = if d.w >= 1900 { 2 } else { 1 };
    let mut hareket = false;
    let mut basma = false;
    let mut birakma = false;
    while let Some(ev) = fare::olay_oku() {
        d.fx = (d.fx + ev.dx * hiz).clamp(0, d.w as i32 - 1);
        d.fy = (d.fy + ev.dy * hiz).clamp(0, d.h as i32 - 1);
        hareket |= ev.dx != 0 || ev.dy != 0;
        if ev.tekerlek != 0 && d.ust == Ust::Yok {
            ekran_islem(|e| e.kaydir(-ev.tekerlek as isize * 3));
        }
        let sol = ev.dugme & 1 != 0;
        if sol && !d.sol {
            basma = true;
        }
        if !sol && d.sol {
            birakma = true;
        }
        d.sol = sol;
    }
    if hareket {
        let (x, y) = (d.fx as usize, d.fy as usize);
        ekran_islem(|e| e.fare_tasi(x, y));
    }
    if birakma {
        d.surukle = None;
    }
    if basma {
        if d.ust != Ust::Yok {
            let (x, y) = (d.fx, d.fy);
            let mut sec = None;
            for b in &d.ust_dugmeler {
                if icinde(x, y, b.x, b.y, b.g, b.h) {
                    sec = Some(b.eylem);
                }
            }
            match (sec, d.ust) {
                (Some(UstEylem::Kapat), _) => ust_ac(d, Ust::Yok),
                (Some(UstEylem::Evet), Ust::KapatOnay) => crate::guc::kapat(),
                (Some(UstEylem::Evet), Ust::YenidenOnay) => crate::guc::yeniden_baslat(),
                _ => {}
            }
        } else if let Some(h) = hover_bul(d) {
            if h == usize::MAX {
                eylem_calistir(d, Eylem::Hakkinda);
            } else {
                let e = d.dugmeler[h].eylem;
                eylem_calistir(d, e);
            }
        } else if icinde(d.fx, d.fy, d.pen_x, d.pen_y, d.pen_g, d.baslik_h) {
            d.surukle = Some((d.fx - d.pen_x as i32, d.fy - d.pen_y as i32));
        }
    }
    if let Some((ox, oy)) = d.surukle {
        if hareket {
            let en_x = d.w.saturating_sub(d.pen_g) as i32;
            // pencere tümüyle panel ile dock arasında kalır (alt satırlar dock'un altında kaybolmasın)
            let en_y = d.h.saturating_sub(d.dock_h + d.pen_h) as i32;
            let nx = (d.fx - ox).clamp(0, en_x.max(0)) as usize;
            let ny = (d.fy - oy).clamp(d.panel_h as i32, en_y.max(d.panel_h as i32)) as usize;
            if nx != d.pen_x || ny != d.pen_y {
                d.pen_x = nx;
                d.pen_y = ny;
                tum_ciz(d);
            }
        }
    }

    // ---- üzerine gelme (dock vurgusu)
    let yeni_hover = hover_bul(d);
    if yeni_hover != d.hover {
        d.hover = yeni_hover;
        dock_yenile(d);
    }

    // ---- panel: saniyede bir ya da durum değişince
    let sn = gorev::simdi_ms() / 1000;
    let durum = panel_durumu();
    if (sn != d.son_saniye || durum != d.son_panel) && d.surukle.is_none() {
        d.son_saniye = sn;
        d.son_panel = durum;
        panel_yenile(d);
    }
}

/// Masaüstü kurulu ve çalışıyor mu (kabuk/sınama kodu için)?
pub fn aktif() -> bool {
    DURUM.lock().is_some()
}
