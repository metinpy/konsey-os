//! Sessiz video oynatma: MP4 kabı (yalnızca parçasız, H.264 görüntü izi) + H.264 çözücü (`rusty_h264-decoder`).
//! Girdi ağdan gelir ve güvenilmezdir: her okuma sınır denetimlidir, boyut ve kare sayısı sınırlıdır.
//! Bu dosya çekirdeğe bağımlı değildir (masaüstü bilgisayarda da sınanabilir).
use alloc::vec::Vec;
pub use rusty_h264_common::types::YuvFrame;
use rusty_h264_common::nal::{emulation_unprevent, split_annex_b};
use rusty_h264_decoder::{Decoder, Sps};

/// Kabul edilen en büyük kare (yığın belleği sınırlı).
const EN_COK_G: usize = 1280;
const EN_COK_Y: usize = 720;
const EN_COK_ORNEK: usize = 200_000;
/// Gösterim sırasına dizmek için bekletilen kare sayısı (B kareleri çözülme sırasında öne gelir).
const DIZME: usize = 4;

struct Ornek {
    ofset: usize,
    boy: usize,
    /// Gösterim zamanı (milisaniye).
    pts: u64,
}

pub struct Video {
    veri: Vec<u8>,
    ornekler: Vec<Ornek>,
    /// Annex-B biçiminde SPS ve PPS.
    parametreler: Vec<u8>,
    nal_boyu: usize,
    pub g: usize,
    pub y: usize,
    pub sure_ms: u64,
}

fn be(v: &[u8], ofs: usize, boy: usize) -> Option<u64> {
    let p = v.get(ofs..ofs.checked_add(boy)?)?;
    Some(p.iter().fold(0u64, |a, &b| a << 8 | b as u64))
}

/// Bir kutunun çocukları arasında `ad`lı olanların içerikleri.
fn kutular<'a>(v: &'a [u8], ad: &'a [u8; 4]) -> impl Iterator<Item = &'a [u8]> + 'a {
    let mut ofs = 0usize;
    core::iter::from_fn(move || loop {
        let mut boy = be(v, ofs, 4)? as usize;
        let tur = v.get(ofs + 4..ofs + 8)?;
        let mut bas = 8;
        if boy == 1 {
            boy = usize::try_from(be(v, ofs + 8, 8)?).ok()?;
            bas = 16;
        } else if boy == 0 {
            boy = v.len() - ofs;
        }
        if boy < bas {
            return None;
        }
        let son = ofs.checked_add(boy)?;
        let icerik = v.get(ofs + bas..son)?;
        ofs = son;
        if tur == ad {
            return Some(icerik);
        }
    })
}

fn kutu<'a>(v: &'a [u8], ad: &'a [u8; 4]) -> Option<&'a [u8]> {
    kutular(v, ad).next()
}

/// Veri bir MP4 dosyasına benziyor mu?
pub fn mp4_mu(veri: &[u8]) -> bool {
    veri.get(4..8) == Some(b"ftyp")
}

impl Video {
    pub fn ac(veri: Vec<u8>) -> Result<Video, &'static str> {
        const BOZUK: &str = "bozuk ya da eksik MP4";
        let moov = kutu(&veri, b"moov").ok_or(BOZUK)?;
        if kutu(moov, b"mvex").is_some() {
            return Err("parçalı (akış) MP4 henüz desteklenmiyor");
        }
        let mdia = kutular(moov, b"trak")
            .filter_map(|t| kutu(t, b"mdia"))
            .find(|m| kutu(m, b"hdlr").and_then(|h| h.get(8..12)) == Some(b"vide"))
            .ok_or("dosyada görüntü izi yok")?;
        let mdhd = kutu(mdia, b"mdhd").ok_or(BOZUK)?;
        let olcek = if mdhd.first() == Some(&1) { be(mdhd, 20, 4) } else { be(mdhd, 12, 4) }.filter(|&o| o > 0).ok_or(BOZUK)?;
        let stbl = kutu(mdia, b"minf").and_then(|m| kutu(m, b"stbl")).ok_or(BOZUK)?;

        // stsd: tek giriş, avc1/avc3 + avcC
        let stsd = kutu(stbl, b"stsd").and_then(|s| s.get(8..)).ok_or(BOZUK)?;
        let avc1 = kutu(stsd, b"avc1").or_else(|| kutu(stsd, b"avc3")).ok_or("yalnızca H.264 (avc1) video desteklenir")?;
        let g = be(avc1, 24, 2).ok_or(BOZUK)? as usize;
        let y = be(avc1, 26, 2).ok_or(BOZUK)? as usize;
        if g == 0 || y == 0 || g > EN_COK_G || y > EN_COK_Y {
            return Err("video çok büyük (en çok 1280x720)");
        }
        let avcc = avc1.get(78..).and_then(|a| kutu(a, b"avcC")).ok_or(BOZUK)?;
        let nal_boyu = (avcc.get(4).ok_or(BOZUK)? & 3) as usize + 1;
        let mut parametreler = Vec::new();
        let mut o = 5usize;
        for tur in 0..2 {
            let n = *avcc.get(o).ok_or(BOZUK)? as usize & if tur == 0 { 31 } else { 255 };
            o += 1;
            for _ in 0..n {
                let l = be(avcc, o, 2).ok_or(BOZUK)? as usize;
                parametreler.extend_from_slice(&[0, 0, 0, 1]);
                parametreler.extend_from_slice(avcc.get(o + 2..o + 2 + l).ok_or(BOZUK)?);
                o += 2 + l;
            }
        }

        // örnek boyları
        let stsz = kutu(stbl, b"stsz").ok_or(BOZUK)?;
        let sabit = be(stsz, 4, 4).ok_or(BOZUK)? as usize;
        let adet = be(stsz, 8, 4).ok_or(BOZUK)? as usize;
        if adet == 0 || adet > EN_COK_ORNEK {
            return Err("video boş ya da çok uzun");
        }
        let mut boylar = Vec::with_capacity(adet);
        for i in 0..adet {
            boylar.push(if sabit != 0 { sabit } else { be(stsz, 12 + 4 * i, 4).ok_or(BOZUK)? as usize });
        }

        // parça (chunk) konumları ve her parçadaki örnek sayısı
        let (stco, genis) = match kutu(stbl, b"stco") {
            Some(s) => (s, 4),
            None => (kutu(stbl, b"co64").ok_or(BOZUK)?, 8),
        };
        let parca_sayisi = be(stco, 4, 4).ok_or(BOZUK)? as usize;
        let stsc = kutu(stbl, b"stsc").ok_or(BOZUK)?;
        let giris = be(stsc, 4, 4).ok_or(BOZUK)? as usize;
        let mut konumlar = Vec::with_capacity(adet);
        let mut j = 0usize;
        for p in 0..parca_sayisi.min(EN_COK_ORNEK) {
            while j + 1 < giris && be(stsc, 8 + 12 * (j + 1), 4).ok_or(BOZUK)? as usize <= p + 1 {
                j += 1;
            }
            let kac = be(stsc, 8 + 12 * j + 4, 4).ok_or(BOZUK)? as usize;
            let mut ofs = usize::try_from(be(stco, 8 + genis * p, genis).ok_or(BOZUK)?).map_err(|_| BOZUK)?;
            for _ in 0..kac.min(adet - konumlar.len()) {
                let boy = boylar[konumlar.len()];
                if ofs.checked_add(boy).map_or(true, |s| s > veri.len()) {
                    return Err("video verisi eksik (dosya yarım indi)");
                }
                konumlar.push((ofs, boy));
                ofs += boy;
            }
            if konumlar.len() == adet {
                break;
            }
        }
        if konumlar.len() != adet {
            return Err(BOZUK);
        }

        // zamanlar: stts (çözme süresi) + ctts (gösterim kayması)
        let mut zaman = Vec::with_capacity(adet);
        let stts = kutu(stbl, b"stts").ok_or(BOZUK)?;
        let mut t = 0i64;
        for k in 0..be(stts, 4, 4).ok_or(BOZUK)? as usize {
            let n = be(stts, 8 + 8 * k, 4).ok_or(BOZUK)? as usize;
            let d = be(stts, 12 + 8 * k, 4).ok_or(BOZUK)? as i64;
            for _ in 0..n.min(adet - zaman.len()) {
                zaman.push(t);
                t = t.saturating_add(d);
            }
            if zaman.len() == adet {
                break;
            }
        }
        zaman.resize(adet, t);
        if let Some(ctts) = kutu(stbl, b"ctts") {
            let mut i = 0usize;
            for k in 0..be(ctts, 4, 4).ok_or(BOZUK)? as usize {
                let n = be(ctts, 8 + 8 * k, 4).ok_or(BOZUK)? as usize;
                let kayma = be(ctts, 12 + 8 * k, 4).ok_or(BOZUK)? as u32 as i32 as i64;
                for _ in 0..n.min(adet - i) {
                    zaman[i] = zaman[i].saturating_add(kayma);
                    i += 1;
                }
                if i == adet {
                    break;
                }
            }
        }
        let ilk = zaman.iter().copied().min().unwrap_or(0);
        let ms = |z: i64| (z.max(0) as u64).saturating_mul(1000) / olcek;
        let ornekler: Vec<Ornek> = konumlar
            .iter()
            .zip(&zaman)
            .map(|(&(ofset, boy), &z)| Ornek { ofset, boy, pts: ms(z.saturating_sub(ilk)) })
            .collect();
        let sure_ms = ms(t);
        Ok(Video { veri, ornekler, parametreler, nal_boyu, g, y, sure_ms })
    }

    pub fn kare_sayisi(&self) -> usize {
        self.ornekler.len()
    }

    /// `i`. örneği Annex-B biçimine çevirir (ilk örnekte SPS/PPS öne eklenir).
    fn annex_b(&self, i: usize, hedef: &mut Vec<u8>) {
        hedef.clear();
        if i == 0 {
            hedef.extend_from_slice(&self.parametreler);
        }
        let o = &self.ornekler[i];
        let mut v = &self.veri[o.ofset..o.ofset + o.boy];
        while let Some(l) = be(v, 0, self.nal_boyu) {
            let son = self.nal_boyu.saturating_add(l as usize);
            let Some(nal) = v.get(self.nal_boyu..son) else { break };
            hedef.extend_from_slice(&[0, 0, 0, 1]);
            hedef.extend_from_slice(nal);
            v = &v[son..];
        }
    }
}

pub struct Oynatici {
    pub video: Video,
    cozucu: Decoder,
    sira: usize,
    /// Çözülmüş ama henüz gösterilmemiş kareler (gösterim zamanıyla).
    bekleyen: Vec<(u64, YuvFrame)>,
    tampon: Vec<u8>,
}

impl Oynatici {
    pub fn yeni(video: Video) -> Self {
        Oynatici { video, cozucu: Decoder::new(), sira: 0, bekleyen: Vec::new(), tampon: Vec::new() }
    }

    /// Başa sar.
    pub fn bastan(&mut self) {
        self.cozucu = Decoder::new();
        self.sira = 0;
        self.bekleyen.clear();
    }

    /// Gösterim sırasındaki sonraki kare ve zamanı; video bittiyse `None`.
    pub fn sonraki(&mut self) -> Result<Option<(u64, YuvFrame)>, &'static str> {
        while self.bekleyen.len() <= DIZME && self.sira < self.video.ornekler.len() {
            self.video.annex_b(self.sira, &mut self.tampon);
            let pts = self.video.ornekler[self.sira].pts;
            self.sira += 1;
            // çözücü belleği SPS'teki boyuta göre ayırır: kaptaki boyuta güvenilmez, akıştaki de denetlenir
            for nal in split_annex_b(&self.tampon) {
                if nal.first().map_or(false, |b| b & 0x1F == 7) {
                    let s = Sps::parse(&emulation_unprevent(&nal[1..])).map_err(|_| "bu H.264 türü çözülemedi")?;
                    if s.coded_width() > EN_COK_G + 16 || s.coded_height() > EN_COK_Y + 16 || s.max_num_ref_frames > 16 {
                        return Err("video karesi çok büyük");
                    }
                }
            }
            match self.cozucu.decode(&self.tampon) {
                Ok(Some(k)) => {
                    if k.width > EN_COK_G + 16 || k.height > EN_COK_Y + 16 {
                        return Err("video karesi çok büyük");
                    }
                    self.bekleyen.push((pts, k));
                }
                Ok(None) => {}
                Err(_) => return Err("bu H.264 türü çözülemedi"),
            }
        }
        let Some(i) = self.bekleyen.iter().enumerate().min_by_key(|(_, k)| k.0).map(|(i, _)| i) else { return Ok(None) };
        Ok(Some(self.bekleyen.remove(i)))
    }

    /// Gösterilen karenin düzlemlerini sonraki çözme için geri verir.
    pub fn geri_ver(&mut self, kare: YuvFrame) {
        self.cozucu.recycle_frame(kare);
    }
}

/// YUV 4:2:0 (sınırlı aralık) kareyi `hg`x`hy` boyutunda RGB'ye çevirir; parlaklık çift doğrusal örneklenir.
pub fn rgb_yap(k: &YuvFrame, hg: usize, hy: usize, rgb: &mut Vec<u8>) {
    rgb.clear();
    rgb.resize(hg * hy * 3, 0);
    let (g, y) = (k.width, k.height);
    let cg = g.div_ceil(2);
    if g == 0 || y == 0 || hg == 0 || hy == 0 || k.y.len() < g * y || k.u.len() < cg * y.div_ceil(2) || k.v.len() < k.u.len() {
        return;
    }
    // HD kareler BT.709, küçükler BT.601 (16 kesir bitli katsayılar)
    let (kr, kgu, kgv, kb) = if y >= 720 { (117_489, 13_975, 34_925, 138_438) } else { (104_597, 25_675, 53_279, 132_201) };
    let konum = |i: usize, kaynak: usize, hedef: usize| (((2 * i + 1) * kaynak * 128) / hedef).saturating_sub(128).min((kaynak - 1) * 256);
    let sutunlar: Vec<usize> = (0..hg).map(|i| konum(i, g, hg)).collect();
    for (j, satir) in rgb.chunks_exact_mut(hg * 3).enumerate() {
        let v = konum(j, y, hy);
        let (sy, fy) = (v >> 8, (v & 255) as u32);
        let sy2 = (sy + 1).min(y - 1);
        let ust = &k.y[sy * g..(sy + 1) * g];
        let alt = &k.y[sy2 * g..(sy2 + 1) * g];
        let c = (sy / 2) * cg;
        for (p, &u) in satir.chunks_exact_mut(3).zip(&sutunlar) {
            let (sx, fx) = (u >> 8, (u & 255) as u32);
            let sx2 = (sx + 1).min(g - 1);
            let a = ust[sx] as u32 * (256 - fx) + ust[sx2] as u32 * fx;
            let b = alt[sx] as u32 * (256 - fx) + alt[sx2] as u32 * fx;
            let par = (((a * (256 - fy) + b * fy) >> 16) as i32 - 16) * 76_309;
            let cb = k.u[c + sx / 2] as i32 - 128;
            let cr = k.v[c + sx / 2] as i32 - 128;
            let kirp = |d: i32| (d >> 16).clamp(0, 255) as u8;
            p[0] = kirp(par + kr * cr + 32_768);
            p[1] = kirp(par - kgu * cb - kgv * cr + 32_768);
            p[2] = kirp(par + kb * cb + 32_768);
        }
    }
}
