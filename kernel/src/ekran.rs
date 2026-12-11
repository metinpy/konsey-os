//! Çerçeve tamponu (framebuffer) üzerinde yazı çıktısı. Noto Sans Mono bitmap yazı tipi kullanılır;
//! Türkçe harfler (ç, ğ, ı, ö, ş, ü, İ ...) Latin Genişletilmiş-A aralığındadır ve desteklenir.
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
}

impl Ekran {
    pub fn yeni(fb: &'static mut FrameBuffer) -> Self {
        let bilgi = fb.info();
        let mut e = Ekran { tampon: fb.buffer_mut(), bilgi, x: KENAR, y: KENAR };
        e.temizle();
        e
    }

    #[allow(dead_code)]
    pub fn boyut(&self) -> (usize, usize) {
        (self.bilgi.width, self.bilgi.height)
    }

    fn temizle(&mut self) {
        self.tampon.fill(0);
        self.x = KENAR;
        self.y = KENAR;
    }

    fn yeni_satir(&mut self) {
        self.x = KENAR;
        self.y += YAZI_YUKSEKLIGI as usize + SATIR_ARASI;
        if self.y + YAZI_YUKSEKLIGI as usize + KENAR >= self.bilgi.height {
            self.temizle(); // basit davranış: ekran dolunca baştan başla (kaydırma sonraki aşama)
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
        match c {
            '\n' => self.yeni_satir(),
            '\r' => self.x = KENAR,
            _ => {
                let genislik = get_raster_width(FontWeight::Regular, YAZI_YUKSEKLIGI);
                if self.x + genislik + KENAR >= self.bilgi.width {
                    self.yeni_satir();
                }
                let r = get_raster(c, FontWeight::Regular, YAZI_YUKSEKLIGI)
                    .or_else(|| get_raster('?', FontWeight::Regular, YAZI_YUKSEKLIGI));
                if let Some(r) = r {
                    let (x0, y0) = (self.x, self.y);
                    for (dy, satir) in r.rows().enumerate() {
                        for (dx, &deger) in satir.iter().enumerate() {
                            self.piksel(x0 + dx, y0 + dy, deger);
                        }
                    }
                    self.x += r.width();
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
