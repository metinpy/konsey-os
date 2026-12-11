//! Çerçeve tamponu (framebuffer) üzerinde yazı çıktısı. Noto Sans Mono bitmap yazı tipi kullanılır;
//! Türkçe harfler (ç, ğ, ı, ö, ş, ü, İ ...) Latin Genişletilmiş-A aralığındadır ve desteklenir.
//! Yüksek çözünürlüklü ekranlarda (4K vb.) yazı tam sayı katı kadar büyütülür.
use bootloader_api::info::{FrameBuffer, FrameBufferInfo, PixelFormat};
use core::fmt;
use noto_sans_mono_bitmap::{get_raster, get_raster_width, FontWeight, RasterHeight};
use spin::Mutex;

const YAZI_YUKSEKLIGI: RasterHeight = RasterHeight::Size16;
const SATIR_ARASI: usize = 3;
const KENAR: usize = 12;

pub static EKRAN: Mutex<Option<Ekran>> = Mutex::new(None);

pub struct Ekran {
    tampon: &'static mut [u8],
    bilgi: FrameBufferInfo,
    x: usize,
    y: usize,
    olcek: usize,
    /// Tanılama kipinde ekran dolunca silinmez; sonraki çıktı yok sayılır (rapor kaybolmasın).
    sabit: bool,
    dolu: bool,
}

impl Ekran {
    pub fn yeni(fb: &'static mut FrameBuffer) -> Self {
        let bilgi = fb.info();
        // 1080 satır ve altı: 1x, ~1440p: 1x (2x çok büyük), 2160p (4K): 2x
        let olcek = if bilgi.height >= 2000 { 2 } else { 1 };
        let mut e = Ekran { tampon: fb.buffer_mut(), bilgi, x: KENAR, y: KENAR, olcek, sabit: false, dolu: false };
        e.temizle();
        e
    }

    pub fn sabit_kip(&mut self) {
        self.sabit = true;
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

    /// Ekrana sığan metin satırı sayısı.
    pub fn satir_sayisi(&self) -> usize {
        let satir_y = (YAZI_YUKSEKLIGI as usize + SATIR_ARASI) * self.olcek;
        (self.bilgi.height.saturating_sub(2 * KENAR)) / satir_y
    }

    /// Ekranı siler ve imleci başa alır (sayfa değişimi için).
    pub fn sil(&mut self) {
        self.dolu = false;
        self.temizle();
    }

    fn temizle(&mut self) {
        self.tampon.fill(0);
        self.x = KENAR;
        self.y = KENAR;
    }

    fn yeni_satir(&mut self) {
        self.x = KENAR;
        self.y += (YAZI_YUKSEKLIGI as usize + SATIR_ARASI) * self.olcek;
        if self.y + YAZI_YUKSEKLIGI as usize * self.olcek + KENAR >= self.bilgi.height {
            if self.sabit {
                self.dolu = true;
            } else {
                self.temizle(); // basit davranış: ekran dolunca baştan başla (kaydırma sonraki aşama)
            }
        }
    }

    fn piksel(&mut self, x: usize, y: usize, yogunluk: u8) {
        if x >= self.bilgi.width || y >= self.bilgi.height {
            return;
        }
        let bpp = self.bilgi.bytes_per_pixel;
        let ofs = (y * self.bilgi.stride + x) * bpp;
        // yeşil tonlu yazı
        let (r, g, b) = (yogunluk / 5, yogunluk, yogunluk / 3);
        let renk: [u8; 4] = match self.bilgi.pixel_format {
            PixelFormat::Rgb => [r, g, b, 0],
            PixelFormat::Bgr => [b, g, r, 0],
            PixelFormat::U8 => [yogunluk, 0, 0, 0],
            _ => [yogunluk, yogunluk, yogunluk, 0],
        };
        let n = bpp.min(4);
        if ofs + n <= self.tampon.len() {
            self.tampon[ofs..ofs + n].copy_from_slice(&renk[..n]);
        }
    }

    fn karakter(&mut self, c: char) {
        if self.dolu {
            return;
        }
        match c {
            '\n' => self.yeni_satir(),
            '\r' => self.x = KENAR,
            _ => {
                let genislik = get_raster_width(FontWeight::Regular, YAZI_YUKSEKLIGI) * self.olcek;
                if self.x + genislik + KENAR >= self.bilgi.width {
                    self.yeni_satir();
                    if self.dolu {
                        return;
                    }
                }
                let r = get_raster(c, FontWeight::Regular, YAZI_YUKSEKLIGI)
                    .or_else(|| get_raster('?', FontWeight::Regular, YAZI_YUKSEKLIGI));
                if let Some(r) = r {
                    let (x0, y0, o) = (self.x, self.y, self.olcek);
                    for (dy, satir) in r.rows().enumerate() {
                        for (dx, &deger) in satir.iter().enumerate() {
                            for oy in 0..o {
                                for ox in 0..o {
                                    self.piksel(x0 + dx * o + ox, y0 + dy * o + oy, deger);
                                }
                            }
                        }
                    }
                    self.x += r.width() * o;
                }
            }
        }
    }
}

impl fmt::Write for Ekran {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for c in s.chars() {
            self.karakter(c);
        }
        Ok(())
    }
}
