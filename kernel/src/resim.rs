//! Güvenilmeyen PNG/JPEG verisini çözüp sayfaya sığacak boyuta küçültür. Çözücüler: `zune-png`, `zune-jpeg`.
//! Sınırlar, bozuk ya da kötü niyetli bir resmin belleği tüketmesini engeller: girdi ≤ 1 MB, ≤ 1 milyon piksel ve
//! yığında yeterli boş yer. Çözücüdeki bir panik çekirdeği durdurur; bu yüzden açılışta fuzz sınamasından geçer.
//! GIF, WebP, SVG desteklenmez.
use alloc::vec::Vec;
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;

pub const EN_COK_BAYT: usize = 1024 * 1024;
const EN_COK_PIKSEL: usize = 1_000_000;
const EN_COK_KENAR: usize = 4096;
/// Sayfadaki resim kutusu (piksel, 1x ölçekte).
pub const KUTU_G: usize = 600;
pub const KUTU_Y: usize = 200;

pub struct Resim {
    pub g: usize,
    pub y: usize,
    /// g*y*3 bayt, kırmızı-yeşil-mavi.
    pub rgb: Vec<u8>,
}

fn sigar(g: usize, y: usize) -> bool {
    let bos = crate::bellek::yigin_kullanim().1;
    g > 0 && y > 0 && g <= EN_COK_KENAR && y <= EN_COK_KENAR && g * y <= EN_COK_PIKSEL && bos > g * y * 10 + 2 * 1024 * 1024
}

fn secenekler() -> DecoderOptions {
    DecoderOptions::default().set_max_width(EN_COK_KENAR).set_max_height(EN_COK_KENAR)
}

/// `zemin`: saydam piksellerin karışacağı sayfa rengi (0xRRGGBB).
pub fn coz(veri: &[u8], zemin: u32) -> Option<Resim> {
    if veri.len() > EN_COK_BAYT {
        return None;
    }
    let (g, y, pikseller) = if veri.starts_with(&[0x89, b'P', b'N', b'G']) {
        let mut c = zune_png::PngDecoder::new_with_options(ZCursor::new(veri), secenekler().png_set_strip_to_8bit(true));
        c.decode_headers().ok()?;
        let (g, y) = c.dimensions()?;
        if !sigar(g, y) {
            return None;
        }
        (g, y, c.decode_raw().ok()?)
    } else if veri.starts_with(&[0xFF, 0xD8]) {
        let mut c = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(veri), secenekler().jpeg_set_out_colorspace(ColorSpace::RGB));
        c.decode_headers().ok()?;
        let bilgi = c.info()?;
        let (g, y) = (bilgi.width as usize, bilgi.height as usize);
        if !sigar(g, y) {
            return None;
        }
        (g, y, c.decode().ok()?)
    } else {
        return None;
    };
    kucult(g, y, &pikseller, zemin)
}

/// En boy oranını koruyarak kutuya sığdırır (alan ortalaması); büyütmez.
fn kucult(g: usize, y: usize, p: &[u8], zemin: u32) -> Option<Resim> {
    let kanal = p.len() / (g * y);
    if !(1..=4).contains(&kanal) || p.len() != g * y * kanal {
        return None;
    }
    let (mut hg, mut hy) = (g, y);
    if hg > KUTU_G {
        hy = (hy * KUTU_G / hg).max(1);
        hg = KUTU_G;
    }
    if hy > KUTU_Y {
        hg = (hg * KUTU_Y / hy).max(1);
        hy = KUTU_Y;
    }
    let z = [(zemin >> 16) as u8, (zemin >> 8) as u8, zemin as u8];
    let mut rgb = Vec::with_capacity(hg * hy * 3);
    for j in 0..hy {
        let (y0, y1) = (j * y / hy, ((j + 1) * y / hy).max(j * y / hy + 1));
        for i in 0..hg {
            let (x0, x1) = (i * g / hg, ((i + 1) * g / hg).max(i * g / hg + 1));
            // hedef pikselin kapladığı kaynak alanının ortalaması (saydamlık zemine karıştırılarak)
            let mut t = [0u64; 3];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let k = &p[(sy * g + sx) * kanal..][..kanal];
                    let (renk, a) = match kanal {
                        1 => ([k[0], k[0], k[0]], 255),
                        2 => ([k[0], k[0], k[0]], k[1]),
                        3 => ([k[0], k[1], k[2]], 255),
                        _ => ([k[0], k[1], k[2]], k[3]),
                    };
                    for c in 0..3 {
                        t[c] += ((renk[c] as u32 * a as u32 + z[c] as u32 * (255 - a as u32)) / 255) as u64;
                    }
                }
            }
            let n = ((x1 - x0) * (y1 - y0)) as u64;
            for c in t {
                rgb.push((c / n) as u8);
            }
        }
    }
    Some(Resim { g: hg, y: hy, rgb })
}
