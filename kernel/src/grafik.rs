//! Çizim katmanı: çerçeve tamponuna piksel/dikdörtgen/bit eşlem/yazı çizer. Gömülü varlıklar: kullanıcının KonseyOS logosu
//! (SVG'den `varlik_uret.sh` ile üretilir) ve duvar kâğıdı. Çerçeve belleğini OKUMAMAYA çalışır (gerçek donanımda yavaştır);
//! tek istisna yarı saydam logonun alttaki pikselle karıştırılması ve fare imlecinin altını saklamasıdır (küçük alanlar).
use bootloader_api::info::{FrameBufferInfo, PixelFormat};
use alloc::vec::Vec;
use noto_sans_mono_bitmap::{get_raster, get_raster_width, FontWeight, RasterHeight};

pub static LOGO_256: &[u8] = include_bytes!("../varlik/logo_256.rgba");
pub static LOGO_64: &[u8] = include_bytes!("../varlik/logo_64.rgba");
pub static LOGO_24: &[u8] = include_bytes!("../varlik/logo_24.rgba");
pub static DUVAR: &[u8] = include_bytes!("../varlik/duvar_1280x720.rgb");
pub const DUVAR_G: usize = 1280;
pub const DUVAR_Y: usize = 720;

/// Noto Sans Mono'dan üretilen ek harfler (Yunan, Kiril, Vietnamca, noktalama): `ek_yazi_uret.py`.
static EK_YAZI: &[u8] = include_bytes!("../varlik/ek_yazi.bin");

/// 7x16 gri harf bit eşlemi.
pub type Harf = [[u8; 7]; 16];

fn ek_harf(c: char) -> Option<Harf> {
    let u32_oku = |i: usize| EK_YAZI.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let n = u32_oku(0)? as usize;
    let (mut a, mut b) = (0usize, n);
    while a < b {
        let o = (a + b) / 2;
        let kod = u32_oku(4 + 4 * o)?;
        if kod == c as u32 {
            let v = EK_YAZI.get(4 + 4 * n + 112 * o..4 + 4 * n + 112 * (o + 1))?;
            let mut h = [[0u8; 7]; 16];
            for (satir, parca) in h.iter_mut().zip(v.chunks_exact(7)) {
                satir.copy_from_slice(parca);
            }
            return Some(h);
        }
        if kod < c as u32 {
            a = o + 1;
        } else {
            b = o;
        }
    }
    None
}

/// Harfin bit eşlemi: ana yazı tipi, yoksa ek harfler, yoksa yakın karşılığı ya da "?".
pub fn harf(c: char) -> Option<Harf> {
    let ana = |c: char| {
        get_raster(c, FontWeight::Regular, RasterHeight::Size16).map(|r| {
            let mut h = [[0u8; 7]; 16];
            for (hedef, kaynak) in h.iter_mut().zip(r.rows().enumerate().map(|(_, s)| s)) {
                for (x, v) in hedef.iter_mut().zip(kaynak.iter()) {
                    *x = *v;
                }
            }
            h
        })
    };
    ana(c).or_else(|| ek_harf(c)).or_else(|| {
        ana(match c {
            '\u{00A0}' | '\u{2000}'..='\u{200A}' => ' ',
            _ => '?',
        })
    })
}

/// KonseyOS yeşil paleti.
pub const YESIL: u32 = 0x2fd99a;
pub const YESIL_KOYU: u32 = 0x139164;
pub const YESIL_SOLUK: u32 = 0x1d9e75;
pub const ARKA: u32 = 0x07130f;
pub const PANEL: u32 = 0x0b1f18;
pub const PANEL_UST: u32 = 0x10372a;
pub const BEYAZ: u32 = 0xe8f5ef;
pub const GRI: u32 = 0x7fa595;
pub const SARI: u32 = 0xf0c14b;
pub const KIRMIZI: u32 = 0xe5604f;

/// Değişen alanın sınır kutusu (x0, y0, x1, y1; x1/y1 hariç). Boşsa x0 >= x1.
#[derive(Clone, Copy)]
pub struct Kirli {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

impl Kirli {
    pub const BOS: Kirli = Kirli { x0: usize::MAX, y0: usize::MAX, x1: 0, y1: 0 };
    #[inline]
    pub fn ekle(&mut self, x: usize, y: usize, g: usize, h: usize) {
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x + g);
        self.y1 = self.y1.max(y + h);
    }
}

pub struct Tuval<'a> {
    /// Çizim hedefi: çift tampon açıksa RAM'deki arka tampon, değilse doğrudan çerçeve belleği.
    pub tampon: &'a mut [u8],
    pub bilgi: FrameBufferInfo,
    pub kirli: &'a mut Kirli,
}

#[inline]
pub fn rgb(c: u32) -> (u8, u8, u8) {
    ((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub fn karistir(a: u32, b: u32, t: u32) -> u32 {
    // t: 0..=255 (0 -> a, 255 -> b)
    let (ar, ag, ab) = rgb(a);
    let (br, bg, bb) = rgb(b);
    let m = |x: u8, y: u8| ((x as u32 * (255 - t) + y as u32 * t) / 255) as u32;
    m(ar, br) << 16 | m(ag, bg) << 8 | m(ab, bb)
}

impl<'a> Tuval<'a> {
    pub fn genislik(&self) -> usize {
        self.bilgi.width
    }
    pub fn yukseklik(&self) -> usize {
        self.bilgi.height
    }

    #[inline]
    fn piksel_bayt(&self, c: u32) -> [u8; 4] {
        let (r, g, b) = rgb(c);
        match self.bilgi.pixel_format {
            PixelFormat::Rgb => [r, g, b, 0],
            PixelFormat::Bgr => [b, g, r, 0],
            PixelFormat::U8 => [g, 0, 0, 0],
            _ => [g, g, g, 0],
        }
    }

    pub fn nokta(&mut self, x: usize, y: usize, c: u32) {
        if x >= self.bilgi.width || y >= self.bilgi.height {
            return;
        }
        let bpp = self.bilgi.bytes_per_pixel.min(4);
        let v = self.piksel_bayt(c);
        let o = (y * self.bilgi.stride + x) * bpp;
        if o + bpp <= self.tampon.len() {
            self.tampon[o..o + bpp].copy_from_slice(&v[..bpp]);
            self.kirli.ekle(x, y, 1, 1);
        }
    }

    pub fn oku(&self, x: usize, y: usize) -> u32 {
        if x >= self.bilgi.width || y >= self.bilgi.height {
            return 0;
        }
        let bpp = self.bilgi.bytes_per_pixel.min(4);
        let o = (y * self.bilgi.stride + x) * bpp;
        if o + bpp > self.tampon.len() {
            return 0;
        }
        let p = &self.tampon[o..o + bpp];
        match self.bilgi.pixel_format {
            PixelFormat::Rgb => (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32,
            PixelFormat::Bgr => (p[2] as u32) << 16 | (p[1] as u32) << 8 | p[0] as u32,
            _ => (p[0] as u32) * 0x010101,
        }
    }

    pub fn dikdortgen(&mut self, x: usize, y: usize, g: usize, h: usize, c: u32) {
        let (w, ht) = (self.bilgi.width, self.bilgi.height);
        if x >= w || y >= ht {
            return;
        }
        let g = g.min(w - x);
        let h = h.min(ht - y);
        let bpp = self.bilgi.bytes_per_pixel.min(4);
        let v = self.piksel_bayt(c);
        let stride = self.bilgi.stride;
        self.kirli.ekle(x, y, g, h);
        for yy in y..y + h {
            let ofs = (yy * stride + x) * bpp;
            let son = ofs + g * bpp;
            if son > self.tampon.len() {
                break;
            }
            for piksel in self.tampon[ofs..son].chunks_exact_mut(bpp) {
                piksel.copy_from_slice(&v[..bpp]);
            }
        }
    }

    pub fn cerceve(&mut self, x: usize, y: usize, g: usize, h: usize, kalinlik: usize, c: u32) {
        if g == 0 || h == 0 {
            return;
        }
        self.dikdortgen(x, y, g, kalinlik, c);
        self.dikdortgen(x, y + h.saturating_sub(kalinlik), g, kalinlik, c);
        self.dikdortgen(x, y, kalinlik, h, c);
        self.dikdortgen(x + g.saturating_sub(kalinlik), y, kalinlik, h, c);
    }

    /// Dikey renk geçişi dolgusu.
    pub fn degrade(&mut self, x: usize, y: usize, g: usize, h: usize, ust: u32, alt: u32) {
        for i in 0..h {
            let t = if h > 1 { (i * 255 / (h - 1)) as u32 } else { 0 };
            self.dikdortgen(x, y + i, g, 1, karistir(ust, alt, t));
        }
    }

    /// Kenarları yumuşatılmış yuvarlak köşeli dolgu: dikey renk geçişi (`ust`→`alt`), saydamlık `alfa` (255 = opak).
    /// Saydam dolgu ve köşe pikselleri çerçeve belleğini okur.
    pub fn yuvarlak(&mut self, x: usize, y: usize, g: usize, h: usize, r: usize, ust: u32, alt: u32, alfa: u32) {
        let r = r.min(g / 2).min(h / 2);
        for i in 0..h {
            let t = if h > 1 { (i * 255 / (h - 1)) as u32 } else { 0 };
            let c = karistir(ust, alt, t);
            let yy = y + i;
            // köşe bandındaki satırda dairenin merkezine dikey uzaklık (8'de bir piksel birimiyle)
            let dy = if i < r { Some(r - i) } else if i >= h - r { Some(i + 1 - (h - r)) } else { None };
            let (orta_x, orta_g) = match dy {
                Some(_) => (x + r, g - 2 * r),
                None => (x, g),
            };
            if alfa >= 255 {
                self.dikdortgen(orta_x, yy, orta_g, 1, c);
            } else {
                for xx in orta_x..orta_x + orta_g {
                    let alttaki = self.oku(xx, yy);
                    self.nokta(xx, yy, karistir(alttaki, c, alfa));
                }
            }
            let Some(dy) = dy else { continue };
            for j in 0..r {
                // 4x4 örnekle köşe pikselinin daire içinde kalan oranı
                let mut icte = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let px = (r - j) * 8 - (2 * sx + 1);
                        let py = dy * 8 - (2 * sy + 1);
                        if px * px + py * py <= r * r * 64 {
                            icte += 1;
                        }
                    }
                }
                if icte == 0 {
                    continue;
                }
                let a = alfa.min(255) * icte / 16;
                for xx in [x + j, x + g - 1 - j] {
                    let alttaki = self.oku(xx, yy);
                    self.nokta(xx, yy, karistir(alttaki, c, a));
                }
            }
        }
    }

    /// Ham RGB resmi `olcek` katında çizer; yalnızca `ust <= satır < alt` aralığı görünür (kaydırma kırpması).
    pub fn resim(&mut self, x: usize, y: isize, g: usize, h: usize, rgb_: &[u8], olcek: usize, ust: usize, alt: usize, en_cok_g: usize) {
        if rgb_.len() < g * h * 3 {
            return;
        }
        for j in 0..h * olcek {
            let yy = y + j as isize;
            if yy < ust as isize || yy >= alt as isize {
                continue;
            }
            for i in 0..(g * olcek).min(en_cok_g) {
                let p = &rgb_[(j / olcek * g + i / olcek) * 3..][..3];
                self.nokta(x + i, yy as usize, (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32);
            }
        }
    }

    pub fn daire(&mut self, mx: usize, my: usize, r: usize, c: u32) {
        self.yuvarlak(mx.saturating_sub(r), my.saturating_sub(r), 2 * r, 2 * r, r, c, c, 255);
    }

    /// Yuvarlatılmış köşeli dikdörtgen (yarıçap r; küçük r için basit köşe kesme).
    pub fn yuvarlak_dikdortgen(&mut self, x: usize, y: usize, g: usize, h: usize, r: usize, c: u32) {
        if g < 2 * r || h < 2 * r || r == 0 {
            self.dikdortgen(x, y, g, h, c);
            return;
        }
        self.dikdortgen(x + r, y, g - 2 * r, h, c);
        for i in 0..r {
            // dairesel kesit: i. satırda içeri girinti
            let d = r - i;
            let kes = r - isqrt(r * r - d * d + (r * r) / 8).min(r);
            let _ = kes;
            let inset = r - isqrt((2 * r * i).saturating_sub(i * i));
            self.dikdortgen(x + inset, y + i, r - inset, 1, c);
            self.dikdortgen(x + g - r, y + i, r - inset, 1, c);
            self.dikdortgen(x + inset, y + h - 1 - i, r - inset, 1, c);
            self.dikdortgen(x + g - r, y + h - 1 - i, r - inset, 1, c);
        }
        self.dikdortgen(x, y + r, r, h - 2 * r, c);
        self.dikdortgen(x + g - r, y + r, r, h - 2 * r, c);
    }

    /// RGBA (8 bit, düz alfa) bit eşlemi `hg`×`hy` boyutuna en yakın komşu ile ölçekleyip (x,y)'ye karıştırarak çizer.
    pub fn rgba(&mut self, x: usize, y: usize, kaynak: &[u8], kg: usize, ky: usize, hg: usize, hy: usize) {
        if hg == 0 || hy == 0 {
            return;
        }
        for dy in 0..hy {
            let sy = dy * ky / hy;
            for dx in 0..hg {
                let sx = dx * kg / hg;
                let i = (sy * kg + sx) * 4;
                if i + 3 >= kaynak.len() {
                    continue;
                }
                let a = kaynak[i + 3] as u32;
                if a == 0 {
                    continue;
                }
                let on = (kaynak[i] as u32) << 16 | (kaynak[i + 1] as u32) << 8 | kaynak[i + 2] as u32;
                let renk = if a == 255 { on } else { karistir(self.oku(x + dx, y + dy), on, a) };
                self.nokta(x + dx, y + dy, renk);
            }
        }
    }

    /// Duvar kâğıdını (x,y,g,h) dikdörtgenine "kapla" (cover) kipinde çizer: oran korunur, taşan kısım kırpılır.
    /// `ekran_g/ekran_y`: tam ekran boyutu (kırpma/ölçek buna göre sabit kalsın, pencere taşınsa bile).
    pub fn duvar_kagidi(&mut self, x: usize, y: usize, g: usize, h: usize) {
        let (ew, eh) = (self.bilgi.width, self.bilgi.height);
        // ölçek: 16.16 sabit nokta; kaynak piksel = hedef piksel / ölçek
        let olcek_x = (ew << 16) / DUVAR_G;
        let olcek_y = (eh << 16) / DUVAR_Y;
        let olcek = olcek_x.max(olcek_y).max(1);
        let kaynak_g = (ew << 16) / olcek; // ekrana düşen kaynak genişliği
        let kaynak_y = (eh << 16) / olcek;
        let ofs_x = DUVAR_G.saturating_sub(kaynak_g) / 2;
        let ofs_y = DUVAR_Y.saturating_sub(kaynak_y) / 2;
        let bpp = self.bilgi.bytes_per_pixel.min(4);
        let stride = self.bilgi.stride;
        let bicim = self.bilgi.pixel_format;
        let g = g.min(ew.saturating_sub(x));
        let h = h.min(eh.saturating_sub(y));
        // kaynak sütun eşlemesi her satırda aynıdır: bir kez hesaplanır (4K ekranda piksel başına bölme çok yavaş olurdu)
        self.kirli.ekle(x, y, g, h);
        let sutun_tablosu: Vec<usize> = (0..g).map(|i| (ofs_x + (((x + i) << 16) / olcek)).min(DUVAR_G - 1)).collect();
        for yy in y..y + h {
            let sy = (ofs_y + ((yy << 16) / olcek)).min(DUVAR_Y - 1);
            let satir = &DUVAR[sy * DUVAR_G * 3..(sy + 1) * DUVAR_G * 3];
            let ofs = (yy * stride + x) * bpp;
            if ofs + g * bpp > self.tampon.len() {
                break;
            }
            let hedef = &mut self.tampon[ofs..ofs + g * bpp];
            for (i, p) in hedef.chunks_exact_mut(bpp).enumerate() {
                let sx = sutun_tablosu[i];
                let (r, gr, b) = (satir[sx * 3], satir[sx * 3 + 1], satir[sx * 3 + 2]);
                let v: [u8; 4] = match bicim {
                    PixelFormat::Rgb => [r, gr, b, 0],
                    PixelFormat::Bgr => [b, gr, r, 0],
                    _ => [gr, gr, gr, 0],
                };
                p.copy_from_slice(&v[..bpp]);
            }
        }
    }

    /// 16 piksel yazı tipiyle, `olcek` katı büyütülmüş metin çizer; ters (arka plan verilirse) dolgu ile. Döndürür: çizilen genişlik.
    pub fn yazi(&mut self, x: usize, y: usize, metin: &str, renk: u32, olcek: usize) -> usize {
        let hg = get_raster_width(FontWeight::Regular, RasterHeight::Size16);
        let mut cx = x;
        for ch in metin.chars() {
            if let Some(r) = harf(ch) {
                for (dy, satir) in r.iter().enumerate() {
                    for (dx, &v) in satir.iter().enumerate() {
                        if v < 24 {
                            continue;
                        }
                        let c = if v >= 200 { renk } else { karistir(self.oku(cx + dx * olcek, y + dy * olcek), renk, v as u32) };
                        if olcek == 1 {
                            self.nokta(cx + dx, y + dy, c);
                        } else {
                            self.dikdortgen(cx + dx * olcek, y + dy * olcek, olcek, olcek, c);
                        }
                    }
                }
            }
            cx += hg * olcek;
        }
        cx - x
    }

    pub fn yazi_genislik(metin: &str, olcek: usize) -> usize {
        metin.chars().count() * get_raster_width(FontWeight::Regular, RasterHeight::Size16) * olcek
    }

    /// Ortalanmış yazı: (x, g) aralığında.
    pub fn yazi_orta(&mut self, x: usize, g: usize, y: usize, metin: &str, renk: u32, olcek: usize) {
        let w = Self::yazi_genislik(metin, olcek);
        let bx = x + g.saturating_sub(w) / 2;
        self.yazi(bx, y, metin, renk, olcek);
    }
}

fn isqrt(n: usize) -> usize {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}
