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
use crate::grafik::{cokgen_icinde, karistir, Kirli, Tuval};
use noto_sans_mono_bitmap::{get_raster_width, FontWeight, RasterHeight};
use spin::Mutex;

const YAZI_YUKSEKLIGI: RasterHeight = RasterHeight::Size16;
const SATIR_ARASI: usize = 3;
const KENAR: usize = 12;
const MAX_HUCRE: usize = 65_536;
const MAX_GECMIS: usize = 2000;
pub const EN_COK_ORTU: usize = 16;

/// Hücre: bit 24..31 nitelik, bit 0..23 karakter.
static mut HUCRELER: [u32; MAX_HUCRE] = [b' ' as u32; MAX_HUCRE];
/// Ekranda en son ÇİZİLMİŞ hücre değerleri (değişmeyen hücreler yeniden çizilmez; kaydırma hızlanır).
static mut EKRANDA: [u32; MAX_HUCRE] = [b' ' as u32; MAX_HUCRE];

pub static EKRAN: Mutex<Option<Ekran>> = Mutex::new(None);

pub struct Ekran {
    /// Görünen çerçeve belleği.
    fb: &'static mut [u8],
    /// RAM'deki arka tampon (çift tamponlama); ayrılana kadar None ve çizim doğrudan `fb`ye gider.
    arka: Option<&'static mut [u8]>,
    kirli: Kirli,
    /// > 0 iken ekrana kopyalama ertelenir (birkaç adımlı çizim tek seferde görünür).
    erteleme: u32,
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
    /// Terminal penceresinin piksel konumu (sol-üst hücre). Masaüstü kipinde pencere taşınınca değişir.
    ox: usize,
    oy: usize,
    /// Açılış ekranı sırasında hücre çizimi kapalıdır (metin yine ızgaraya yazılır, ekrana çizilmez).
    cizim_kapali: bool,
    masa: bool,
    /// Terminalin ÜSTÜNDEKİ pencereler (x, y, g, h): hücre çizimi bu piksellere dokunmaz.
    ortu: [(usize, usize, usize, usize); EN_COK_ORTU],
    ortu_sayisi: usize,
    fare_acik: bool,
    fare_gorunur: bool,
    fare_x: usize,
    fare_y: usize,
    fare_kayit: [u32; 24 * 38],
}

/// İmlecin dış (koyu) ve iç (beyaz) çokgenleri; 16 birim = 1 piksel (ölçek 1'de).
const IMLEC_DIS: [(isize, isize); 7] = [(0, 0), (0, 272), (68, 212), (112, 304), (160, 284), (118, 196), (192, 192)];
const IMLEC_IC: [(isize, isize); 7] = [(18, 42), (18, 228), (73, 178), (122, 278), (135, 272), (87, 170), (148, 170)];

/// İmlecin (dx,dy) pikselindeki kapsama (0..16) ve rengi.
fn imlec_pikseli(dx: usize, dy: usize, olcek: usize) -> (u32, u32) {
    let (mut dis, mut ic) = (0u32, 0u32);
    for sy in 0..4 {
        for sx in 0..4 {
            let x = ((dx * 16 + 4 * sx + 2) / olcek) as isize;
            let y = ((dy * 16 + 4 * sy + 2) / olcek) as isize;
            if cokgen_icinde(&IMLEC_DIS, x, y) {
                dis += 1;
                if cokgen_icinde(&IMLEC_IC, x, y) {
                    ic += 1;
                }
            }
        }
    }
    (dis, if dis == 0 { 0 } else { karistir(0x04120d, 0xffffff, ic * 255 / dis) })
}
const IMLEC_G: usize = 12;
const IMLEC_Y: usize = 19;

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
            fb: fb.buffer_mut(),
            arka: None,
            kirli: Kirli::BOS,
            erteleme: 0,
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
            ox: KENAR,
            oy: KENAR,
            cizim_kapali: false,
            masa: false,
            ortu: [(0, 0, 0, 0); EN_COK_ORTU],
            ortu_sayisi: 0,
            fare_acik: false,
            fare_gorunur: false,
            fare_x: 0,
            fare_y: 0,
            fare_kayit: [0; 24 * 38],
        };
        e.fb.fill(0);
        e
    }

    /// Çift tamponu açar. `arka` en az çerçeve belleği kadar olmalıdır.
    pub fn arka_ayarla(&mut self, arka: &'static mut [u8]) {
        if arka.len() < self.fb.len() {
            return;
        }
        // yalnızca bir kez, açılışta: o anki görüntü kopyalanır
        arka[..self.fb.len()].copy_from_slice(self.fb);
        self.arka = Some(arka);
        self.kirli = Kirli::BOS;
    }

    pub fn cerceve_boyu(&self) -> usize {
        self.fb.len()
    }

    /// Görünen çerçeve belleğinin sanal adresi ve boyu (yazma birleştirme ayarı için).
    pub fn cerceve_araligi(&self) -> (u64, usize) {
        (self.fb.as_ptr() as u64, self.fb.len())
    }

    /// Ekranın tamamını arka tampondan kopyalar ve geçen işlemci çevrimini döndürür (arka tampon yoksa 0).
    pub fn tam_kopya_cevrimi(&mut self) -> u64 {
        if self.arka.is_none() {
            return 0;
        }
        self.kirli.ekle(0, 0, self.bilgi.width, self.bilgi.height);
        let once = unsafe { core::arch::x86_64::_rdtsc() };
        self.sun();
        unsafe { core::arch::x86_64::_rdtsc() }.wrapping_sub(once)
    }

    /// Ekrana kopyalamayı ertele; `bitir` ile eşleşmelidir.
    pub fn basla(&mut self) {
        self.erteleme += 1;
    }

    pub fn bitir(&mut self) {
        self.erteleme = self.erteleme.saturating_sub(1);
        self.sun();
    }

    /// `f` içindeki tüm çizimleri tek seferde gösterir.
    pub fn topluca(&mut self, f: impl FnOnce(&mut Ekran)) {
        self.basla();
        f(self);
        self.bitir();
    }

    /// Arka tamponda değişen alanı ekrana kopyalar.
    fn sun(&mut self) {
        if self.erteleme != 0 {
            return;
        }
        let k = core::mem::replace(&mut self.kirli, Kirli::BOS);
        let Some(arka) = self.arka.as_deref() else { return };
        let (x1, y1) = (k.x1.min(self.bilgi.width), k.y1.min(self.bilgi.height));
        if k.x0 >= x1 || k.y0 >= y1 {
            return;
        }
        let bpp = self.bilgi.bytes_per_pixel;
        for y in k.y0..y1 {
            let a = (y * self.bilgi.stride + k.x0) * bpp;
            let b = (y * self.bilgi.stride + x1) * bpp;
            if b <= self.fb.len() {
                self.fb[a..b].copy_from_slice(&arka[a..b]);
            }
        }
        // yazma birleştirme tamponlarını boşalt: çerçeve hemen görünsün
        unsafe { core::arch::asm!("sfence", options(nostack)) };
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
        self.ox = KENAR;
        self.oy = KENAR;
        self.masa = false;
        self.ortu_sayisi = 0;
        self.fare_acik = false;
        self.fare_gorunur = false;
        self.cizim_kapali = false;
        for b in self.fb.iter_mut() {
            unsafe { core::ptr::write_volatile(b, 0) };
        }
        if let Some(a) = self.arka.as_deref_mut() {
            for b in a.iter_mut() {
                unsafe { core::ptr::write_volatile(b, 0) };
            }
        }
        self.kirli = Kirli::BOS;
        self.erteleme = 0;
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
        self.basla();
        self.imlec_sil();
        self.cx = c.min(self.sutun - 1);
        self.cy = r.min(self.satir - 1);
        self.imlec_ciz();
        self.bitir();
    }

    // ---------------------------------------------------------------- çizim

    /// Bir hücreyi (arka plan + harf) çizer. `ters`: imleç (renkler ters). Ekranda zaten aynıysa çizmez.
    fn hucre_ciz_ham(&mut self, c: usize, r: usize, deger: u32, ters: bool) {
        let idx = r * self.sutun + c;
        let anahtar = deger | (ters as u32) << 30;
        if self.cizim_kapali || self.ekranda[idx] == anahtar {
            return;
        }
        self.ekranda[idx] = anahtar;
        let fare_kesisir = self.fare_gorunur && {
            let (hx, hy) = (self.ox + c * self.hucre_g, self.oy + r * self.hucre_y);
            let (fg, fy) = (IMLEC_G * self.olcek, IMLEC_Y * self.olcek);
            hx < self.fare_x + fg && self.fare_x < hx + self.hucre_g && hy < self.fare_y + fy && self.fare_y < hy + self.hucre_y
        };
        if fare_kesisir {
            self.fare_sil();
        }
        let ch = char::from_u32(deger & 0x00FF_FFFF).unwrap_or('?');
        let nit = ((deger >> 24) & 0x3F) as u8;
        let raster = crate::grafik::harf(ch);
        let (x0, y0) = (self.ox + c * self.hucre_g, self.oy + r * self.hucre_y);
        let o = self.olcek;
        let gorsel_g = (self.hucre_g / o).min(24);
        let mut yog = [[0u8; 24]; 16];
        if let Some(rs) = raster {
            for (dy, satir) in rs.iter().enumerate().take(16) {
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
        self.kirli.ekle(x0, y0, genislik_px, self.hucre_y);
        let hedef: &mut [u8] = match self.arka.as_deref_mut() {
            Some(a) => a,
            None => self.fb,
        };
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
            let y = y0 + py;
            let ofs = (y * stride + x0) * bpp;
            let son = ofs + genislik_px * bpp;
            if son > hedef.len() {
                continue;
            }
            let ortuler = &self.ortu[..self.ortu_sayisi];
            let kesisen = ortuler.iter().any(|&(ox, oy, og, oh)| y >= oy && y < oy + oh && x0 < ox + og && ox < x0 + genislik_px);
            if !kesisen {
                hedef[ofs..son].copy_from_slice(&satir_tamponu[..genislik_px * bpp]);
                continue;
            }
            for px in 0..genislik_px {
                let x = x0 + px;
                if ortuler.iter().any(|&(ox, oy, og, oh)| x >= ox && x < ox + og && y >= oy && y < oy + oh) {
                    continue;
                }
                let h = ofs + px * bpp;
                hedef[h..h + bpp].copy_from_slice(&satir_tamponu[px * bpp..px * bpp + bpp]);
            }
        }
        if fare_kesisir {
            self.fare_ciz();
        }
    }

    // ---------------------------------------------------------------- masaüstü desteği

    /// Çerçeve tamponuna doğrudan çizim için araç (fare imleci kaydı çağıranın sorumluluğundadır: `cizim` kullanın).
    pub fn tuval(&mut self) -> Tuval<'_> {
        let tampon: &mut [u8] = match self.arka.as_deref_mut() {
            Some(a) => a,
            None => self.fb,
        };
        Tuval { tampon, bilgi: self.bilgi, kirli: &mut self.kirli }
    }

    pub fn ekran_boyutu(&self) -> (usize, usize) {
        (self.bilgi.width, self.bilgi.height)
    }

    pub fn olcek(&self) -> usize {
        self.olcek
    }

    pub fn hucre_boyutu(&self) -> (usize, usize) {
        (self.hucre_g, self.hucre_y)
    }

    /// Fare imlecini gizleyip `f` ile çizer, sonra imleci geri koyar.
    pub fn cizim<R>(&mut self, f: impl FnOnce(&mut Tuval<'_>, usize) -> R) -> R {
        self.basla();
        self.fare_sil();
        let o = self.olcek;
        let r = {
            let mut t = self.tuval();
            f(&mut t, o)
        };
        self.fare_ciz();
        self.bitir();
        r
    }

    pub fn cizim_kapat(&mut self, kapali: bool) {
        self.cizim_kapali = kapali;
    }

    /// Terminal penceresini yerleştirir: sol-üst piksel konumu ve hücre sayısı. Izgara SİLİNİR.
    pub fn pencere_ayarla(&mut self, ox: usize, oy: usize, sutun: usize, satir: usize) {
        let sutun = sutun.max(20);
        let mut satir = satir.max(5);
        if sutun * satir > MAX_HUCRE {
            satir = MAX_HUCRE / sutun;
        }
        let tum: &'static mut [u32; MAX_HUCRE] = unsafe { &mut *core::ptr::addr_of_mut!(HUCRELER) };
        self.hucre = &mut tum[..sutun * satir];
        self.hucre.fill(b' ' as u32);
        let tum2: &'static mut [u32; MAX_HUCRE] = unsafe { &mut *core::ptr::addr_of_mut!(EKRANDA) };
        self.ekranda = &mut tum2[..sutun * satir];
        self.ekranda.fill(u32::MAX);
        self.sutun = sutun;
        self.satir = satir;
        self.ox = ox;
        self.oy = oy;
        self.masa = true;
        self.cx = 0;
        self.cy = 0;
        self.kaydirma = 0;
        self.dolu = false;
        self.imlec_acik = false;
        self.gecmis.clear();
    }

    /// Masaüstünü/açılış ekranını bırakıp tam ekran metin kipine döner (panik, açılış sorunu, kapanış).
    pub fn acil_metin_kipi(&mut self) {
        let (w, h) = (self.bilgi.width, self.bilgi.height);
        let sutun = (w.saturating_sub(2 * KENAR) / self.hucre_g).max(1);
        let satir = (h.saturating_sub(2 * KENAR) / self.hucre_y).max(1);
        self.pencere_ayarla(KENAR, KENAR, sutun, satir);
        self.masa = false;
        self.ortu_sayisi = 0;
        self.cizim_kapali = false;
        self.fare_acik = false;
        self.fare_gorunur = false;
        self.sabit = false;
        self.erteleme = 0;
        self.temizle_tampon();
        self.ekranda.fill(b' ' as u32);
        self.sun();
    }

    fn temizle_tampon(&mut self) {
        match self.arka.as_deref_mut() {
            Some(a) => a.fill(0),
            None => self.fb.fill(0),
        }
        self.kirli.ekle(0, 0, self.bilgi.width, self.bilgi.height);
    }

    pub fn ortu_ayarla(&mut self, dikdortgenler: &[(usize, usize, usize, usize)]) {
        self.ortu_sayisi = dikdortgenler.len().min(EN_COK_ORTU);
        self.ortu[..self.ortu_sayisi].copy_from_slice(&dikdortgenler[..self.ortu_sayisi]);
    }

    pub fn pencere_konumu(&self) -> (usize, usize) {
        (self.ox, self.oy)
    }

    pub fn pencere_tasi(&mut self, ox: usize, oy: usize) {
        self.ox = ox;
        self.oy = oy;
    }

    /// Terminal hücrelerinin tamamını yeniden çizer (arka plan değiştiyse).
    pub fn hucreleri_yeniden_ciz(&mut self) {
        self.basla();
        self.ekranda.fill(u32::MAX);
        self.imlec_acik = false;
        self.tum_ciz();
        self.bitir();
    }

    pub fn fare_ac(&mut self, x: usize, y: usize) {
        self.basla();
        self.fare_sil();
        self.fare_acik = true;
        self.fare_x = x;
        self.fare_y = y;
        self.fare_ciz();
        self.bitir();
    }

    pub fn fare_konum(&self) -> (usize, usize) {
        (self.fare_x, self.fare_y)
    }

    /// Altındaki piksel kaydı geçersizse (arka plan yeniden çizildi) çağrılır: eski kaydı geri YAZMADAN unut.
    pub fn fare_unut(&mut self) {
        self.fare_gorunur = false;
    }

    pub fn fare_tasi(&mut self, x: usize, y: usize) {
        self.basla();
        self.fare_tasi_ic(x, y);
        self.bitir();
    }

    fn fare_tasi_ic(&mut self, x: usize, y: usize) {
        if !self.fare_acik {
            return;
        }
        self.fare_sil();
        self.fare_x = x.min(self.bilgi.width.saturating_sub(1));
        self.fare_y = y.min(self.bilgi.height.saturating_sub(1));
        self.fare_ciz();
    }

    pub fn fare_ciz(&mut self) {
        self.basla();
        self.fare_ciz_ic();
        self.bitir();
    }

    fn fare_ciz_ic(&mut self) {
        if !self.fare_acik || self.fare_gorunur {
            return;
        }
        let o = self.olcek;
        let (w, h) = (self.bilgi.width, self.bilgi.height);
        let (fx, fy) = (self.fare_x, self.fare_y);
        let tampon: &mut [u8] = match self.arka.as_deref_mut() {
            Some(a) => a,
            None => self.fb,
        };
        let mut t = Tuval { tampon, bilgi: self.bilgi, kirli: &mut self.kirli };
        for dy in 0..IMLEC_Y * o {
            for dx in 0..IMLEC_G * o {
                let (px, py) = (fx + dx, fy + dy);
                if px >= w || py >= h {
                    continue;
                }
                let (kapsama, renk) = imlec_pikseli(dx, dy, o);
                if kapsama == 0 {
                    continue;
                }
                let alttaki = t.oku(px, py);
                self.fare_kayit[dy * 24 + dx] = alttaki;
                t.nokta(px, py, karistir(alttaki, renk, kapsama * 255 / 16));
            }
        }
        self.fare_gorunur = true;
    }

    pub fn fare_sil(&mut self) {
        self.basla();
        self.fare_sil_ic();
        self.bitir();
    }

    fn fare_sil_ic(&mut self) {
        if !self.fare_gorunur {
            return;
        }
        let o = self.olcek;
        let (w, h) = (self.bilgi.width, self.bilgi.height);
        let (fx, fy) = (self.fare_x, self.fare_y);
        let tampon: &mut [u8] = match self.arka.as_deref_mut() {
            Some(a) => a,
            None => self.fb,
        };
        let mut t = Tuval { tampon, bilgi: self.bilgi, kirli: &mut self.kirli };
        for dy in 0..IMLEC_Y * o {
            for dx in 0..IMLEC_G * o {
                let (px, py) = (fx + dx, fy + dy);
                if px >= w || py >= h || imlec_pikseli(dx, dy, o).0 == 0 {
                    continue;
                }
                t.nokta(px, py, self.fare_kayit[dy * 24 + dx]);
            }
        }
        self.fare_gorunur = false;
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
        self.basla();
        self.dolu = false;
        self.kaydirma = 0;
        self.hucre.fill(b' ' as u32);
        self.cx = 0;
        self.cy = 0;
        if !self.masa {
            self.fare_gorunur = false;
            self.temizle_tampon();
            self.ekranda.fill(b' ' as u32);
        } else {
            // masaüstü penceresi: yalnızca terminal alanı silinir
            self.ekranda.fill(u32::MAX);
            self.tum_ciz();
        }
        self.imlec_acik = false;
        self.imlec_ciz();
        self.fare_ciz();
        self.bitir();
    }

    /// Geri kaydırma: `delta` > 0 yukarı (eskiye) gider, < 0 aşağı (yeniye).
    pub fn kaydir(&mut self, delta: isize) {
        self.basla();
        self.kaydir_ic(delta);
        self.bitir();
    }

    fn kaydir_ic(&mut self, delta: isize) {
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
        self.basla();
        if self.kaydirma != 0 {
            self.kaydirma = 0;
            self.tum_ciz();
        }
        self.imlec_sil();
        for c in s.chars() {
            self.karakter(c);
        }
        self.imlec_ciz();
        self.bitir();
        Ok(())
    }
}
