//! Terminal ekranı: çerçeve tamponu üzerinde METİN HÜCRELERİ ızgarası. Noto Sans Mono bitmap yazı tipi; Türkçe harfler
//! (ç, ğ, ı, ö, ş, ü, İ ...) Latin Genişletilmiş-A aralığındadır ve desteklenir. Yüksek çözünürlükte (4K) yazı 2x büyütülür.
//!
//! Tasarım: metin RAM'deki ızgarada (ve eski satırlar geçmiş kuyruğunda) tutulur; ekran bundan çizilir. Kaydırmak için
//! çerçeve belleğinden OKUMAYIZ (gerçek donanımda çerçeve belleği okuması çok yavaştır), ızgaradan yeniden çizeriz.
//! Önyükleme sırasında yığın (heap) yokken ızgara statik bellektedir; geçmiş (geri kaydırma) yığın hazır olunca açılır.
//!
//! Renk/nitelik denetim karakterleri: \x01 beyaz, \x02 yeşil (varsayılan), \x03 sarı, \x04 kırmızı. \x0c ekranı siler.
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use bootloader_api::info::{FrameBuffer, FrameBufferInfo, PixelFormat};
use core::fmt;
use noto_sans_mono_bitmap::{get_raster, get_raster_width, FontWeight, RasterHeight};
use spin::Mutex;

const YAZI_YUKSEKLIGI: RasterHeight = RasterHeight::Size16;
const SATIR_ARASI: usize = 3;
const KENAR: usize = 12;
const MAX_HUCRE: usize = 65_536;
const MAX_GECMIS: usize = 2000;

/// Hücre: bit 24..31 nitelik, bit 0..23 karakter.
static mut HUCRELER: [u32; MAX_HUCRE] = [b' ' as u32; MAX_HUCRE];
/// Ekranda en son ÇİZİLMİŞ hücre değerleri (değişmeyen hücreler yeniden çizilmez; kaydırma hızlanır).
static mut EKRANDA: [u32; MAX_HUCRE] = [b' ' as u32; MAX_HUCRE];

pub static EKRAN: Mutex<Option<Ekran>> = Mutex::new(None);

pub struct Ekran {
    tampon: &'static mut [u8],
    bilgi: FrameBufferInfo,
    olcek: usize,
    hucre_g: usize, // hücre genişliği (piksel)
    hucre_y: usize, // hücre yüksekliği (piksel)
    sutun: usize,
    satir: usize,
    hucre: &'static mut [u32],
    ekranda: &'static mut [u32],
    cx: usize,
    cy: usize,
    nitelik: u8,
    gecmis: VecDeque<Vec<u32>>,
    gecmis_acik: bool,
    kaydirma: usize,
    imlec_acik: bool,
    /// Tanılama kipinde ekran dolunca kaydırılmaz; sonraki çıktı yok sayılır (rapor kaybolmasın).
    sabit: bool,
    dolu: bool,
}

fn hucre_yap(c: char, nitelik: u8) -> u32 {
    (nitelik as u32) << 24 | (c as u32 & 0x00FF_FFFF)
}

fn renk(yogunluk: u8, nitelik: u8) -> [u8; 3] {
    let i = yogunluk as u16;
    match nitelik {
        1 => [yogunluk, yogunluk, yogunluk],
        2 => [yogunluk, (i * 4 / 5) as u8, (i / 8) as u8],
        3 => [yogunluk, (i / 6) as u8, (i / 6) as u8],
        _ => [(i / 5) as u8, yogunluk, (i / 3) as u8],
    }
}

impl Ekran {
    pub fn yeni(fb: &'static mut FrameBuffer) -> Self {
        let bilgi = fb.info();
        let olcek = if bilgi.height >= 2000 { 2 } else { 1 };
        let hucre_g = get_raster_width(FontWeight::Regular, YAZI_YUKSEKLIGI) * olcek;
        let hucre_y = (YAZI_YUKSEKLIGI as usize + SATIR_ARASI) * olcek;
        let sutun = ((bilgi.width.saturating_sub(2 * KENAR)) / hucre_g).max(1);
        let mut satir = ((bilgi.height.saturating_sub(2 * KENAR)) / hucre_y).max(1);
        let sutun = sutun.min(MAX_HUCRE);
        if sutun * satir > MAX_HUCRE {
            satir = MAX_HUCRE / sutun;
        }
        // tek örnek: statik ızgara yalnızca burada ödünç alınır
        let tum: &'static mut [u32; MAX_HUCRE] = unsafe { &mut *core::ptr::addr_of_mut!(HUCRELER) };
        let hucre: &'static mut [u32] = &mut tum[..sutun * satir];
        hucre.fill(b' ' as u32);
        let tum2: &'static mut [u32; MAX_HUCRE] = unsafe { &mut *core::ptr::addr_of_mut!(EKRANDA) };
        let ekranda: &'static mut [u32] = &mut tum2[..sutun * satir];
        ekranda.fill(b' ' as u32);
        let mut e = Ekran {
            tampon: fb.buffer_mut(),
            bilgi,
            olcek,
            hucre_g,
            hucre_y,
            sutun,
            satir,
            hucre,
            ekranda,
            cx: 0,
            cy: 0,
            nitelik: 0,
            gecmis: VecDeque::new(),
            gecmis_acik: false,
            kaydirma: 0,
            imlec_acik: false,
            sabit: false,
            dolu: false,
        };
        e.tampon.fill(0);
        e
    }

    // ---------------------------------------------------------------- bilgi / ayarlar

    /// Kapanış: metin ızgarası, çizim önbelleği ve geçmiş satırları silinir; ekran karartılır.
    pub fn gizli_sil(&mut self) {
        for h in self.hucre.iter_mut() {
            unsafe { core::ptr::write_volatile(h, b' ' as u32) };
        }
        for h in self.ekranda.iter_mut() {
            unsafe { core::ptr::write_volatile(h, b' ' as u32) };
        }
        for satir in self.gecmis.iter_mut() {
            for h in satir.iter_mut() {
                unsafe { core::ptr::write_volatile(h, 0) };
            }
        }
        self.gecmis.clear();
        self.kaydirma = 0;
        self.cx = 0;
        self.cy = 0;
        self.imlec_acik = false;
        self.dolu = false;
        for b in self.tampon.iter_mut() {
            unsafe { core::ptr::write_volatile(b, 0) };
        }
    }

    pub fn sabit_kip(&mut self) {
        self.sabit = true;
    }

    /// Yığın hazır olunca: eski satırları sakla (geri kaydırma).
    pub fn gecmis_ac(&mut self) {
        self.gecmis_acik = true;
    }

    /// (genişlik, yükseklik, satır adımı (piksel), piksel başına bayt, biçim adı, ölçek)
    pub fn ozet(&self) -> (usize, usize, usize, usize, &'static str, usize) {
        let bicim = match self.bilgi.pixel_format {
            PixelFormat::Rgb => "RGB",
            PixelFormat::Bgr => "BGR",
            PixelFormat::U8 => "gri",
            _ => "diğer",
        };
        (self.bilgi.width, self.bilgi.height, self.bilgi.stride, self.bilgi.bytes_per_pixel, bicim, self.olcek)
    }

    pub fn satir_sayisi(&self) -> usize {
        self.satir
    }

    pub fn sutun_sayisi(&self) -> usize {
        self.sutun
    }

    pub fn imlec_konum(&self) -> (usize, usize) {
        (self.cx, self.cy)
    }

    pub fn imlec_git(&mut self, c: usize, r: usize) {
        self.imlec_sil();
        self.cx = c.min(self.sutun - 1);
        self.cy = r.min(self.satir - 1);
        self.imlec_ciz();
    }

    // ---------------------------------------------------------------- çizim

    /// Bir hücreyi (arka plan + harf) çizer. `ters`: imleç (renkler ters). Ekranda zaten aynıysa çizmez.
    fn hucre_ciz_ham(&mut self, c: usize, r: usize, deger: u32, ters: bool) {
        let idx = r * self.sutun + c;
        let anahtar = deger | (ters as u32) << 30;
        if self.ekranda[idx] == anahtar {
            return;
        }
        self.ekranda[idx] = anahtar;
        let ch = char::from_u32(deger & 0x00FF_FFFF).unwrap_or('?');
        let nit = ((deger >> 24) & 0x3F) as u8;
        let raster = get_raster(ch, FontWeight::Regular, YAZI_YUKSEKLIGI).or_else(|| get_raster('?', FontWeight::Regular, YAZI_YUKSEKLIGI));
        let (x0, y0) = (KENAR + c * self.hucre_g, KENAR + r * self.hucre_y);
        let o = self.olcek;
        let gorsel_g = (self.hucre_g / o).min(24);
        let mut yog = [[0u8; 24]; 16];
        if let Some(rs) = raster {
            for (dy, satir) in rs.rows().enumerate().take(16) {
                for (dx, &v) in satir.iter().enumerate().take(24) {
                    yog[dy][dx] = v;
                }
            }
        }
        let bpp = self.bilgi.bytes_per_pixel.min(4);
        let bicim = self.bilgi.pixel_format;
        let stride = self.bilgi.stride;
        let (gen, yuk) = (self.bilgi.width, self.bilgi.height);
        let mut satir_tamponu = [0u8; 160];
        let genislik_px = self.hucre_g.min(satir_tamponu.len() / 4);
        for py in 0..self.hucre_y {
            if y0 + py >= yuk || x0 + genislik_px > gen {
                break;
            }
            let gy = py / o;
            for px in 0..genislik_px {
                let gx = px / o;
                let v = if gy < 16 && gx < gorsel_g { yog[gy][gx] } else { 0 };
                let rgb = renk(if ters { 255 - v } else { v }, nit);
                let degerler: [u8; 4] = match bicim {
                    PixelFormat::Rgb => [rgb[0], rgb[1], rgb[2], 0],
                    PixelFormat::Bgr => [rgb[2], rgb[1], rgb[0], 0],
                    PixelFormat::U8 => [rgb[1], 0, 0, 0],
                    _ => [rgb[1], rgb[1], rgb[1], 0],
                };
                satir_tamponu[px * bpp..px * bpp + bpp].copy_from_slice(&degerler[..bpp]);
            }
            let ofs = ((y0 + py) * stride + x0) * bpp;
            let son = ofs + genislik_px * bpp;
            if son <= self.tampon.len() {
                self.tampon[ofs..son].copy_from_slice(&satir_tamponu[..genislik_px * bpp]);
            }
        }
    }

    /// Görünür satır `r` için kaynak hücreler (geri kaydırma dikkate alınır).
    fn kaynak_hucre(&self, r: usize, c: usize) -> u32 {
        let gecmis_sayisi = self.gecmis.len() as isize;
        let idx = gecmis_sayisi + r as isize - self.kaydirma as isize;
        if idx < 0 {
            return b' ' as u32;
        }
        if idx < gecmis_sayisi {
            return self.gecmis[idx as usize].get(c).copied().unwrap_or(b' ' as u32);
        }
        let gr = (idx - gecmis_sayisi) as usize;
        if gr < self.satir {
            self.hucre[gr * self.sutun + c]
        } else {
            b' ' as u32
        }
    }

    fn tum_ciz(&mut self) {
        for r in 0..self.satir {
            for c in 0..self.sutun {
                let d = self.kaynak_hucre(r, c);
                self.hucre_ciz_ham(c, r, d, false);
            }
        }
        self.imlec_acik = false;
        self.imlec_ciz();
    }

    fn imlec_ciz(&mut self) {
        if self.kaydirma == 0 && !self.dolu && !self.imlec_acik && self.cy < self.satir {
            let d = self.hucre[self.cy * self.sutun + self.cx];
            self.hucre_ciz_ham(self.cx, self.cy, d, true);
            self.imlec_acik = true;
        }
    }

    fn imlec_sil(&mut self) {
        if self.imlec_acik && self.cy < self.satir {
            let d = self.hucre[self.cy * self.sutun + self.cx];
            self.hucre_ciz_ham(self.cx, self.cy, d, false);
        }
        self.imlec_acik = false;
    }

    // ---------------------------------------------------------------- terminal davranışı

    /// Ekranı siler, imleci başa alır.
    pub fn sil(&mut self) {
        self.dolu = false;
        self.kaydirma = 0;
        self.hucre.fill(b' ' as u32);
        self.cx = 0;
        self.cy = 0;
        self.tampon.fill(0);
        self.ekranda.fill(b' ' as u32);
        self.imlec_acik = false;
        self.imlec_ciz();
    }

    /// Geri kaydırma: `delta` > 0 yukarı (eskiye) gider, < 0 aşağı (yeniye).
    pub fn kaydir(&mut self, delta: isize) {
        let en_fazla = self.gecmis.len();
        let yeni = (self.kaydirma as isize + delta).clamp(0, en_fazla as isize) as usize;
        if yeni != self.kaydirma {
            self.imlec_sil();
            self.kaydirma = yeni;
            self.tum_ciz();
        }
    }

    fn yukari_kaydir(&mut self) {
        if self.sabit {
            self.dolu = true;
            return;
        }
        if self.gecmis_acik {
            let ilk: Vec<u32> = self.hucre[..self.sutun].to_vec();
            if self.gecmis.len() >= MAX_GECMIS {
                self.gecmis.pop_front();
            }
            self.gecmis.push_back(ilk);
        }
        let s = self.sutun;
        self.hucre.copy_within(s.., 0);
        let son = (self.satir - 1) * s;
        self.hucre[son..].fill(b' ' as u32);
        self.cy = self.satir - 1;
        self.tum_ciz();
    }

    fn yeni_satir(&mut self) {
        self.cx = 0;
        self.cy += 1;
        if self.cy >= self.satir {
            self.yukari_kaydir();
        }
    }

    fn karakter(&mut self, c: char) {
        if self.dolu {
            return;
        }
        match c {
            '\n' => self.yeni_satir(),
            '\r' => self.cx = 0,
            '\x08' => {
                if self.cx > 0 {
                    self.cx -= 1;
                    let i = self.cy * self.sutun + self.cx;
                    self.hucre[i] = b' ' as u32;
                    self.hucre_ciz_ham(self.cx, self.cy, b' ' as u32, false);
                }
            }
            '\x01' => self.nitelik = 1,
            '\x02' => self.nitelik = 0,
            '\x03' => self.nitelik = 2,
            '\x04' => self.nitelik = 3,
            '\x0c' => self.sil(),
            '\t' => {
                for _ in 0..(4 - self.cx % 4) {
                    self.karakter(' ');
                }
            }
            _ => {
                let d = hucre_yap(c, self.nitelik);
                let i = self.cy * self.sutun + self.cx;
                self.hucre[i] = d;
                self.hucre_ciz_ham(self.cx, self.cy, d, false);
                self.cx += 1;
                if self.cx >= self.sutun {
                    self.yeni_satir(); // satır dolunca hemen alt satıra geç (imleç konumu hep geçerli kalır)
                }
            }
        }
    }
}

impl fmt::Write for Ekran {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if self.kaydirma != 0 {
            self.kaydirma = 0;
            self.tum_ciz();
        }
        self.imlec_sil();
        for c in s.chars() {
            self.karakter(c);
        }
        self.imlec_ciz();
        Ok(())
    }
}
