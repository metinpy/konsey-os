//! Çizim katmanı: çerçeve tamponuna piksel/dikdörtgen/bit eşlem/yazı çizer. Gömülü varlıklar: kullanıcının KonseyOS logosu
//! (SVG'den `varlik_uret.sh` ile üretilir) ve duvar kâğıdı. Çerçeve belleğini OKUMAMAYA çalışır (gerçek donanımda yavaştır);
//! tek istisna yarı saydam logonun alttaki pikselle karıştırılması ve fare imlecinin altını saklamasıdır (küçük alanlar).
use bootloader_api::info::{FrameBufferInfo, PixelFormat};
use alloc::vec::Vec;
use noto_sans_mono_bitmap::{get_raster, get_raster_width, FontWeight, RasterHeight};

pub static LOGO_256: &[u8] = include_bytes!("../varlik/logo_256.rgba");
pub static LOGO_64: &[u8] = include_bytes!("../varlik/logo_64.rgba");
pub static LOGO_24: &[u8] = include_bytes!("../varlik/logo_24.rgba");
pub static DUVAR: &[u8] = include_bytes!("../varlik/duvar_1920x1080.rgb");
pub const DUVAR_G: usize = 1920;
pub const DUVAR_Y: usize = 1080;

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
            if bpp == 4 {
                for piksel in self.tampon[ofs..son].chunks_exact_mut(4) {
                    piksel.copy_from_slice(&v);
                }
            } else {
                for piksel in self.tampon[ofs..son].chunks_exact_mut(bpp) {
                    piksel.copy_from_slice(&v[..bpp]);
                }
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
        // 1:1 (video kareleri): örnekleme yok; her satır tek seferde tampona yazılır
        if olcek == 1 {
            let bpp = self.bilgi.bytes_per_pixel.min(4);
            let bgr = self.bilgi.pixel_format == PixelFormat::Bgr;
            let gorunen = g.min(en_cok_g).min(self.bilgi.width.saturating_sub(x));
            for j in 0..h {
                let yy = y + j as isize;
                if yy < ust as isize || yy >= alt as isize || yy as usize >= self.bilgi.height || gorunen == 0 {
                    continue;
                }
                let o = (yy as usize * self.bilgi.stride + x) * bpp;
                let Some(hedef) = self.tampon.get_mut(o..o + gorunen * bpp) else { break };
                let kaynak = rgb_[j * g * 3..].chunks_exact(3);
                if bpp == 4 {
                    // sabit boyutlu yazma: piksel başına tek depo (değişken boyutlu kopya her pikselde işlev çağırır)
                    for (d, p) in hedef.chunks_exact_mut(4).zip(kaynak) {
                        let v = if bgr { [p[2], p[1], p[0], 0] } else { [p[0], p[1], p[2], 0] };
                        d.copy_from_slice(&v);
                    }
                } else {
                    for (d, p) in hedef.chunks_exact_mut(bpp).zip(kaynak) {
                        let v = if bgr { [p[2], p[1], p[0], 0] } else { [p[0], p[1], p[2], 0] };
                        d.copy_from_slice(&v[..bpp]);
                    }
                }
                self.kirli.ekle(x, yy as usize, gorunen, 1);
            }
            return;
        }
        for j in 0..h * olcek {
            let yy = y + j as isize;
            if yy < ust as isize || yy >= alt as isize {
                continue;
            }
            // piksel merkezlerine göre kaynak konumu (8 kesir bitli)
            let v = (((2 * j + 1) * 128) / olcek).saturating_sub(128).min((h - 1) * 256);
            let (sy, fy) = (v >> 8, (v & 255) as u32);
            for i in 0..(g * olcek).min(en_cok_g) {
                let u = (((2 * i + 1) * 128) / olcek).saturating_sub(128).min((g - 1) * 256);
                let (sx, fx) = (u >> 8, (u & 255) as u32);
                let (sx2, sy2) = ((sx + 1).min(g - 1), (sy + 1).min(h - 1));
                let k = |c: usize| {
                    let a = rgb_[(sy * g + sx) * 3 + c] as u32 * (256 - fx) + rgb_[(sy * g + sx2) * 3 + c] as u32 * fx;
                    let b = rgb_[(sy2 * g + sx) * 3 + c] as u32 * (256 - fx) + rgb_[(sy2 * g + sx2) * 3 + c] as u32 * fx;
                    (a * (256 - fy) + b * fy) >> 16
                };
                self.nokta(x + i, yy as usize, k(0) << 16 | k(1) << 8 | k(2));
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

    /// RGBA (8 bit, düz alfa) bit eşlemi `hg`×`hy` boyutuna yumuşak ölçekleyip (x,y)'ye karıştırarak çizer:
    /// her hedef pikselin kapladığı alandan 4x4 çift doğrusal örnek alınır (renkler alfayla ağırlıklı).
    pub fn rgba(&mut self, x: usize, y: usize, kaynak: &[u8], kg: usize, ky: usize, hg: usize, hy: usize) {
        if hg == 0 || hy == 0 || kg == 0 || ky == 0 || kaynak.len() < kg * ky * 4 {
            return;
        }
        // hedefin (2n+1)/8 noktasındaki kaynak konumu, 8 kesir bitli
        let konum = |hedef: usize, n: usize, boy: usize, hboy: usize| {
            (((hedef * 8 + 2 * n + 1) * boy * 32) / hboy).saturating_sub(128).min((boy - 1) * 256)
        };
        for dy in 0..hy {
            for dx in 0..hg {
                let mut t = [0u64; 4];
                for n in 0..4 {
                    let v = konum(dy, n, ky, hy);
                    for m in 0..4 {
                        let u = konum(dx, m, kg, hg);
                        let (sx, sy, fx, fy) = (u >> 8, v >> 8, (u & 255) as u64, (v & 255) as u64);
                        let (sx2, sy2) = ((sx + 1).min(kg - 1), (sy + 1).min(ky - 1));
                        for (px, py, ag) in [
                            (sx, sy, (256 - fx) * (256 - fy)),
                            (sx2, sy, fx * (256 - fy)),
                            (sx, sy2, (256 - fx) * fy),
                            (sx2, sy2, fx * fy),
                        ] {
                            let p = &kaynak[(py * kg + px) * 4..][..4];
                            let a = p[3] as u64 * ag;
                            t[0] += p[0] as u64 * a;
                            t[1] += p[1] as u64 * a;
                            t[2] += p[2] as u64 * a;
                            t[3] += a;
                        }
                    }
                }
                let a = (t[3] / (16 * 65536)) as u32;
                if a == 0 {
                    continue;
                }
                let on = ((t[0] / t[3]) as u32) << 16 | ((t[1] / t[3]) as u32) << 8 | (t[2] / t[3]) as u32;
                let renk = if a >= 255 { on } else { karistir(self.oku(x + dx, y + dy), on, a) };
                self.nokta(x + dx, y + dy, renk);
            }
        }
    }

    /// Kenarları yumuşatılmış dolu çokgen. Köşeler piksel cinsinden, 16 kesirli birimdir (16 = bir piksel).
    pub fn cokgen(&mut self, koseler: &[(isize, isize)], renk: u32) {
        let (Some(x0), Some(x1), Some(y0), Some(y1)) = (
            koseler.iter().map(|k| k.0).min(),
            koseler.iter().map(|k| k.0).max(),
            koseler.iter().map(|k| k.1).min(),
            koseler.iter().map(|k| k.1).max(),
        ) else {
            return;
        };
        for y in (y0 / 16).max(0)..=y1 / 16 {
            for x in (x0 / 16).max(0)..=x1 / 16 {
                let mut icte = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        if cokgen_icinde(koseler, x * 16 + 4 * sx + 2, y * 16 + 4 * sy + 2) {
                            icte += 1;
                        }
                    }
                }
                if icte > 0 {
                    let (x, y) = (x as usize, y as usize);
                    let c = if icte == 16 { renk } else { karistir(self.oku(x, y), renk, icte * 255 / 16) };
                    self.nokta(x, y, c);
                }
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
        // kaynak sütun eşlemesi her satırda aynıdır: bir kez hesaplanır (4K ekranda piksel başına bölme çok yavaş olurdu).
        // Konumlar 8 kesir bitlidir; ölçek 1 değilse dört komşu piksel karıştırılır (basamaklanma olmaz).
        self.kirli.ekle(x, y, g, h);
        let konum = |ofs: usize, hedef: usize, son: usize| ((ofs << 8) + (((hedef << 16) / olcek.max(1)) << 8)).min((son - 1) << 8);
        let sutun_tablosu: Vec<usize> = (0..g).map(|i| konum(ofs_x, x + i, DUVAR_G)).collect();
        for yy in y..y + h {
            let v_konum = konum(ofs_y, yy, DUVAR_Y);
            let (sy, ky) = (v_konum >> 8, (v_konum & 255) as u32);
            let ust = &DUVAR[sy * DUVAR_G * 3..(sy + 1) * DUVAR_G * 3];
            let sy2 = (sy + 1).min(DUVAR_Y - 1);
            let alt = &DUVAR[sy2 * DUVAR_G * 3..(sy2 + 1) * DUVAR_G * 3];
            let ofs = (yy * stride + x) * bpp;
            if ofs + g * bpp > self.tampon.len() {
                break;
            }
            let hedef = &mut self.tampon[ofs..ofs + g * bpp];
            for (i, p) in hedef.chunks_exact_mut(bpp).enumerate() {
                let (sx, kx) = (sutun_tablosu[i] >> 8, (sutun_tablosu[i] & 255) as u32);
                let (r, gr, b) = if kx == 0 && ky == 0 {
                    (ust[sx * 3], ust[sx * 3 + 1], ust[sx * 3 + 2])
                } else {
                    let sx2 = (sx + 1).min(DUVAR_G - 1);
                    let k = |c: usize| {
                        let a = ust[sx * 3 + c] as u32 * (256 - kx) + ust[sx2 * 3 + c] as u32 * kx;
                        let b = alt[sx * 3 + c] as u32 * (256 - kx) + alt[sx2 * 3 + c] as u32 * kx;
                        ((a * (256 - ky) + b * ky) >> 16) as u8
                    };
                    (k(0), k(1), k(2))
                };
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
                if olcek <= 1 {
                    for (dy, satir) in r.iter().enumerate() {
                        for (dx, &v) in satir.iter().enumerate() {
                            if v < 24 {
                                continue;
                            }
                            let c = if v >= 200 { renk } else { karistir(self.oku(cx + dx, y + dy), renk, v as u32) };
                            self.nokta(cx + dx, y + dy, c);
                        }
                    }
                } else {
                    self.buyuk_harf(cx, y, &r, renk, olcek);
                }
            }
            cx += hg * olcek;
        }
        cx - x
    }

    /// Büyütülmüş harf: komşu pikseller arasında yumuşak geçiş yapılır (kare kare büyüme olmaz), ardından kenar
    /// geçişi daraltılır (bulanık görünmesin).
    fn buyuk_harf(&mut self, x: usize, y: usize, r: &Harf, renk: u32, olcek: usize) {
        let al = |sx: isize, sy: isize| -> i32 {
            if sx < 0 || sy < 0 || sx >= 7 || sy >= 16 {
                0
            } else {
                r[sy as usize][sx as usize] as i32
            }
        };
        for hy in 0..16 * olcek {
            // hedef piksel merkezinin kaynaktaki yeri, 8 kesir bitli
            let v = ((2 * hy + 1) * 128 / olcek) as isize - 128;
            let (sy, fy) = (v >> 8, (v & 255) as i32);
            for hx in 0..7 * olcek {
                let u = ((2 * hx + 1) * 128 / olcek) as isize - 128;
                let (sx, fx) = (u >> 8, (u & 255) as i32);
                let ust = al(sx, sy) * (256 - fx) + al(sx + 1, sy) * fx;
                let alt = al(sx, sy + 1) * (256 - fx) + al(sx + 1, sy + 1) * fx;
                let a = (ust * (256 - fy) + alt * fy) >> 16;
                let a = ((a - 96) * (olcek as i32 + 1) / 2 + 128).clamp(0, 255) as u32;
                if a == 0 {
                    continue;
                }
                let c = if a == 255 { renk } else { karistir(self.oku(x + hx, y + hy), renk, a) };
                self.nokta(x + hx, y + hy, c);
            }
        }
    }

    /// Kenarları yumuşatılmış halka (yalnızca çember şeridi boyanır, içi alttaki görüntü olarak kalır).
    /// `acik(dx, dy)`: merkeze göre (8'de bir piksel) bu nokta boşluk mu.
    pub fn halka(&mut self, mx: usize, my: usize, r: usize, kalinlik: usize, renk: u32, acik: impl Fn(isize, isize) -> bool) {
        let (dis, ic) = ((8 * r as isize).pow(2), (8 * r.saturating_sub(kalinlik) as isize).pow(2));
        for y in my.saturating_sub(r)..my + r {
            for x in mx.saturating_sub(r)..mx + r {
                let mut n = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let dx = (x as isize - mx as isize) * 8 + 2 * sx + 1;
                        let dy = (y as isize - my as isize) * 8 + 2 * sy + 1;
                        let u = dx * dx + dy * dy;
                        if u <= dis && u >= ic && !acik(dx, dy) {
                            n += 1;
                        }
                    }
                }
                if n > 0 {
                    let c = if n == 16 { renk } else { karistir(self.oku(x, y), renk, n * 255 / 16) };
                    self.nokta(x, y, c);
                }
            }
        }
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

/// Nokta çokgenin içinde mi (tek-çift kuralı).
pub fn cokgen_icinde(koseler: &[(isize, isize)], x: isize, y: isize) -> bool {
    let mut icte = false;
    let mut j = koseler.len() - 1;
    for i in 0..koseler.len() {
        let ((ax, ay), (bx, by)) = (koseler[i], koseler[j]);
        if (ay > y) != (by > y) {
            let sol = (x - ax) * (by - ay);
            let sag = (bx - ax) * (y - ay);
            if (by > ay && sol < sag) || (by < ay && sol > sag) {
                icte = !icte;
            }
        }
        j = i;
    }
    icte
}
