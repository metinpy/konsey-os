//! Masaüstü: açılış ekranı, üst panel (logo, Tor/ağ/saat), alt dock (düğmeler) ve pencere yöneticisi (Kabuk, Sistem,
//! Yardım, Hakkında pencereleri; üst üste açılır, başlıktan sürüklenir, X ile kapanır, tıklanan öne gelir). Her şey çerçeve
//! tamponuna kendi çizim katmanımızla (`grafik.rs`) çizilir; GPU ya da pencere kitaplığı yoktur. Kabuk penceresi doğrudan
//! ekrana yazar ve üstündeki pencerelerin piksellerini atlar (`Ekran::ortu_ayarla`); ek arka tampon yoktur.
//! Düğmeler, kabuğa tuş yazarak çalışır (aynı komutlar, aynı güvenlik yolu).
//! Sınır: yeniden boyutlandırma ve küçültme yoktur; gerçek donanımda denenmedi.
use crate::ekran::{self, Ekran};
use crate::grafik::*;
use crate::klavye::Tus;
use crate::{fare, gorev, kesme};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use spin::Mutex;

/// Onay penceresi açıkken ya da odak kabuk penceresinde değilken tuşlar kabuğa gitmez.
pub static MODAL: AtomicBool = AtomicBool::new(false);
static ACILIS_AKTIF: AtomicBool = AtomicBool::new(false);

fn ekran_islem<R>(f: impl FnOnce(&mut Ekran) -> R) -> Option<R> {
    x86_64::instructions::interrupts::without_interrupts(|| ekran::EKRAN.lock().as_mut().map(f))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Eylem {
    Komut(&'static str),
    Onek(&'static str),
    Pencere(PTur),
    Kapat,
    Yeniden,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum PTur {
    Kabuk,
    Sistem,
    Yardim,
    Hakkinda,
}

/// Bir pencere. `satirlar` kabuk dışındaki pencerelerin içeriğidir (kabuk içeriği `Ekran` ızgarasındadır).
struct Pencere {
    tur: PTur,
    x: usize,
    y: usize,
    g: usize,
    h: usize,
    satirlar: Vec<(String, u32)>,
}

/// Onay penceresi (kalıcı: kapanana kadar başka yere tıklanamaz).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ust {
    Yok,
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
    /// Arkadan öne doğru sıralı açık pencereler (son eleman odakta).
    pencereler: Vec<Pencere>,
    /// Kabuk penceresi kapatılınca yerini hatırlamak için.
    kabuk_yeri: (usize, usize, usize, usize),
    son_sistem: u64,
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
    let tanimlar: [(&'static str, Eylem); 10] = [
        ("Kabuk", Eylem::Pencere(PTur::Kabuk)),
        ("Bağlan", Eylem::Komut("baglan")),
        ("IP'm", Eylem::Komut("ip")),
        ("Ara", Eylem::Onek("ara ")),
        ("Sayfa", Eylem::Onek("getir ")),
        ("Sistem", Eylem::Pencere(PTur::Sistem)),
        ("Yardım", Eylem::Pencere(PTur::Yardim)),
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
        // açık pencerenin düğmesinin altında çizgi
        if let Eylem::Pencere(tur) = b.eylem {
            if d.pencereler.iter().any(|p| p.tur == tur) {
                t.dikdortgen(b.x + 8 * o, b.y + b.h + 3 * o, b.g.saturating_sub(16 * o), 2 * o, YESIL);
            }
        }
    }
}

fn baslik(tur: PTur) -> &'static str {
    match tur {
        PTur::Kabuk => "Kabuk: KonseyOS",
        PTur::Sistem => "Sistem durumu",
        PTur::Yardim => "Yardım: komutlar",
        PTur::Hakkinda => "KonseyOS hakkında",
    }
}

/// Başlıktaki kapatma (X) düğmesinin dikdörtgeni.
fn carpi_kutu(d: &Durum, p: &Pencere) -> (usize, usize, usize, usize) {
    let s = d.baslik_h - 8 * d.o;
    (p.x + p.g - s - 6 * d.o, p.y + 4 * d.o, s, s)
}

fn pencere_ciz(t: &mut Tuval, d: &Durum, p: &Pencere, odakta: bool) {
    let o = d.o;
    // gölge (yalnızca pencerenin dışında kalan şeritler çizilir: gövde zaten üstünü örter)
    t.dikdortgen(p.x + 6 * o, p.y + 6 * o, p.g, p.h, 0x020806);
    let govde = if p.tur == PTur::Kabuk { 0x000000 } else { PANEL };
    t.dikdortgen(p.x, p.y, p.g, p.h, govde);
    t.cerceve(p.x, p.y, p.g, p.h, o.max(1), if odakta { YESIL } else { YESIL_KOYU });
    let (ust, alt) = if odakta { (0x1a7355, 0x0f3d2e) } else { (0x12332a, 0x0c221b) };
    t.degrade(p.x + o, p.y + o, p.g - 2 * o, d.baslik_h - o, ust, alt);
    let ty = p.y + (d.baslik_h - 16 * o) / 2;
    t.rgba(p.x + 8 * o, ty, LOGO_24, 24, 24, 16 * o, 16 * o);
    t.yazi(p.x + 30 * o, ty, baslik(p.tur), if odakta { BEYAZ } else { GRI }, o);
    let (cx, cy, cg, ch) = carpi_kutu(d, p);
    t.yuvarlak_dikdortgen(cx, cy, cg, ch, 4 * o, if odakta { KIRMIZI } else { 0x3a4a44 });
    t.yazi_orta(cx, cg, cy + ch.saturating_sub(16 * o) / 2, "x", BEYAZ, o);

    if p.tur == PTur::Kabuk {
        return;
    }
    let mut y = p.y + d.baslik_h + 12 * o;
    if p.tur == PTur::Hakkinda {
        let s = 96 * o;
        t.rgba(p.x + (p.g - s) / 2, y, LOGO_256, 256, 256, s, s);
        y += s + 12 * o;
    }
    let sigan = p.g.saturating_sub(24 * o) / Tuval::yazi_genislik("m", o).max(1);
    for (s, r) in &p.satirlar {
        if y + 18 * o > p.y + p.h {
            break;
        }
        if s.chars().count() > sigan {
            let kisa: String = s.chars().take(sigan).collect();
            t.yazi(p.x + 12 * o, y, &kisa, *r, o);
        } else {
            t.yazi(p.x + 12 * o, y, s, *r, o);
        }
        y += 20 * o;
    }
}

fn ust_ciz(t: &mut Tuval, d: &Durum) {
    if d.ust == Ust::Yok {
        return;
    }
    let o = d.o;
    let (bx, by, bg, bh) = ust_kutu(d);
    t.dikdortgen(bx + 8 * o, by + 8 * o, bg, bh, 0x010403);
    t.dikdortgen(bx, by, bg, bh, PANEL);
    t.cerceve(bx, by, bg, bh, 2 * o, YESIL);
    t.degrade(bx + 2 * o, by + 2 * o, bg - 4 * o, 30 * o, 0x145a43, 0x0c2e23);
    let baslik = if d.ust == Ust::KapatOnay { "Kapat" } else { "Yeniden başlat" };
    t.yazi(bx + 14 * o, by + 7 * o, baslik, BEYAZ, o);
    let mut y = by + 44 * o;
    for (s, r) in &d.ust_satirlar {
        t.yazi(bx + 16 * o, y, s, *r, o);
        y += 22 * o;
    }
    for b in &d.ust_dugmeler {
        t.yuvarlak_dikdortgen(b.x, b.y, b.g, b.h, 6 * o, YESIL);
        t.yuvarlak_dikdortgen(b.x + o, b.y + o, b.g - 2 * o, b.h - 2 * o, 6 * o, PANEL_UST);
        let renk = if b.eylem == UstEylem::Evet { KIRMIZI } else { BEYAZ };
        t.yazi_orta(b.x, b.g, b.y + (b.h - 16 * o) / 2, b.etiket, renk, o);
    }
}

/// Onay penceresinin (x, y, genişlik, yükseklik) dikdörtgeni.
fn ust_kutu(d: &Durum) -> (usize, usize, usize, usize) {
    let o = d.o;
    let mut kg = 0;
    for (s, _) in &d.ust_satirlar {
        kg = kg.max(Tuval::yazi_genislik(s, o));
    }
    let bg = (kg + 40 * o).max(360 * o).min(d.w - 20);
    let bh = 44 * o + d.ust_satirlar.len() * 22 * o + 64 * o;
    ((d.w - bg) / 2, (d.h.saturating_sub(bh)) / 2, bg, bh)
}

fn ust_dugmelerini_kur(d: &mut Durum) {
    let o = d.o;
    d.ust_dugmeler.clear();
    if d.ust == Ust::Yok {
        return;
    }
    let (bx, by, bg, bh) = ust_kutu(d);
    let yy = by + bh - 48 * o;
    let h = 32 * o;
    let et_evet = if d.ust == Ust::KapatOnay { "Evet, kapat (e)" } else { "Evet, yeniden başlat (e)" };
    let g1 = Tuval::yazi_genislik(et_evet, o) + 28 * o;
    let g2 = Tuval::yazi_genislik("Vazgeç (Esc)", o) + 28 * o;
    let x0 = bx + (bg - g1 - g2 - 12 * o) / 2;
    d.ust_dugmeler.push(UstDugme { x: x0, y: yy, g: g1, h, etiket: et_evet, eylem: UstEylem::Evet });
    d.ust_dugmeler.push(UstDugme { x: x0 + g1 + 12 * o, y: yy, g: g2, h, etiket: "Vazgeç (Esc)", eylem: UstEylem::Kapat });
}

// ------------------------------------------------------------------------------------------------ pencere yığını

/// Kabuk penceresinin üstünde kalan alanlar (kabuk kapalıysa tüm ekran): kabuk oralara çizmez.
fn ortuler(d: &Durum) -> Vec<(usize, usize, usize, usize)> {
    let Some(k) = d.pencereler.iter().position(|p| p.tur == PTur::Kabuk) else {
        return alloc::vec![(0, 0, d.w, d.h)];
    };
    let golge = 6 * d.o;
    let mut v = Vec::new();
    for p in &d.pencereler[k + 1..] {
        v.push((p.x, p.y, p.g, p.h));
        v.push((p.x + golge, p.y + golge, p.g, p.h));
    }
    if d.ust != Ust::Yok {
        let (bx, by, bg, bh) = ust_kutu(d);
        v.push((bx, by, bg + 8 * d.o, bh + 8 * d.o));
    }
    v
}

/// Tüm pencereleri arkadan öne çizer (duvar kâğıdına dokunmaz), en üste onay penceresini koyar.
fn yigin_ciz(d: &Durum, e: &mut Ekran) {
    let ortu = ortuler(d);
    e.ortu_ayarla(&ortu);
    for (i, p) in d.pencereler.iter().enumerate() {
        let odakta = i + 1 == d.pencereler.len() && d.ust == Ust::Yok;
        e.cizim(|t, _| pencere_ciz(t, d, p, odakta));
        if p.tur == PTur::Kabuk {
            e.pencere_tasi(p.x + d.pad, p.y + d.baslik_h + d.pad);
            e.hucreleri_yeniden_ciz();
        }
    }
    e.cizim(|t, _| ust_ciz(t, d));
}

/// Odağa göre tuşların kabuğa gidip gitmeyeceğini ayarlar.
fn odak_guncelle(d: &Durum) {
    let kabukta = d.pencereler.last().map(|p| p.tur == PTur::Kabuk).unwrap_or(false);
    MODAL.store(d.ust != Ust::Yok || !kabukta, Ordering::SeqCst);
}

/// `acilan` alan (kapanan/taşınan pencerenin eski yeri) duvar kâğıdıyla temizlenir, sonra yığın yeniden çizilir.
fn yenile(d: &Durum, acilan: Option<(usize, usize, usize, usize)>) {
    odak_guncelle(d);
    ekran_islem(|e| {
        if let Some((x, y, g, h)) = acilan {
            let golge = 8 * d.o;
            e.cizim(|t, _| t.duvar_kagidi(x, y, g + golge, h + golge));
        }
        yigin_ciz(d, e);
        e.cizim(|t, _| dock_ciz(t, d));
    });
}

/// Tüm masaüstünü sıfırdan çizer: duvar kâğıdı, panel, dock, pencereler.
fn tum_ciz(d: &Durum) {
    ekran_islem(|e| {
        e.cizim(|t, _| {
            t.duvar_kagidi(0, 0, d.w, d.h);
            panel_ciz(t, d);
            dock_ciz(t, d);
        });
        yigin_ciz(d, e);
    });
}

fn panel_yenile(d: &Durum) {
    ekran_islem(|e| e.cizim(|t, _| panel_ciz(t, d)));
}

fn dock_yenile(d: &Durum) {
    ekran_islem(|e| e.cizim(|t, _| dock_ciz(t, d)));
}

/// Kabuk dışındaki bir pencerenin boyutunu içeriğe göre belirleyip kademeli yerleştirir.
fn pencere_olustur(d: &Durum, tur: PTur) -> Pencere {
    let o = d.o;
    let satirlar = match tur {
        PTur::Sistem => sistem_satirlari(),
        PTur::Yardim => yardim_satirlari(),
        PTur::Hakkinda => hakkinda_satirlari(),
        PTur::Kabuk => Vec::new(),
    };
    let en_uzun = satirlar.iter().map(|(s, _)| Tuval::yazi_genislik(s, o)).max().unwrap_or(0);
    let g = (en_uzun + 28 * o).max(380 * o).min(d.w.saturating_sub(24 * o));
    let logo = if tur == PTur::Hakkinda { 108 * o } else { 0 };
    let pay = if tur == PTur::Sistem { 2 } else { 0 }; // canlı içerik satır sayısı değişebilir
    let en_yuksek = d.h.saturating_sub(d.panel_h + d.dock_h + 14 * o);
    let h = (d.baslik_h + 24 * o + logo + (satirlar.len() + pay) * 20 * o).min(en_yuksek);
    // pencereler birbirini tümüyle örtmesin: Sistem sağda, Yardım solda, Hakkında ortada
    let x = match tur {
        PTur::Sistem => d.w.saturating_sub(g + 24 * o),
        PTur::Yardim => 24 * o,
        _ => d.w.saturating_sub(g) / 2,
    }
    .min(d.w.saturating_sub(g + 8 * o));
    let kayma = if tur == PTur::Hakkinda { 48 * o } else { 0 };
    let y = (d.panel_h + 8 * o + en_yuksek.saturating_sub(h) / 2 + kayma).min(d.h.saturating_sub(d.dock_h + h + 6 * o)).max(d.panel_h);
    Pencere { tur, x, y, g, h, satirlar }
}

/// Pencereyi açar ya da açıksa öne getirir.
fn pencere_ac(d: &mut Durum, tur: PTur) {
    if let Some(i) = d.pencereler.iter().position(|p| p.tur == tur) {
        one_getir(d, i);
        return;
    }
    let p = if tur == PTur::Kabuk {
        let (x, y, g, h) = d.kabuk_yeri;
        Pencere { tur, x, y, g, h, satirlar: Vec::new() }
    } else {
        pencere_olustur(d, tur)
    };
    d.pencereler.push(p);
    yenile(d, None);
}

fn one_getir(d: &mut Durum, i: usize) {
    if i + 1 != d.pencereler.len() {
        let p = d.pencereler.remove(i);
        d.pencereler.push(p);
        yenile(d, None);
    }
}

fn pencere_kapat(d: &mut Durum, i: usize) {
    let p = d.pencereler.remove(i);
    d.surukle = None;
    if p.tur == PTur::Kabuk {
        d.kabuk_yeri = (p.x, p.y, p.g, p.h);
    }
    yenile(d, Some((p.x, p.y, p.g, p.h)));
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
    let guvenli = saat_metni().1;
    v.push((format!("Saat kaynağı: {}", if guvenli { "doğrulanmış" } else { "donanım saati, güvenilmez" }), GRI));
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

fn yardim_satirlari() -> Vec<(String, u32)> {
    let mut v: Vec<(String, u32)> = Vec::new();
    for (k, a) in crate::kabuk::YARDIM {
        v.push((format!("{:<19}{}", k, a), BEYAZ));
    }
    v.push(("Komutlar Kabuk penceresine yazılır. Tab tamamlar.".to_string(), GRI));
    v
}

fn ust_ac(d: &mut Durum, ust: Ust) {
    let eski = (d.ust != Ust::Yok).then(|| ust_kutu(d));
    d.ust = ust;
    d.surukle = None;
    d.ust_satirlar = match ust {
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
    // onay penceresi pencerelerin dışına taşabilir: kapanırken her şey yeniden çizilir
    odak_guncelle(d);
    if eski.is_some() {
        tum_ciz(d);
    } else {
        yenile(d, None);
    }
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
        // komut düğmeleri önce kabuk penceresini açar/öne getirir (tuşlar oraya gider)
        Eylem::Komut(k) => {
            pencere_ac(d, PTur::Kabuk);
            komut_yaz(k, true);
        }
        Eylem::Onek(k) => {
            pencere_ac(d, PTur::Kabuk);
            komut_yaz(k, false);
        }
        Eylem::Pencere(tur) => pencere_ac(d, tur),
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
        pencereler: alloc::vec![Pencere { tur: PTur::Kabuk, x: pen_x, y: pen_y, g: pen_g, h: pen_h, satirlar: Vec::new() }],
        kabuk_yeri: (pen_x, pen_y, pen_g, pen_h),
        son_sistem: 0,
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

    // ---- klavye: onay penceresi açıkken ya da odak kabukta değilken tuşlar buraya gelir
    while MODAL.load(Ordering::SeqCst) {
        let Some(t) = kesme::tus_modal_oku() else { break };
        match (d.ust, t) {
            (Ust::KapatOnay, Tus::Harf('e')) | (Ust::KapatOnay, Tus::Harf('E')) => crate::guc::kapat(),
            (Ust::YenidenOnay, Tus::Harf('e')) | (Ust::YenidenOnay, Tus::Harf('E')) => crate::guc::yeniden_baslat(),
            (Ust::Yok, Tus::Esc) | (Ust::Yok, Tus::Enter) => {
                if let Some(i) = d.pencereler.iter().rposition(|p| p.tur != PTur::Kabuk) {
                    pencere_kapat(d, i);
                }
            }
            (_, Tus::Esc) | (_, Tus::Enter) => ust_ac(d, Ust::Yok),
            _ => {}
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
        if ev.tekerlek != 0 && d.ust == Ust::Yok && d.pencereler.last().map(|p| p.tur == PTur::Kabuk).unwrap_or(false) {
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
                eylem_calistir(d, Eylem::Pencere(PTur::Hakkinda));
            } else {
                let e = d.dugmeler[h].eylem;
                eylem_calistir(d, e);
            }
        } else if let Some(i) = d.pencereler.iter().rposition(|p| icinde(d.fx, d.fy, p.x, p.y, p.g, p.h)) {
            let p = &d.pencereler[i];
            let (cx, cy, cg, ch) = carpi_kutu(d, p);
            if icinde(d.fx, d.fy, cx, cy, cg, ch) {
                pencere_kapat(d, i);
            } else {
                let tutma = icinde(d.fx, d.fy, p.x, p.y, p.g, d.baslik_h).then(|| (d.fx - p.x as i32, d.fy - p.y as i32));
                one_getir(d, i);
                d.surukle = tutma;
            }
        }
    }
    if let Some((ox, oy)) = d.surukle {
        let golge = 6 * d.o;
        if let (true, Some(p)) = (hareket, d.pencereler.last()) {
            let eski = (p.x, p.y, p.g, p.h);
            let en_x = d.w.saturating_sub(p.g + golge) as i32;
            // pencere tümüyle panel ile dock arasında kalır
            let en_y = d.h.saturating_sub(d.dock_h + p.h + golge) as i32;
            let nx = (d.fx - ox).clamp(0, en_x.max(0)) as usize;
            let ny = (d.fy - oy).clamp(d.panel_h as i32, en_y.max(d.panel_h as i32)) as usize;
            if (nx, ny) != (eski.0, eski.1) {
                if let Some(p) = d.pencereler.last_mut() {
                    p.x = nx;
                    p.y = ny;
                }
                yenile(d, Some(eski));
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

    // ---- Sistem penceresi açıksa içeriği canlı tutulur (yalnızca değişince çizilir)
    if sn >= d.son_sistem + 2 && d.surukle.is_none() && d.ust == Ust::Yok {
        d.son_sistem = sn;
        if let Some(i) = d.pencereler.iter().position(|p| p.tur == PTur::Sistem) {
            let yeni = sistem_satirlari();
            if yeni != d.pencereler[i].satirlar {
                d.pencereler[i].satirlar = yeni;
                yenile(d, None);
            }
        }
    }
}

/// Masaüstü kurulu ve çalışıyor mu (kabuk/sınama kodu için)?
pub fn aktif() -> bool {
    DURUM.lock().is_some()
}
