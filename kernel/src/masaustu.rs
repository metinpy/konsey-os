//! Masaüstü: açılış ekranı, üst panel (logo, Tor/ağ/saat), alt dock (düğmeler) ve pencere yöneticisi (Kabuk, Sistem,
//! Yardım, Hakkında pencereleri; üst üste açılır, başlıktan sürüklenir, X ile kapanır, tıklanan öne gelir; kırmızı düğme kapatır, sarı düğme küçültür). Her şey çerçeve
//! tamponuna kendi çizim katmanımızla (`grafik.rs`) çizilir; GPU ya da pencere kitaplığı yoktur. Kabuk penceresi doğrudan
//! ekrana yazar ve üstündeki pencerelerin piksellerini atlar (`Ekran::ortu_ayarla`); ek arka tampon yoktur.
//! Düğmeler, kabuğa tuş yazarak çalışır (aynı komutlar, aynı güvenlik yolu).
//! Görünüm macOS'tan esinlidir (yuvarlak pencere, trafik ışığı düğmeleri, yüzen dock); ikonlar bize aittir ve kodla çizilir.
//! Sınır: yeniden boyutlandırma yoktur; gerçek donanımda denenmedi.
use crate::ekran::{self, Ekran};
use crate::grafik::*;
use crate::klavye::Tus;
use crate::tarayici::{self, TARAYICI};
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
    Tarayici,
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
    son_tarayici: u32,
    /// Son tam çizimdeki video sayfası ve kare boyutu.
    son_video: Option<(u32, Option<(usize, usize)>)>,
    /// Video tam ekranda mı.
    tam_ekran: bool,
    baslik_h: usize,
    pad: usize,
    dugmeler: Vec<Dugme>,
    /// Küçültülen (sarı düğme) pencereler: dock'tan geri açılır.
    kucuk: Vec<Pencere>,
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
    let tanimlar: [(&'static str, Eylem); 12] = [
        ("Hakkında", Eylem::Pencere(PTur::Hakkinda)),
        ("Kabuk", Eylem::Pencere(PTur::Kabuk)),
        ("Bağlan", Eylem::Komut("baglan")),
        ("Tarayıcı", Eylem::Pencere(PTur::Tarayici)),
        ("IP'm", Eylem::Komut("ip")),
        ("Ara", Eylem::Onek("ara ")),
        ("Sayfa", Eylem::Onek("getir ")),
        ("Sistem", Eylem::Pencere(PTur::Sistem)),
        ("Yardım", Eylem::Pencere(PTur::Yardim)),
        ("Temizle", Eylem::Komut("temizle")),
        ("Yeniden", Eylem::Yeniden),
        ("Kapat", Eylem::Kapat),
    ];
    let genislik = |et: &str, en_az: usize| (Tuval::yazi_genislik(et, o) + 8 * o).max(en_az);
    // dar ekranda öğe genişliğini küçült (dock taşmasın)
    let mut en_az = 58 * o;
    while en_az > 42 * o && tanimlar.iter().map(|(et, _)| genislik(et, en_az)).sum::<usize>() + 32 * o > d.w {
        en_az -= 2 * o;
    }
    let toplam: usize = tanimlar.iter().map(|(et, _)| genislik(et, en_az)).sum();
    let mut x = d.w.saturating_sub(toplam) / 2;
    let y = d.h - d.dock_h + 4 * o;
    d.dugmeler.clear();
    for (et, ey) in tanimlar {
        let g = genislik(et, en_az);
        d.dugmeler.push(Dugme { x, y, g, h: 72 * o, etiket: et, eylem: ey });
        x += g;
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
    // menü çubuğu: duvar kâğıdının üstünde yarı saydam
    t.duvar_kagidi(0, 0, d.w, d.panel_h);
    for y in 0..d.panel_h {
        for x in 0..d.w {
            let alttaki = t.oku(x, y);
            t.nokta(x, y, karistir(alttaki, 0x1b2b26, 200));
        }
    }
    let ly = (d.panel_h - 16 * o) / 2;
    t.rgba(12 * o, ly, LOGO_24, 24, 24, 16 * o, 16 * o);
    let ty = ly;
    let mut sx = 38 * o;
    sx += t.yazi(sx, ty, "KonseyOS", BEYAZ, o) + 18 * o;
    if let Some(p) = d.pencereler.last() {
        t.yazi(sx, ty, baslik(p.tur), GRI, o);
    }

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
    let nokta = 8 * o;
    let toplam = Tuval::yazi_genislik(&saat, o)
        + bosluk
        + Tuval::yazi_genislik(&ag_metin, o)
        + bosluk
        + nokta
        + 7 * o
        + Tuval::yazi_genislik(tor_metin, o);
    let mut x = d.w.saturating_sub(toplam + 14 * o);
    t.daire(x + nokta / 2, d.panel_h / 2, nokta / 2, tor_renk);
    x += nokta + 7 * o;
    x += t.yazi(x, ty, tor_metin, tor_renk, o) + bosluk;
    let agr = if ag { BEYAZ } else { GRI };
    x += t.yazi(x, ty, &ag_metin, agr, o) + bosluk;
    t.yazi(x, ty, &saat, saat_renk, o);
}

/// Dock ikonu (40x40 birim): renkli yuvarlak kare üzerine kodla çizilmiş simge. `x, y` sol üst köşe.
fn ikon_ciz(t: &mut Tuval, o: usize, x: usize, y: usize, eylem: Eylem) {
    let (ust, alt) = match eylem {
        Eylem::Pencere(PTur::Hakkinda) => (0x17352a, 0x08150f),
        Eylem::Pencere(PTur::Kabuk) => (0x2a3430, 0x070b09),
        Eylem::Pencere(PTur::Tarayici) => (0x7ee0ff, 0x2563c9),
        Eylem::Pencere(PTur::Sistem) => (0x9aa6a2, 0x58645f),
        Eylem::Pencere(PTur::Yardim) => (0xffd25e, 0xd99a1e),
        Eylem::Komut("baglan") => (0x3fe0a3, 0x108a5e),
        Eylem::Komut("ip") => (0x4cc3e8, 0x1a6fa8),
        Eylem::Onek("ara ") => (0x8fa0ff, 0x4652c4),
        Eylem::Onek(_) => (0xf4f8f6, 0xc3d1cb),
        Eylem::Komut(_) => (0x46c7b8, 0x14776d),
        Eylem::Yeniden => (0xffab52, 0xd4661a),
        Eylem::Kapat => (0xff6f61, 0xc22f25),
    };
    let zemin = karistir(ust, alt, 128);
    let beyaz = 0xffffff;
    t.yuvarlak(x, y, 40 * o, 40 * o, 10 * o, ust, alt, 255);
    let (mx, my) = (x + 20 * o, y + 20 * o);
    match eylem {
        Eylem::Pencere(PTur::Hakkinda) => t.rgba(x + 4 * o, y + 4 * o, LOGO_64, 64, 64, 32 * o, 32 * o),
        Eylem::Pencere(PTur::Kabuk) => {
            t.yazi(x + 8 * o, y + 7 * o, ">_", YESIL, o);
            t.dikdortgen(x + 8 * o, y + 29 * o, 24 * o, o, 0x2f4a3f);
        }
        Eylem::Pencere(PTur::Tarayici) => {
            // pusula
            t.daire(mx, my, 15 * o, beyaz);
            let k = |dx: isize, dy: isize| ((mx as isize + dx * o as isize) * 16, (my as isize + dy * o as isize) * 16);
            t.cokgen(&[k(9, -9), k(3, 3), k(-3, -3)], 0xe5483b);
            t.cokgen(&[k(-9, 9), k(-3, -3), k(3, 3)], 0x5a6b78);
            t.daire(mx, my, 2 * o, 0x33424d);
        }
        Eylem::Pencere(PTur::Sistem) => {
            for (i, kx) in [(0usize, 26usize), (1, 14), (2, 22)] {
                let ly = y + (11 + 9 * i) * o;
                t.dikdortgen(x + 8 * o, ly - o, 24 * o, 2 * o, beyaz);
                t.daire(x + kx * o, ly, 4 * o, beyaz);
                t.daire(x + kx * o, ly, 2 * o, zemin);
            }
        }
        Eylem::Pencere(PTur::Yardim) => {
            t.yazi(mx - Tuval::yazi_genislik("?", 2 * o) / 2, my - 16 * o, "?", beyaz, 2 * o);
        }
        Eylem::Komut("baglan") => {
            t.halka(mx, my, 14 * o, 2 * o, beyaz, |_, _| false);
            t.halka(mx, my, 9 * o, 2 * o, beyaz, |_, _| false);
            t.daire(mx, my, 3 * o, beyaz);
        }
        Eylem::Komut("ip") => {
            t.halka(mx, my, 13 * o, 2 * o, beyaz, |_, _| false);
            t.yuvarlak(mx - 6 * o, my - 13 * o, 12 * o, 26 * o, 6 * o, beyaz, beyaz, 255);
            t.yuvarlak(mx - 4 * o, my - 11 * o, 8 * o, 22 * o, 4 * o, zemin, zemin, 255);
            t.dikdortgen(mx - 12 * o, my - o, 24 * o, 2 * o, beyaz);
        }
        Eylem::Onek("ara ") => {
            t.halka(mx - 3 * o, my - 3 * o, 10 * o, 3 * o, beyaz, |_, _| false);
            let k = |dx: isize, dy: isize| ((mx as isize + dx * o as isize) * 16, (my as isize + dy * o as isize) * 16);
            t.cokgen(&[k(5, 2), k(14, 11), k(11, 14), k(2, 5)], beyaz);
        }
        Eylem::Onek(_) => {
            t.yuvarlak(x + 9 * o, y + 6 * o, 22 * o, 28 * o, 3 * o, 0xffffff, 0xf0f5f3, 255);
            for (i, g) in [14usize, 14, 10, 14, 8].iter().enumerate() {
                t.dikdortgen(x + 13 * o, y + (11 + 4 * i) * o, g * o, 2 * o, YESIL_KOYU);
            }
        }
        Eylem::Komut(_) => {
            // çöp kutusu
            t.dikdortgen(x + 16 * o, y + 7 * o, 8 * o, 3 * o, beyaz);
            t.dikdortgen(x + 9 * o, y + 10 * o, 22 * o, 3 * o, beyaz);
            t.yuvarlak(x + 11 * o, y + 15 * o, 18 * o, 18 * o, 3 * o, beyaz, beyaz, 255);
            for i in [15usize, 19, 23] {
                t.dikdortgen(x + i * o, y + 18 * o, 2 * o, 12 * o, zemin);
            }
        }
        Eylem::Yeniden => {
            // sağ üst çeyrek açık (ok oraya gelir)
            t.halka(mx, my, 12 * o, 3 * o, beyaz, |dx, dy| dx > 24 * o as isize && dy < -(24 * o as isize));
            let k = |dx: isize, dy: isize| ((mx as isize + dx * o as isize) * 16, (my as isize + dy * o as isize) * 16);
            t.cokgen(&[k(3, -8), k(13, -8), k(9, 0)], beyaz);
        }
        Eylem::Kapat => {
            // üstte güç çizgisi için boşluk
            t.halka(mx, my + o, 12 * o, 3 * o, beyaz, |dx, dy| dy < 0 && dx.unsigned_abs() < 40 * o);
            t.dikdortgen(mx - o - o / 2, my - 13 * o, 3 * o, 13 * o, beyaz);
        }
    }
}

fn dock_ciz(t: &mut Tuval, d: &Durum) {
    let o = d.o;
    let (Some(ilk), Some(son)) = (d.dugmeler.first(), d.dugmeler.last()) else { return };
    let (x0, y0) = (ilk.x - 8 * o, ilk.y);
    let g = son.x + son.g + 8 * o - x0;
    // köşeler ve saydamlık için önce alttaki duvar kâğıdı
    t.duvar_kagidi(0, d.h - d.dock_h, d.w, d.dock_h);
    t.yuvarlak(x0, y0, g, 72 * o, 20 * o, 0x6f8f83, 0x4a665c, 70);
    for (i, b) in d.dugmeler.iter().enumerate() {
        if d.hover == Some(i) {
            t.yuvarlak(b.x + o, b.y + 2 * o, b.g - 2 * o, 68 * o, 12 * o, 0xffffff, 0xffffff, 40);
        }
        ikon_ciz(t, o, b.x + (b.g - 40 * o) / 2, b.y + 6 * o, b.eylem);
        t.yazi_orta(b.x, b.g, b.y + 49 * o, b.etiket, BEYAZ, o);
        // açık ya da küçültülmüş pencerenin altında nokta
        if let Eylem::Pencere(tur) = b.eylem {
            if d.pencereler.iter().chain(d.kucuk.iter()).any(|p| p.tur == tur) {
                t.daire(b.x + b.g / 2, b.y + 68 * o, 2 * o, YESIL);
            }
        }
    }
}

fn baslik(tur: PTur) -> &'static str {
    match tur {
        PTur::Kabuk => "Kabuk: KonseyOS",
        PTur::Tarayici => "Tarayıcı",
        PTur::Sistem => "Sistem durumu",
        PTur::Yardim => "Yardım: komutlar",
        PTur::Hakkinda => "KonseyOS hakkında",
    }
}

/// Başlıktaki i. trafik ışığının (0 kırmızı: kapat, 1 sarı: küçült, 2: kullanılmıyor) tıklama kutusu.
fn isik_kutu(d: &Durum, p: &Pencere, i: usize) -> (usize, usize, usize, usize) {
    let o = d.o;
    (p.x + 8 * o + i * 20 * o, p.y + d.baslik_h / 2 - 9 * o, 18 * o, 18 * o)
}

fn pencere_ciz(t: &mut Tuval, d: &Durum, p: &Pencere, odakta: bool) {
    let o = d.o;
    let r = 10 * o;
    // gölge opaktır: yığın yeniden çizildikçe koyulaşıp birikmesin
    t.yuvarlak(p.x + 3 * o, p.y + 5 * o, p.g, p.h, r + 2 * o, 0x030a07, 0x030a07, 255);
    let govde = if p.tur == PTur::Kabuk { 0x000000 } else { 0x14221d };
    let kenar = if odakta { 0x5d7d71 } else { 0x2c3f38 };
    t.yuvarlak(p.x, p.y, p.g, p.h, r, kenar, kenar, 255);
    t.yuvarlak(p.x + o, p.y + o, p.g - 2 * o, p.h - 2 * o, r - o, govde, govde, 255);
    let (ust, alt) = if odakta { (0x3a4d46, 0x2a3a34) } else { (0x26332f, 0x212d29) };
    t.yuvarlak(p.x + o, p.y + o, p.g - 2 * o, d.baslik_h + r, r - o, ust, alt, 255);
    t.dikdortgen(p.x + o, p.y + d.baslik_h, p.g - 2 * o, r + o, govde);
    t.dikdortgen(p.x + o, p.y + d.baslik_h - o, p.g - 2 * o, o, 0x0a1310);
    for (i, renk) in [0xff5f57u32, 0xfebc2e, 0x55645e].into_iter().enumerate() {
        let (x, y, s, _) = isik_kutu(d, p, i);
        t.daire(x + s / 2, y + s / 2, 6 * o, if odakta { renk } else { 0x55645e });
    }
    let ty = p.y + (d.baslik_h - 16 * o) / 2;
    t.yazi_orta(p.x, p.g, ty, baslik(p.tur), if odakta { BEYAZ } else { GRI }, o);

    if p.tur == PTur::Kabuk {
        return;
    }
    if p.tur == PTur::Tarayici {
        arac_cubugu_ciz(t, d, p);
        sayfa_ciz(t, d, p);
        return;
    }
    let mut y = p.y + d.baslik_h + 12 * o;
    if p.tur == PTur::Hakkinda {
        let s = 96 * o;
        t.rgba(p.x + (p.g - s) / 2, y, LOGO_256, 256, 256, s, s);
        y += s + 12 * o;
    }
    let sigan = p.g.saturating_sub(28 * o) / Tuval::yazi_genislik("m", o).max(1);
    for (s, renk) in &p.satirlar {
        if y + 18 * o > p.y + p.h {
            break;
        }
        if s.chars().count() > sigan {
            let kisa: String = s.chars().take(sigan).collect();
            t.yazi(p.x + 14 * o, y, &kisa, *renk, o);
        } else {
            t.yazi(p.x + 14 * o, y, s, *renk, o);
        }
        y += 20 * o;
    }
}

// ---------------- tarayıcı penceresi
type Kutu = (usize, usize, usize, usize);

/// Sekme çubuğunun ve araç çubuğunun yüksekliği (ölçeksiz).
const SEKME_Y: usize = 30;
const ARAC_Y: usize = 38;

/// (geri, ileri, yenile, ana sayfa, adres kutusu); resim düğmesi için `resim_kutusu`.
fn arac_kutulari(d: &Durum, p: &Pencere) -> (Kutu, Kutu, Kutu, Kutu, Kutu) {
    let o = d.o;
    let y = p.y + d.baslik_h + (SEKME_Y + 6) * o;
    let s = 26 * o;
    let k = |i: usize| (p.x + 8 * o + i * (s + 4 * o), y, s, s);
    let ax = k(4).0 + 4 * o;
    let adres = (ax, y, (kimlik_kutusu(d, p).0).saturating_sub(ax + 8 * o), s);
    (k(0), k(1), k(2), k(3), adres)
}

/// i. sekmenin kutusu (`n` sekme varken); `n`. kutu "+" düğmesidir.
fn sekme_kutusu(d: &Durum, p: &Pencere, i: usize, n: usize) -> Kutu {
    let o = d.o;
    let g = (p.g.saturating_sub(48 * o) / n.max(1)).min(220 * o);
    let x = p.x + 8 * o + i * g;
    let y = p.y + d.baslik_h + 4 * o;
    if i >= n {
        (x + 4 * o, y + 2 * o, 24 * o, 22 * o)
    } else {
        (x, y, g.saturating_sub(2 * o), (SEKME_Y - 4) * o)
    }
}

/// Ana sayfanın arama kutusu ve kısayol kutucukları.
fn ana_kutular(d: &Durum, p: &Pencere) -> (Kutu, [Kutu; 4]) {
    let o = d.o;
    let (_, y, _, satir) = sayfa_alani(d, p);
    let g = (560 * o).min(p.g.saturating_sub(40 * o));
    let ust = y + (satir * 20 * o) / 5;
    let arama = (p.x + (p.g - g) / 2, ust + 72 * o, g, 36 * o);
    let kg = g.saturating_sub(36 * o) / 4;
    let kutucuk = core::array::from_fn(|i| (arama.0 + i * (kg + 12 * o), arama.1 + 60 * o, kg, 56 * o));
    (arama, kutucuk)
}

fn resim_kutusu(d: &Durum, p: &Pencere) -> Kutu {
    let o = d.o;
    let g = 56 * o;
    (p.x + p.g - g - 8 * o, p.y + d.baslik_h + (SEKME_Y + 6) * o, g, 26 * o)
}

/// "JS" düğmesi: resim düğmesinin solunda.
fn js_kutusu(d: &Durum, p: &Pencere) -> Kutu {
    let o = d.o;
    let r = resim_kutusu(d, p);
    let g = 40 * o;
    (r.0.saturating_sub(g + 8 * o), r.1, g, r.3)
}

/// "Yeni kimlik" düğmesi: JS düğmesinin solunda.
fn kimlik_kutusu(d: &Durum, p: &Pencere) -> Kutu {
    let o = d.o;
    let r = js_kutusu(d, p);
    let g = 108 * o;
    (r.0.saturating_sub(g + 8 * o), r.1, g, r.3)
}

/// Sayfa alanı: (x, y, sütun, satır). Altında bir durum satırı vardır.
fn sayfa_alani(d: &Durum, p: &Pencere) -> (usize, usize, usize, usize) {
    let o = d.o;
    let y = p.y + d.baslik_h + (SEKME_Y + ARAC_Y + 2) * o;
    let cw = Tuval::yazi_genislik("m", o).max(1);
    let sutun = p.g.saturating_sub(28 * o) / cw;
    let satir = (p.y + p.h).saturating_sub(y + 30 * o) / (20 * o);
    (p.x + 14 * o, y, sutun, satir)
}

/// Yazı alanı: sayfa alanının ortalanmış, okunacak genişlikteki sütunu (geniş ekranda satırlar uzamasın).
fn metin_alani(d: &Durum, p: &Pencere) -> (usize, usize, usize, usize) {
    let (x, y, sutun, satir) = sayfa_alani(d, p);
    let dar = sutun.min(EN_GENIS_SATIR);
    (x + (sutun - dar) / 2 * Tuval::yazi_genislik("m", d.o).max(1), y, dar, satir)
}

const EN_GENIS_SATIR: usize = 110;

fn arac_cubugu_ciz(t: &mut Tuval, d: &Durum, p: &Pencere) {
    let o = d.o;
    let (geri, ileri, yenile, ev, adres) = arac_kutulari(d, p);
    let (koyu, soluk) = (0x202124, 0xbdc1c6);
    t.dikdortgen(p.x + o, p.y + d.baslik_h, p.g - 2 * o, SEKME_Y * o, 0xdee1e6);
    t.dikdortgen(p.x + o, p.y + d.baslik_h + SEKME_Y * o, p.g - 2 * o, ARAC_Y * o, 0xffffff);
    t.dikdortgen(p.x + o, p.y + d.baslik_h + (SEKME_Y + ARAC_Y) * o - o, p.g - 2 * o, o, 0xdadce0);
    let geri_var = tarayici::geri_var();
    let b = TARAYICI.lock();
    let cw = Tuval::yazi_genislik("m", o).max(1);
    // sekmeler
    let n = b.sekmeler.len().max(1);
    for i in 0..n {
        let k = sekme_kutusu(d, p, i, n);
        let etkin = i == b.etkin;
        if etkin {
            t.yuvarlak(k.0, k.1, k.2, k.3, 8 * o, 0xffffff, 0xffffff, 255);
            t.dikdortgen(k.0, k.1 + k.3 / 2, k.2, k.3 - k.3 / 2 + o, 0xffffff);
        } else {
            t.dikdortgen(k.0 + k.2, k.1 + 6 * o, o, k.3.saturating_sub(12 * o), 0xa8abb0);
        }
        let ad = if etkin { b.baslik.as_str() } else { b.sekmeler.get(i).map_or("", |s| s.baslik.as_str()) };
        let ad = if ad.is_empty() { "Sayfa" } else { ad };
        let ad: String = ad.chars().take(k.2.saturating_sub(30 * o) / cw).collect();
        t.yazi(k.0 + 8 * o, k.1 + 5 * o, &ad, if etkin { koyu } else { 0x5f6368 }, o);
        t.yazi(k.0 + k.2.saturating_sub(16 * o), k.1 + 5 * o, "x", 0x5f6368, o);
    }
    if n < tarayici::EN_COK_SEKME {
        let k = sekme_kutusu(d, p, n, n);
        t.yazi_orta(k.0, k.2, k.1 + 3 * o, "+", koyu, o);
    }
    // gezinme düğmeleri
    for (k, etiket, renk) in [(geri, "←", if geri_var { koyu } else { soluk }), (ileri, "→", if b.ileri_var() { koyu } else { soluk })] {
        t.yazi_orta(k.0, k.2, k.1 + 5 * o, etiket, renk, o);
    }
    // yenile: açık halka ve ok ucu (yazı tipinde dönen ok yok)
    let (mx, my) = (yenile.0 + yenile.2 / 2, yenile.1 + yenile.3 / 2);
    t.daire(mx, my, 8 * o, koyu);
    t.daire(mx, my, 6 * o, 0xffffff);
    t.dikdortgen(mx + o, my - 9 * o, 9 * o, 8 * o, 0xffffff);
    for i in 0..6 * o {
        t.dikdortgen(mx + 2 * o + i / 2, my - 6 * o + i, 6 * o - i, o, koyu);
    }
    // ana sayfa: ev
    let (mx, my, u) = ((ev.0 + ev.2 / 2) as isize, (ev.1 + ev.3 / 2) as isize, o as isize);
    t.cokgen(&[(mx - 9 * u, my - u), (mx, my - 9 * u), (mx + 9 * u, my - u)], koyu);
    t.dikdortgen((mx - 6 * u) as usize, (my - u) as usize, 12 * o, 9 * o, koyu);
    t.dikdortgen((mx - 2 * u) as usize, (my + 2 * u) as usize, 4 * o, 6 * o, 0xffffff);
    t.yuvarlak(adres.0, adres.1, adres.2, adres.3, 13 * o, 0xf1f3f4, 0xf1f3f4, 255);
    let r = resim_kutusu(d, p);
    let (zemin, renk) = if b.resimler_acik { (0x1a73e8, 0xffffff) } else { (0xf1f3f4, 0x5f6368) };
    t.yuvarlak(r.0, r.1, r.2, r.3, 13 * o, zemin, zemin, 255);
    t.yazi_orta(r.0, r.2, r.1 + 5 * o, "Resim", renk, o);
    let j = js_kutusu(d, p);
    let (zemin, renk) = if b.js_acik { (0x1a73e8, 0xffffff) } else { (0xf1f3f4, 0x5f6368) };
    t.yuvarlak(j.0, j.1, j.2, j.3, 13 * o, zemin, zemin, 255);
    t.yazi_orta(j.0, j.2, j.1 + 5 * o, "JS", renk, o);
    let k = kimlik_kutusu(d, p);
    t.yuvarlak(k.0, k.1, k.2, k.3, 13 * o, 0xf1f3f4, 0xf1f3f4, 255);
    t.yazi_orta(k.0, k.2, k.1 + 5 * o, "Yeni kimlik", koyu, o);
    let cw = Tuval::yazi_genislik("m", o).max(1);
    let sigan = adres.2.saturating_sub(20 * o) / cw;
    let n = b.adres.chars().count();
    // uzun adreste sonu (yazılan yer) görünsün
    let gorunen: String = b.adres.chars().skip(n.saturating_sub(sigan.saturating_sub(1))).collect();
    let tx = adres.0 + 14 * o;
    let ty = adres.1 + 5 * o;
    if b.adres.is_empty() {
        t.yazi(tx, ty, "Arayın ya da adres yazın", 0x80868b, o);
    } else {
        let w = t.yazi(tx, ty, &gorunen, if b.secili { 0x5f6368 } else { 0x202124 }, o);
        if !b.secili {
            t.dikdortgen(tx + w + o, ty, 2 * o, 16 * o, 0x1a73e8);
        }
    }
}

/// Zeminle karışacak yazı rengi yerine siyaha ya da beyaza yakını seçilir.
fn okunur(renk: u32, zemin: u32) -> u32 {
    let z = tarayici::parlaklik(zemin);
    if tarayici::parlaklik(renk).abs_diff(z) >= 50 {
        renk
    } else if z < 128 {
        0xe8eaed
    } else {
        tarayici::YAZI
    }
}

/// Satırın başladığı sütun (ortalanmış satırlar için).
fn satir_girintisi(s: &tarayici::Satir, sutun: usize) -> usize {
    if s.orta {
        sutun.saturating_sub(s.metin.chars().count() * if s.buyuk { 2 } else { 1 }) / 2
    } else {
        0
    }
}

fn sayfa_ciz(t: &mut Tuval, d: &Durum, p: &Pencere) {
    let o = d.o;
    let (x, y, sutun, satir) = sayfa_alani(d, p);
    let cw = Tuval::yazi_genislik("m", o).max(1);
    let mut b = TARAYICI.lock();
    let govde = b.zemin;
    let ust = d.baslik_h + (SEKME_Y + ARAC_Y) * o;
    t.dikdortgen(p.x + o, p.y + ust, p.g - 2 * o, p.h.saturating_sub(ust + 6 * o), govde);
    // videonun altında ilerleme çubuğuna yer kalır
    b.video_alani = (sutun * cw, (satir * 20 * o).min((p.y + p.h).saturating_sub(y + 40 * o)));
    if b.ana_sayfada() {
        ana_sayfa_ciz(t, d, p, &b);
        return;
    }
    if let Some(v) = b.video.as_ref() {
        // video karesi alanın ortasına
        let vx = x + (sutun * cw).saturating_sub(v.g) / 2;
        t.resim(vx, y as isize, v.g, v.y, &v.rgb, 1, y, y + satir * 20 * o, sutun * cw);
        let (cx, cy, cg, ch) = cubuk_kutusu(d, p);
        cubuk_ciz(t, cx, cy, cg, ch, b.video_konum, b.video_sure);
    }
    let (x, _, sutun, _) = metin_alani(d, p);
    for (i, s) in b.satirlar.iter().skip(b.kaydirma).take(satir).enumerate() {
        // büyük başlık iki satır kaplar: son satıra sığmıyorsa çizilmez
        if s.buyuk && i + 1 >= satir {
            continue;
        }
        let ly = y + i * 20 * o;
        let z = if s.buyuk { 2 } else { 1 };
        let x = x + satir_girintisi(s, sutun) * cw;
        let (cw, oz) = (cw * z, o * z);
        let metin: String = s.metin.chars().take(sutun / z).collect();
        let zemin = s.zemin.unwrap_or(govde);
        if s.zemin.is_some() {
            t.dikdortgen(p.x + o, ly.saturating_sub(2 * o), p.g.saturating_sub(2 * o), 20 * o, zemin);
        }
        let baglanti = if tarayici::parlaklik(zemin) < 128 { 0x8ab4f8 } else { 0x1a0dab };
        for &(bas, son, z) in &s.zeminler {
            t.dikdortgen(x + bas * cw, ly.saturating_sub(2 * o), son.min(sutun).saturating_sub(bas) * cw, 20 * o, z);
        }
        let zemin_de = |i: usize| s.zeminler.iter().rev().find(|z| z.0 <= i && i < z.1).map_or(zemin, |z| z.2);
        // renk parçaları ayrı ayrı çizilir
        let harfler: Vec<char> = metin.chars().collect();
        let mut i = 0;
        while i < harfler.len() {
            let ozel = s.renkler.iter().find(|r| r.0 <= i && i < r.1);
            let son = match ozel {
                Some(r) => r.1,
                None => s.renkler.iter().map(|r| r.0).filter(|&b| b > i).min().unwrap_or(harfler.len()),
            }
            .min(s.zeminler.iter().flat_map(|z| [z.0, z.1]).filter(|&b| b > i).min().unwrap_or(harfler.len()))
            .min(harfler.len());
            let parca: String = harfler[i..son].iter().collect();
            let renk = okunur(ozel.map_or(b.yazi_rengi, |r| r.2), zemin_de(i));
            t.yazi(x + i * cw, ly, &parca, renk, oz);
            if s.baslik {
                // kalın görünüm: bir piksel kaydırıp yeniden çiz
                t.yazi(x + i * cw + o, ly, &parca, renk, oz);
            }
            i = son;
        }
        for &(bas, son) in &s.kalinlar {
            let parca: String = harfler.iter().take(son).skip(bas).collect();
            let renk = s.renkler.iter().find(|r| r.0 <= bas && bas < r.1).map_or(b.yazi_rengi, |r| r.2);
            t.yazi(x + bas * cw + o, ly, &parca, okunur(renk, zemin_de(bas)), oz);
        }
        for &(bas, son, kod) in &s.baglar {
            if bas >= sutun / z {
                continue;
            }
            let son = son.min(sutun / z);
            let (px, pg) = (x + bas * cw, (son - bas) * cw);
            let parca: String = metin.chars().skip(bas).take(son - bas).collect();
            if kod >= crate::html::KOD_DUGME {
                t.yuvarlak(px, ly - o, pg, 19 * o, 6 * o, 0xdadce0, 0xdadce0, 255);
                t.yuvarlak(px + o, ly, pg - 2 * o, 17 * o, 5 * o, 0xf1f3f4, 0xf1f3f4, 255);
                t.yazi(px, ly, &parca, 0x202124, o);
            } else if kod >= crate::html::KOD_KUTU {
                let n = kod - crate::html::KOD_KUTU;
                let odakta = b.odak == Some(n);
                let kenar = if odakta { 0x1a73e8 } else { 0x9aa0a6 };
                t.yuvarlak(px, ly - 2 * o, pg, 20 * o, 6 * o, kenar, kenar, 255);
                t.yuvarlak(px + o, ly - o, pg - 2 * o, 18 * o, 5 * o, 0xffffff, 0xffffff, 255);
                let Some(k) = b.kontroller.get(n) else { continue };
                let deger = k.alan.and_then(|a| b.degerler.get(k.form).and_then(|d| d.get(a))).map(String::as_str).unwrap_or("");
                let sigan = (son - bas).saturating_sub(2);
                let uzun = deger.chars().count();
                let gorunen: String = deger.chars().skip(uzun.saturating_sub(sigan)).map(|c| if k.gizli { '*' } else { c }).collect();
                let w = t.yazi(px + cw, ly, &gorunen, 0x202124, o);
                if odakta {
                    t.dikdortgen(px + cw + w + o, ly, 2 * o, 16 * o, 0x1a73e8);
                }
            } else {
                let zemin = zemin_de(bas);
                let varsayilan = if tarayici::parlaklik(zemin) < 128 { 0x8ab4f8 } else { 0x1a0dab };
                let baglanti = s.renkler.iter().find(|r| r.0 <= bas && bas < r.1).map_or(varsayilan, |r| okunur(r.2, zemin));
                t.dikdortgen(px, ly, pg, 17 * oz, zemin);
                t.yazi(px, ly, &parca, baglanti, oz);
                if s.baslik {
                    t.yazi(px + o, ly, &parca, baglanti, oz);
                }
                t.dikdortgen(px, ly + 16 * oz, pg, o, baglanti);
            }
        }
    }
    // resimler: görünen alanın üstünden başlayanlar da kırpılarak çizilir
    let geri_say = crate::tarayici::RESIM_SATIRI - 1;
    let ilk = b.kaydirma.saturating_sub(geri_say);
    for i in ilk..(b.kaydirma + satir).min(b.satirlar.len()) {
        let Some(r) = b.satirlar[i].resim.and_then(|n| b.resimler.get(n)) else { continue };
        let ry = y as isize + (i as isize - b.kaydirma as isize) * 20 * o as isize;
        match &r.veri {
            Some(v) => t.resim(x, ry, v.g, v.y, &v.rgb, o, y, y + satir * 20 * o, sutun * cw),
            None if ry >= y as isize => {
                let ne = if r.basarisiz { "gösterilemedi" } else { "yükleniyor..." };
                let yazi: String = format!("[resim {}] {}", ne, r.alt).chars().take(sutun).collect();
                t.yazi(x, ry as usize, &yazi, 0x80868b, o);
            }
            None => {}
        }
    }
    // durum satırı ve konum
    let dy = p.y + p.h - 24 * o;
    let konum = if b.satirlar.len() > satir {
        format!("{}-{}/{}", b.kaydirma + 1, (b.kaydirma + satir).min(b.satirlar.len()), b.satirlar.len())
    } else {
        String::new()
    };
    let kw = Tuval::yazi_genislik(&konum, o);
    t.yazi((p.x + p.g).saturating_sub(kw + 14 * o), dy, &konum, 0x80868b, o);
    let sigan = p.g.saturating_sub(kw + 44 * o) / cw;
    let durum: String = durum_metni(&b).chars().take(sigan).collect();
    t.yazi(x, dy, &durum, if b.yukleniyor { 0xb06000 } else { 0x80868b }, o);
}

fn tarayici_odakta(d: &Durum) -> bool {
    d.ust == Ust::Yok && d.pencereler.last().map(|p| p.tur == PTur::Tarayici).unwrap_or(false)
}

/// Durum satırı; video sayfasında ses düzeyi de yazılır.
fn durum_metni(b: &tarayici::Tarayici) -> String {
    if b.video.is_some() && crate::ses::var() {
        format!("{}   Ses %{} (↑↓, M)   ←→ sar   F tam ekran", b.durum, crate::ses::duzey())
    } else {
        b.durum.clone()
    }
}

/// Ana sayfa: büyük ad, arama kutusu (adres kutusuyla aynı metin) ve kısayollar.
fn ana_sayfa_ciz(t: &mut Tuval, d: &Durum, p: &Pencere, b: &tarayici::Tarayici) {
    let o = d.o;
    let (arama, kutucuk) = ana_kutular(d, p);
    let cw = Tuval::yazi_genislik("m", o).max(1);
    t.yazi_orta(p.x, p.g, arama.1.saturating_sub(64 * o), "KonseyOS", 0x139164, 3 * o);
    t.yuvarlak(arama.0, arama.1, arama.2, arama.3, 18 * o, 0xdadce0, 0xdadce0, 255);
    t.yuvarlak(arama.0 + o, arama.1 + o, arama.2 - 2 * o, arama.3 - 2 * o, 17 * o, 0xffffff, 0xffffff, 255);
    let (tx, ty) = (arama.0 + 18 * o, arama.1 + 10 * o);
    if b.adres.is_empty() {
        t.yazi(tx, ty, "Tor üzerinden arayın ya da adres yazın", 0x80868b, o);
    } else {
        let sigan = arama.2.saturating_sub(40 * o) / cw;
        let n = b.adres.chars().count();
        let gorunen: String = b.adres.chars().skip(n.saturating_sub(sigan)).collect();
        let w = t.yazi(tx, ty, &gorunen, 0x202124, o);
        t.dikdortgen(tx + w + o, ty, 2 * o, 16 * o, 0x1a73e8);
    }
    for (k, (ad, _)) in kutucuk.iter().zip(tarayici::KISAYOLLAR) {
        t.yuvarlak(k.0, k.1, k.2, k.3, 10 * o, 0xf1f3f4, 0xf1f3f4, 255);
        let ad: String = ad.chars().take(k.2 / cw).collect();
        t.yazi_orta(k.0, k.2, k.1 + 20 * o, &ad, 0x202124, o);
    }
    t.yazi_orta(p.x, p.g, kutucuk[0].1 + 80 * o, "Önce alttaki Bağlan simgesiyle Tor'a bağlanın. JavaScript kapalı (JS düğmesiyle açılır).", 0x80868b, o);
    let dy = p.y + p.h - 24 * o;
    let durum: String = durum_metni(b).chars().take(p.g.saturating_sub(44 * o) / cw).collect();
    t.yazi_orta(p.x, p.g, dy, &durum, 0x80868b, o);
}

/// Video sayfasındaki ilerleme çubuğu (tıklanabilir).
fn cubuk_kutusu(d: &Durum, p: &Pencere) -> Kutu {
    let o = d.o;
    let (x, _, sutun, _) = sayfa_alani(d, p);
    (x, (p.y + p.h).saturating_sub(36 * o), sutun * Tuval::yazi_genislik("m", o), 8 * o)
}

fn cubuk_ciz(t: &mut Tuval, x: usize, y: usize, g: usize, h: usize, konum: u64, sure: u64) {
    t.dikdortgen(x, y, g, h, 0xdadce0);
    if sure > 0 {
        t.dikdortgen(x, y, (g as u64 * konum.min(sure) / sure) as usize, h, YESIL);
    }
}

/// Tam ekranda kare (siyah zeminde ortada), altta ilerleme çizgisi; duraklatılmışken durum yazısı.
fn tam_ekran_ciz(d: &mut Durum) {
    let o = d.o;
    let (w, h) = (d.w, d.h);
    let (sayfa, kare) = {
        let b = TARAYICI.lock();
        (b.sayfa_no(), b.video.as_ref().map(|v| (v.g, v.y)))
    };
    let temizle = d.son_video != Some((sayfa, kare));
    d.son_video = Some((sayfa, kare));
    ekran_islem(|e| {
        e.cizim(|t, _| {
            let b = TARAYICI.lock();
            let Some(v) = b.video.as_ref() else { return };
            if temizle {
                t.dikdortgen(0, 0, w, h, 0);
            }
            let (vx, vy) = (w.saturating_sub(v.g) / 2, h.saturating_sub(v.y) / 2);
            t.resim(vx, vy as isize, v.g, v.y, &v.rgb, 1, 0, h, w);
            if b.video_duraklat {
                let durum = durum_metni(&b);
                t.dikdortgen(0, h.saturating_sub(30 * o), w, 24 * o, 0x14221d);
                t.yazi(14 * o, h.saturating_sub(26 * o), &durum, BEYAZ, o);
            }
            cubuk_ciz(t, 0, h.saturating_sub(6 * o), w, 6 * o, b.video_konum, b.video_sure);
        })
    });
}

/// Tam ekran video: `true` dönerse masaüstünün geri kalanı bu turda işlenmez.
fn tam_ekran_isle(d: &mut Durum) -> bool {
    let istenen = tarayici_odakta(d) && {
        let b = TARAYICI.lock();
        b.video_tam && b.video.is_some()
    };
    if !istenen {
        if d.tam_ekran {
            d.tam_ekran = false;
            d.son_video = None;
            let duraklatilmis = {
                let mut b = TARAYICI.lock();
                b.video_tam = false;
                b.surum += 1;
                b.video_duraklat
            };
            tum_ciz(d);
            // duraklatılmışken kare yeni boyutta yeniden çözülür
            if duraklatilmis {
                tarayici::video_sar(0);
            }
        }
        return false;
    }
    if !d.tam_ekran {
        d.tam_ekran = true;
        d.son_video = None;
        d.son_tarayici = 0;
        d.surukle = None;
        let duraklatilmis = {
            let mut b = TARAYICI.lock();
            b.video_alani = (d.w, d.h);
            b.surum += 1;
            b.video_duraklat
        };
        if duraklatilmis {
            tarayici::video_sar(0);
        }
        let tum = [(0, 0, d.w, d.h)];
        ekran_islem(|e| e.ortu_ayarla(&tum));
    }
    tarayici::gorunur_ayarla(true);

    while let Some(t) = kesme::tus_modal_oku() {
        match t {
            Tus::Esc | Tus::Harf('f' | 'F') => TARAYICI.lock().video_tam = false,
            Tus::Harf(' ') => {
                tarayici::video_dugme();
            }
            Tus::Harf('m' | 'M') => {
                crate::ses::sustur_ac();
                tarayici::video_yeniden_ciz();
            }
            Tus::Sol => tarayici::video_sar(-5_000),
            Tus::Sag => tarayici::video_sar(5_000),
            Tus::Basa => tarayici::video_sar(i64::MIN / 2),
            Tus::Yukari => tarayici_kaydir(d, -1),
            Tus::Asagi => tarayici_kaydir(d, 1),
            _ => {}
        }
    }
    let hiz = if d.w >= 1900 { 2 } else { 1 };
    let mut hareket = false;
    while let Some(ev) = fare::olay_oku() {
        d.fx = (d.fx + ev.dx * hiz).clamp(0, d.w as i32 - 1);
        d.fy = (d.fy + ev.dy * hiz).clamp(0, d.h as i32 - 1);
        hareket |= ev.dx != 0 || ev.dy != 0;
        if ev.tekerlek != 0 {
            tarayici_kaydir(d, ev.tekerlek as isize * 3);
        }
        let sol = ev.dugme & 1 != 0;
        if sol && !d.sol {
            if d.fy as usize + 24 * d.o >= d.h {
                tarayici::video_oran(d.fx as u64 * 1000 / d.w as u64);
            } else {
                tarayici::video_dugme();
            }
        }
        d.sol = sol;
    }
    if hareket {
        let (x, y) = (d.fx as usize, d.fy as usize);
        ekran_islem(|e| e.fare_tasi(x, y));
    }
    let surum = TARAYICI.lock().surum;
    if surum != d.son_tarayici {
        d.son_tarayici = surum;
        tam_ekran_ciz(d);
    }
    true
}

/// Video oynarken: yalnızca yeni kare ve durum satırı.
fn video_ciz(d: &Durum) {
    let Some(p) = d.pencereler.last() else { return };
    let o = d.o;
    let (x, y, sutun, satir) = sayfa_alani(d, p);
    let cw = Tuval::yazi_genislik("m", o).max(1);
    ekran_islem(|e| {
        e.cizim(|t, _| {
            let b = TARAYICI.lock();
            let Some(v) = b.video.as_ref() else { return };
            t.resim(x + (sutun * cw).saturating_sub(v.g) / 2, y as isize, v.g, v.y, &v.rgb, 1, y, y + satir * 20 * o, sutun * cw);
            let dy = p.y + p.h - 24 * o;
            t.dikdortgen(x, dy, p.g.saturating_sub(28 * o), 16 * o, b.zemin);
            let durum: String = durum_metni(&b).chars().take(p.g.saturating_sub(44 * o) / cw).collect();
            t.yazi(x, dy, &durum, 0x80868b, o);
            let (cx, cy, cg, ch) = cubuk_kutusu(d, p);
            cubuk_ciz(t, cx, cy, cg, ch, b.video_konum, b.video_sure);
        })
    });
}

/// Odaktaki tarayıcı penceresinin yalnızca araç çubuğunu ya da sayfasını yeniden çizer (en üstte olduğu için güvenli).
fn tarayici_yenile(d: &Durum, arac: bool, sayfa: bool) {
    let Some(p) = d.pencereler.last() else { return };
    ekran_islem(|e| {
        e.cizim(|t, _| {
            if arac {
                arac_cubugu_ciz(t, d, p);
            }
            if sayfa {
                sayfa_ciz(t, d, p);
            }
        })
    });
}

fn tarayici_kaydir(d: &Durum, delta: isize) {
    // video sayfasında yukarı/aşağı (ve fare tekerleği) ses düzeyini değiştirir
    if TARAYICI.lock().video.is_some() {
        crate::ses::duzey_degistir(if delta < 0 { 10 } else { -10 });
        tarayici::video_yeniden_ciz();
        return;
    }
    let Some(p) = d.pencereler.last() else { return };
    let satir = sayfa_alani(d, p).3;
    let degisti = {
        let mut b = TARAYICI.lock();
        let en_cok = b.satirlar.len().saturating_sub(satir) as isize;
        let yeni = (b.kaydirma as isize + delta).clamp(0, en_cok) as usize;
        let degisti = yeni != b.kaydirma;
        b.kaydirma = yeni;
        degisti
    };
    if degisti {
        tarayici_yenile(d, false, true);
    }
}

fn tarayici_tus(d: &Durum, tus: Tus) {
    let sayfa = d.pencereler.last().map(|p| sayfa_alani(d, p).3 as isize - 1).unwrap_or(10);
    match tus {
        Tus::Enter => tarayici::git(),
        Tus::Asagi => tarayici_kaydir(d, 1),
        Tus::Yukari => tarayici_kaydir(d, -1),
        Tus::SayfaAsagi => tarayici_kaydir(d, sayfa),
        Tus::SayfaYukari => tarayici_kaydir(d, -sayfa),
        Tus::Basa => tarayici_kaydir(d, -1_000_000),
        Tus::Sona => tarayici_kaydir(d, 1_000_000),
        Tus::Harf(_) | Tus::Geri | Tus::Esc | Tus::Sol | Tus::Sag => {
            // video sayfasında boşluk: durdur/sürdür (adres kutusuna yazılmaya başlanmadıysa)
            if { let b = TARAYICI.lock(); b.video.is_some() && b.video_kisayol && b.odak.is_none() } {
                match tus {
                    Tus::Harf('m' | 'M') => {
                        crate::ses::sustur_ac();
                        tarayici::video_yeniden_ciz();
                    }
                    Tus::Harf('f' | 'F') => {
                        TARAYICI.lock().video_tam = true;
                    }
                    Tus::Harf(' ') => {
                        tarayici::video_dugme();
                    }
                    Tus::Sol => tarayici::video_sar(-5_000),
                    Tus::Sag => tarayici::video_sar(5_000),
                    _ => {}
                }
                if matches!(tus, Tus::Harf('m' | 'M' | 'f' | 'F' | ' ') | Tus::Sol | Tus::Sag) {
                    return;
                }
            }
            let kutuda = {
                let mut g = TARAYICI.lock();
                let b = &mut *g;
                match b.odak.and_then(|n| b.kontroller.get(n)).and_then(|k| k.alan.and_then(|a| b.degerler.get_mut(k.form)?.get_mut(a))) {
                    Some(v) => {
                        match tus {
                            Tus::Harf(c) if !c.is_control() && v.len() < 2000 => v.push(c),
                            Tus::Geri => {
                                v.pop();
                            }
                            Tus::Esc => b.odak = None,
                            _ => {}
                        }
                        true
                    }
                    None => false,
                }
            };
            if kutuda {
                tarayici_yenile(d, false, true);
                return;
            }
            {
                let mut b = TARAYICI.lock();
                match tus {
                    Tus::Harf(c) if !c.is_control() => {
                        if b.secili {
                            b.adres.clear();
                        }
                        b.secili = false;
                        if b.adres.len() < 2000 {
                            b.adres.push(c);
                        }
                    }
                    Tus::Geri => {
                        if b.secili {
                            b.adres.clear();
                        }
                        b.secili = false;
                        b.adres.pop();
                    }
                    Tus::Esc => b.secili = true,
                    _ => b.secili = false, // ok tuşu: seçimi kaldır, adresin sonundan düzenle
                }
            }
            let ana = TARAYICI.lock().ana_sayfada();
            tarayici_yenile(d, true, ana);
        }
        _ => {}
    }
}

/// Tarayıcı penceresinin içine tıklama.
fn tarayici_tikla(d: &Durum) {
    let Some(p) = d.pencereler.last() else { return };
    let (geri, ileri, yenile, ev, adres) = arac_kutulari(d, p);
    let ic = |k: Kutu| icinde(d.fx, d.fy, k.0, k.1, k.2, k.3);
    // sekme çubuğu
    let n = TARAYICI.lock().sekmeler.len();
    for i in 0..=n {
        let k = sekme_kutusu(d, p, i, n);
        if ic(k) {
            if i == n {
                tarayici::sekme_ac();
            } else if d.fx as usize >= k.0 + k.2.saturating_sub(24 * d.o) {
                tarayici::sekme_kapat(i);
            } else {
                tarayici::sekme_sec(i);
            }
            tarayici_yenile(d, true, true);
            return;
        }
    }
    let ana = TARAYICI.lock().ana_sayfada();
    if ana {
        let (arama, kutucuk) = ana_kutular(d, p);
        if ic(arama) {
            return;
        }
        if let Some(i) = kutucuk.iter().position(|&k| ic(k)) {
            tarayici::kisayol_ac(i);
            return;
        }
    }
    if ic(geri) {
        tarayici::geri();
    } else if ic(ileri) {
        tarayici::ileri();
    } else if ic(ev) {
        tarayici::ana_sayfa();
    } else if ic(yenile) {
        tarayici::yenile();
    } else if ic(kimlik_kutusu(d, p)) {
        tarayici::yeni_kimlik();
        tarayici_yenile(d, true, true);
    } else if ic(js_kutusu(d, p)) {
        tarayici::js_ac_kapat();
        tarayici_yenile(d, true, true);
    } else if ic(resim_kutusu(d, p)) {
        tarayici::resim_ac_kapat();
        tarayici_yenile(d, true, true);
    } else if ic(adres) {
        {
            let mut b = TARAYICI.lock();
            b.secili = true;
            b.odak = None;
            b.video_kisayol = false;
        }
        tarayici_yenile(d, true, true);
    } else {
        let o = d.o;
        let (x, y, sutun, satir) = sayfa_alani(d, p);
        let (cx, cy, cg, ch) = cubuk_kutusu(d, p);
        if TARAYICI.lock().video.is_some() && icinde(d.fx, d.fy, cx, cy.saturating_sub(4 * o), cg, ch + 8 * o) {
            TARAYICI.lock().video_kisayol = true;
            tarayici::video_oran((d.fx as usize - cx) as u64 * 1000 / cg.max(1) as u64);
            return;
        }
        if !icinde(d.fx, d.fy, x, y, sutun * Tuval::yazi_genislik("m", o), satir * 20 * o) {
            return;
        }
        if tarayici::video_dugme() {
            TARAYICI.lock().video_kisayol = true;
            return;
        }
        let (x, _, sutun, _) = metin_alani(d, p);
        if !icinde(d.fx, d.fy, x, y, sutun * Tuval::yazi_genislik("m", o), satir * 20 * o) {
            TARAYICI.lock().odak = None;
            tarayici_yenile(d, false, true);
            return;
        }
        let sira = (d.fy as usize - y) / (20 * o);
        let bag = {
            let b = TARAYICI.lock();
            let tik = b.kaydirma + sira;
            // büyük başlığın alt yarısı da başlığa aittir
            let ust = if tik > 0 && b.satirlar.get(tik - 1).is_some_and(|s| s.buyuk) { tik - 1 } else { tik };
            let yazidan = b.satirlar.get(ust).and_then(|s| {
                let cw = Tuval::yazi_genislik("m", o).max(1);
                let z = if s.buyuk { 2 } else { 1 };
                let kolon = (d.fx as usize - x).checked_sub(satir_girintisi(s, sutun) * cw)? / (cw * z);
                s.baglar.iter().find(|&&(bas, son, _)| kolon >= bas && kolon < son).map(|&(_, _, n)| n)
            });
            // bağlantılı resme tıklama
            yazidan.or_else(|| {
                let ilk = tik.saturating_sub(crate::tarayici::RESIM_SATIRI - 1);
                (ilk..=tik).rev().filter_map(|i| Some((i, b.satirlar.get(i)?.resim?))).next().and_then(|(i, n)| {
                    let r = b.resimler.get(n)?;
                    let v = r.veri.as_ref()?;
                    ((d.fx as usize - x) < v.g * o && (tik - i) * 20 < v.y).then_some(r.bag).flatten()
                })
            })
        };
        match bag {
            Some(n) if n >= crate::html::KOD_DUGME => {
                let form = TARAYICI.lock().kontroller.get(n - crate::html::KOD_DUGME).map(|k| k.form);
                if let Some(f) = form {
                    tarayici::form_gonder(f);
                }
            }
            Some(n) if n >= crate::html::KOD_KUTU => {
                TARAYICI.lock().odak = Some(n - crate::html::KOD_KUTU);
                tarayici_yenile(d, false, true);
            }
            Some(n) => tarayici::baglanti_ac(n),
            None => {
                TARAYICI.lock().odak = None;
                tarayici_yenile(d, false, true);
            }
        }
    }
}

fn ust_ciz(t: &mut Tuval, d: &Durum) {
    if d.ust == Ust::Yok {
        return;
    }
    let o = d.o;
    let (bx, by, bg, bh) = ust_kutu(d);
    t.yuvarlak(bx + 4 * o, by + 6 * o, bg, bh, 16 * o, 0x010403, 0x010403, 255);
    t.yuvarlak(bx, by, bg, bh, 14 * o, 0x5d7d71, 0x5d7d71, 255);
    t.yuvarlak(bx + o, by + o, bg - 2 * o, bh - 2 * o, 13 * o, 0x24342e, 0x182620, 255);
    let baslik = if d.ust == Ust::KapatOnay { "Kapat" } else { "Yeniden başlat" };
    t.yazi(bx + 14 * o, by + 7 * o, baslik, BEYAZ, o);
    let mut y = by + 44 * o;
    for (s, r) in &d.ust_satirlar {
        t.yazi(bx + 16 * o, y, s, *r, o);
        y += 22 * o;
    }
    for b in &d.ust_dugmeler {
        let (ust, alt) = if b.eylem == UstEylem::Evet { (0xe5604f, 0xb83a2c) } else { (0x4a5f57, 0x35463f) };
        t.yuvarlak(b.x, b.y, b.g, b.h, 9 * o, ust, alt, 255);
        let renk = 0xffffff;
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
    let r = 10 * d.o;
    let mut v = Vec::new();
    for p in &d.pencereler[k + 1..] {
        // yuvarlak köşelerin dışında kalan pikselleri kabuk boyamaya devam eder
        v.push((p.x + r, p.y, p.g - 2 * r, p.h));
        v.push((p.x, p.y + r, p.g, p.h - 2 * r));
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
        e.basla();
        if let Some((x, y, g, h)) = acilan {
            let golge = 8 * d.o;
            e.cizim(|t, _| t.duvar_kagidi(x, y, g + golge, h + golge));
        }
        yigin_ciz(d, e);
        e.cizim(|t, _| {
            panel_ciz(t, d);
            dock_ciz(t, d);
        });
        e.bitir();
    });
}

/// Tüm masaüstünü sıfırdan çizer: duvar kâğıdı, panel, dock, pencereler.
fn tum_ciz(d: &Durum) {
    ekran_islem(|e| {
        e.basla();
        e.cizim(|t, _| {
            t.duvar_kagidi(0, 0, d.w, d.h);
            panel_ciz(t, d);
            dock_ciz(t, d);
        });
        yigin_ciz(d, e);
        e.bitir();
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
        PTur::Kabuk | PTur::Tarayici => Vec::new(),
    };
    if tur == PTur::Tarayici {
        let g = (d.w * 82 / 100).max(d.w.min(640 * o)).min(d.w.saturating_sub(16 * o));
        let h = d.h.saturating_sub(d.panel_h + d.dock_h + 14 * o);
        let p = Pencere { tur, x: (d.w - g) / 2, y: d.panel_h + 6 * o, g, h, satirlar };
        tarayici::hazirla(metin_alani(d, &p).2);
        return p;
    }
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
    if let Some(i) = d.kucuk.iter().position(|p| p.tur == tur) {
        let p = d.kucuk.remove(i);
        d.pencereler.push(p);
        yenile(d, None);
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
    pencere_kaldir(d, i, false);
}

/// Pencereyi yığından çıkarır; `kucult` ise içeriği ve yeri saklanır.
fn pencere_kaldir(d: &mut Durum, i: usize, kucult: bool) {
    let p = d.pencereler.remove(i);
    d.surukle = None;
    let alan = (p.x, p.y, p.g, p.h);
    if p.tur == PTur::Kabuk {
        d.kabuk_yeri = alan;
    }
    if kucult {
        d.kucuk.push(p);
    }
    yenile(d, Some(alan));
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
    v.push(("Araştırma sürümü: denetlenmedi, donanımda yalnızca E751 denendi.".to_string(), SARI));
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
    let panel_h = 26 * o;
    let dock_h = 82 * o;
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
        son_tarayici: 0,
        son_video: None,
        tam_ekran: false,
        baslik_h,
        pad,
        dugmeler: Vec::new(),
        kucuk: Vec::new(),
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
    if tam_ekran_isle(d) {
        return;
    }

    // ---- klavye: onay penceresi açıkken ya da odak kabukta değilken tuşlar buraya gelir
    while MODAL.load(Ordering::SeqCst) {
        let Some(t) = kesme::tus_modal_oku() else { break };
        if tarayici_odakta(d) {
            tarayici_tus(d, t);
            continue;
        }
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
        #[cfg(feature = "rapor")]
        {
            if ev.dx != 0 || ev.dy != 0 {
                crate::rapor::FARE_SAYISI.fetch_add(1, Ordering::Relaxed);
            }
            if ev.dugme != 0 {
                crate::rapor::DUGME_SAYISI.fetch_add(1, Ordering::Relaxed);
            }
        }
        d.fx = (d.fx + ev.dx * hiz).clamp(0, d.w as i32 - 1);
        d.fy = (d.fy + ev.dy * hiz).clamp(0, d.h as i32 - 1);
        hareket |= ev.dx != 0 || ev.dy != 0;
        if ev.tekerlek != 0 && d.ust == Ust::Yok && d.pencereler.last().map(|p| p.tur == PTur::Kabuk).unwrap_or(false) {
            ekran_islem(|e| e.kaydir(-ev.tekerlek as isize * 3));
        } else if ev.tekerlek != 0 && tarayici_odakta(d) {
            tarayici_kaydir(d, ev.tekerlek as isize * 3);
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
            let e = d.dugmeler[h].eylem;
            eylem_calistir(d, e);
        } else if let Some(i) = d.pencereler.iter().rposition(|p| icinde(d.fx, d.fy, p.x, p.y, p.g, p.h)) {
            let p = &d.pencereler[i];
            let isik = (0..2).find(|&n| {
                let (x, y, g, h) = isik_kutu(d, p, n);
                icinde(d.fx, d.fy, x, y, g, h)
            });
            if let Some(n) = isik {
                pencere_kaldir(d, i, n == 1);
            } else {
                let tutma = icinde(d.fx, d.fy, p.x, p.y, p.g, d.baslik_h).then(|| (d.fx - p.x as i32, d.fy - p.y as i32));
                one_getir(d, i);
                d.surukle = tutma;
                if tutma.is_none() && tarayici_odakta(d) {
                    tarayici_tikla(d);
                }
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

    // ---- tarayıcıda yeni içerik ya da durum
    tarayici::gorunur_ayarla(tarayici_odakta(d) && d.surukle.is_none());
    let surum = TARAYICI.lock().surum;
    if surum != d.son_tarayici && d.surukle.is_none() && d.ust == Ust::Yok {
        d.son_tarayici = surum;
        if tarayici_odakta(d) {
            let (sayfa, kare) = {
                let b = TARAYICI.lock();
                (b.sayfa_no(), b.video.as_ref().map(|v| (v.g, v.y)))
            };
            // aynı video sayfasında aynı boyutta yeni kare: yalnızca kare ve durum satırı çizilir
            if kare.is_some_and(|(g, _)| g > 0) && d.son_video == Some((sayfa, kare)) {
                video_ciz(d);
            } else {
                tarayici_yenile(d, true, true);
            }
            d.son_video = Some((sayfa, kare));
        } else if d.pencereler.iter().any(|p| p.tur == PTur::Tarayici) {
            yenile(d, None);
        }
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
