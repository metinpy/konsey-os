//! Video oynatma: MP4 kabı (klasik ve parçalı) + H.264 görüntü (`rusty_h264-decoder`) + AAC ses (`vendor/aac`).
//! Dosyanın baytları çağırandadır ve İNDİKÇE büyüyebilir: ayrıştırıcı eksik yerde "bekle" der.
//! Girdi ağdan gelir ve güvenilmezdir: her okuma sınır denetimlidir, boyut ve kare sayısı sınırlıdır.
//! Bu dosya çekirdeğe bağımlı değildir (masaüstü bilgisayarda da sınanabilir).
use alloc::vec::Vec;
use rusty_aac::{parse_audio_specific_config, AacDecoder};
pub use rusty_h264_common::types::YuvFrame;
use rusty_h264_common::nal::{emulation_unprevent, split_annex_b};
use rusty_h264_decoder::{Decoder, Sps};

/// Kabul edilen en büyük kare (yığın belleği sınırlı).
const EN_COK_G: usize = 1920;
const EN_COK_Y: usize = 1088;
const EN_COK_ORNEK: usize = 200_000;
/// Gösterim sırasına dizmek için bekletilen kare sayısı (B kareleri çözülme sırasında öne gelir).
const DIZME: usize = 4;
/// Ses çıkışının örnekleme hızı (kaynak farklıysa dönüştürülür).
pub const SES_HZ: u32 = 48_000;
const BOZUK: &str = "bozuk ya da eksik MP4";

struct Ornek {
    ofset: usize,
    boy: usize,
    /// Gösterim zamanı (milisaniye).
    pts: u64,
}

/// Dosya açılamadıysa: daha fazla veri mi gerekiyor, yoksa desteklenmiyor mu?
pub enum Acma {
    Eksik,
    Hata(&'static str),
}

impl From<&'static str> for Acma {
    fn from(e: &'static str) -> Self {
        Acma::Hata(e)
    }
}

/// Bir iz (görüntü ya da ses): örnek listesi ve parçalı dosyada okuma durumu.
struct Iz {
    no: u32,
    olcek: u64,
    ornekler: Vec<Ornek>,
    sure_ms: u64,
    /// Parçalı dosya: `trex` varsayılanları, sıradaki çözme zamanı ve ilk gösterim zamanı.
    sure: u32,
    boy: u32,
    zaman: i64,
    ilk_pts: Option<i64>,
}

pub struct Video {
    /// Parçalı (moof) dosyada sıradaki üst düzey kutunun yeri.
    imlec: Option<usize>,
    goruntu: Iz,
    ses: Option<Iz>,
    /// AudioSpecificConfig (AAC ayarı).
    ses_ayar: Vec<u8>,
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

/// Dosyada `ofs`'taki üst düzey kutu: (tür, başlık boyu, toplam boy). Başlık henüz gelmediyse `None`.
fn ust_kutu(v: &[u8], ofs: usize) -> Option<([u8; 4], usize, usize)> {
    let mut boy = be(v, ofs, 4)? as usize;
    let tur: [u8; 4] = v.get(ofs + 4..ofs + 8)?.try_into().ok()?;
    let mut bas = 8;
    if boy == 1 {
        boy = usize::try_from(be(v, ofs.checked_add(8)?, 8)?).ok()?;
        bas = 16;
    }
    // boy 0 ("dosya sonuna kadar") ve bozuk boylar desteklenmez
    (boy >= bas && ofs.checked_add(boy).is_some()).then_some((tur, bas, boy))
}

/// Veri bir MP4 dosyasına benziyor mu?
pub fn mp4_mu(veri: &[u8]) -> bool {
    veri.get(4..8) == Some(b"ftyp")
}

/// `esds` içinden AudioSpecificConfig baytları: ES tanımlayıcısı (3) → çözücü ayarı (4) → özel bilgi (5).
fn esds_ayari(esds: &[u8]) -> Option<&[u8]> {
    let mut o = 4usize; // sürüm ve bayraklar
    loop {
        let etiket = *esds.get(o)?;
        o += 1;
        let mut boy = 0usize;
        for _ in 0..4 {
            let b = *esds.get(o)?;
            o += 1;
            boy = boy << 7 | (b & 0x7F) as usize;
            if b & 0x80 == 0 {
                break;
            }
        }
        match etiket {
            3 => {
                let bayrak = *esds.get(o + 2)?;
                o += 3;
                if bayrak & 0x80 != 0 {
                    o += 2;
                }
                if bayrak & 0x40 != 0 {
                    o += 1 + *esds.get(o)? as usize;
                }
                if bayrak & 0x20 != 0 {
                    o += 2;
                }
            }
            4 => {
                if !matches!(*esds.get(o)?, 0x40 | 0x66..=0x68) {
                    return None; // AAC değil
                }
                o += 13;
            }
            5 => return esds.get(o..o.checked_add(boy)?),
            _ => o = o.checked_add(boy)?,
        }
    }
}

/// Klasik (parçasız) dosyada örnek tablosu: (örnekler, toplam süre ms).
fn duz_tablo(stbl: &[u8], olcek: u64) -> Result<(Vec<Ornek>, u64), &'static str> {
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
            konumlar.push((ofs, boy));
            ofs = ofs.checked_add(boy).ok_or(BOZUK)?;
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
    let ornekler = konumlar
        .iter()
        .zip(&zaman)
        .map(|(&(ofset, boy), &z)| Ornek { ofset, boy, pts: ms(z.saturating_sub(ilk)) })
        .collect();
    Ok((ornekler, ms(t)))
}

/// `trak` içinden iz bilgisi (örneksiz) ve `stbl`.
fn iz_ac<'a>(trak: &'a [u8]) -> Result<(Iz, &'a [u8]), &'static str> {
    let mdia = kutu(trak, b"mdia").ok_or(BOZUK)?;
    let mdhd = kutu(mdia, b"mdhd").ok_or(BOZUK)?;
    let olcek = if mdhd.first() == Some(&1) { be(mdhd, 20, 4) } else { be(mdhd, 12, 4) }.filter(|&o| o > 0).ok_or(BOZUK)?;
    let tkhd = kutu(trak, b"tkhd").ok_or(BOZUK)?;
    let no = if tkhd.first() == Some(&1) { be(tkhd, 20, 4) } else { be(tkhd, 12, 4) }.ok_or(BOZUK)? as u32;
    let stbl = kutu(mdia, b"minf").and_then(|m| kutu(m, b"stbl")).ok_or(BOZUK)?;
    Ok((Iz { no, olcek, ornekler: Vec::new(), sure_ms: 0, sure: 0, boy: 0, zaman: 0, ilk_pts: None }, stbl))
}

fn iz_turu<'a>(moov: &'a [u8], tur: &'a [u8; 4]) -> Option<&'a [u8]> {
    kutular(moov, b"trak").find(|t| kutu(t, b"mdia").and_then(|m| kutu(m, b"hdlr")).and_then(|h| h.get(8..12)) == Some(tur.as_slice()))
}

/// Ses izi: yalnızca AAC (`mp4a`), tek ya da iki kanal. Desteklenmeyen ses varsa video sessiz oynar.
fn ses_izi(moov: &[u8]) -> Option<(Iz, &[u8], Vec<u8>)> {
    let (iz, stbl) = iz_ac(iz_turu(moov, b"soun")?).ok()?;
    let stsd = kutu(stbl, b"stsd")?.get(8..)?;
    let mp4a = kutu(stsd, b"mp4a")?;
    if be(mp4a, 8, 2)? != 0 {
        return None;
    }
    let ayar = esds_ayari(kutu(mp4a.get(28..)?, b"esds")?)?;
    let c = parse_audio_specific_config(ayar).ok()?;
    if !(1..=2).contains(&c.channels) || !(7350..=96_000).contains(&c.sample_rate) {
        return None;
    }
    Some((iz, stbl, ayar.to_vec()))
}

impl Video {
    /// `tam`: dosyanın tamamı `veri` içinde mi.
    pub fn ac(veri: &[u8], tam: bool) -> Result<Video, Acma> {
        let yok = |e: &'static str| if tam { Acma::Hata(e) } else { Acma::Eksik };
        if veri.len() >= 8 && !mp4_mu(veri) {
            return Err(Acma::Hata("MP4 dosyası değil"));
        }
        let mut ofs = 0usize;
        let (moov, moov_sonu) = loop {
            let (tur, bas, boy) = ust_kutu(veri, ofs).ok_or_else(|| yok(BOZUK))?;
            if &tur == b"moov" {
                break (veri.get(ofs + bas..ofs + boy).ok_or_else(|| yok(BOZUK))?, ofs + boy);
            }
            ofs += boy;
        };
        let (mut goruntu, stbl) = iz_ac(iz_turu(moov, b"vide").ok_or("dosyada görüntü izi yok")?)?;

        // stsd: tek giriş, avc1/avc3 + avcC
        let stsd = kutu(stbl, b"stsd").and_then(|s| s.get(8..)).ok_or(BOZUK)?;
        let avc1 = kutu(stsd, b"avc1").or_else(|| kutu(stsd, b"avc3")).ok_or("yalnızca H.264 (avc1) video desteklenir")?;
        let g = be(avc1, 24, 2).ok_or(BOZUK)? as usize;
        let y = be(avc1, 26, 2).ok_or(BOZUK)? as usize;
        if g == 0 || y == 0 || g > EN_COK_G || y > EN_COK_Y {
            return Err(Acma::Hata("video çok büyük (en çok 1920x1080)"));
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
        let (mut ses, ses_stbl, ses_ayar) = match ses_izi(moov) {
            Some((i, s, a)) => (Some(i), Some(s), a),
            None => (None, None, Vec::new()),
        };

        if let Some(mvex) = kutu(moov, b"mvex") {
            for iz in core::iter::once(&mut goruntu).chain(ses.as_mut()) {
                let trex = kutular(mvex, b"trex").find(|t| be(t, 4, 4) == Some(iz.no as u64));
                let varsayilan = |o| trex.and_then(|t| be(t, o, 4)).unwrap_or(0) as u32;
                iz.sure = varsayilan(12);
                iz.boy = varsayilan(16);
            }
            let mut v = Video { imlec: Some(moov_sonu), goruntu, ses, ses_ayar, parametreler, nal_boyu, g, y, sure_ms: 0 };
            v.guncelle(veri)?;
            return Ok(v);
        }

        let (ornekler, sure_ms) = duz_tablo(stbl, goruntu.olcek)?;
        goruntu.ornekler = ornekler;
        if let (Some(iz), Some(s)) = (ses.as_mut(), ses_stbl) {
            match duz_tablo(s, iz.olcek) {
                Ok((o, _)) => iz.ornekler = o,
                Err(_) => ses = None,
            }
        }
        Ok(Video { imlec: None, goruntu, ses, ses_ayar, parametreler, nal_boyu, g, y, sure_ms })
    }

    /// Parçalı dosyada yeni gelen `moof` kutularından örnekleri ekler.
    pub fn guncelle(&mut self, veri: &[u8]) -> Result<(), &'static str> {
        let Some(mut imlec) = self.imlec else { return Ok(()) };
        while let Some((tur, bas, boy)) = ust_kutu(veri, imlec) {
            if &tur == b"moof" {
                let Some(moof) = veri.get(imlec + bas..imlec + boy) else { break };
                parca_oku(moof, &mut self.goruntu, imlec)?;
                if let Some(ses) = self.ses.as_mut() {
                    parca_oku(moof, ses, imlec)?;
                }
                self.sure_ms = self.sure_ms.max(self.goruntu.sure_ms);
            }
            // `mdat` henüz tamamlanmamış olabilir: imleç yine de ötesine geçer, veri gelince okunur
            imlec += boy;
        }
        self.imlec = Some(imlec);
        Ok(())
    }

    pub fn kare_sayisi(&self) -> usize {
        self.goruntu.ornekler.len()
    }

    pub fn sesli(&self) -> bool {
        self.ses.is_some()
    }

    /// Örnek bir IDR karesi mi (çözme buradan başlayabilir).
    fn anahtar_mi(&self, veri: &[u8], i: usize) -> bool {
        let Some(o) = self.goruntu.ornekler.get(i) else { return false };
        let Some(mut v) = o.ofset.checked_add(o.boy).and_then(|s| veri.get(o.ofset..s)) else { return false };
        while let Some(l) = be(v, 0, self.nal_boyu) {
            let son = self.nal_boyu.saturating_add(l as usize);
            let Some(nal) = v.get(self.nal_boyu..son) else { break };
            if nal.first().is_some_and(|b| b & 0x1F == 5) {
                return true;
            }
            v = &v[son..];
        }
        false
    }

    /// `i`. görüntü örneğini Annex-B biçimine çevirir (`bas` ise SPS/PPS öne eklenir). Henüz gelmediyse `false`.
    fn annex_b(&self, veri: &[u8], i: usize, bas: bool, hedef: &mut Vec<u8>) -> bool {
        hedef.clear();
        if bas {
            hedef.extend_from_slice(&self.parametreler);
        }
        let o = &self.goruntu.ornekler[i];
        let Some(mut v) = o.ofset.checked_add(o.boy).and_then(|s| veri.get(o.ofset..s)) else { return false };
        while let Some(l) = be(v, 0, self.nal_boyu) {
            let son = self.nal_boyu.saturating_add(l as usize);
            let Some(nal) = v.get(self.nal_boyu..son) else { break };
            hedef.extend_from_slice(&[0, 0, 0, 1]);
            hedef.extend_from_slice(nal);
            v = &v[son..];
        }
        true
    }
}

/// Bir `moof` içindeki `iz` izinin örneklerini listeye ekler. `moof_yeri`: kutunun dosyadaki başlangıcı.
fn parca_oku(moof: &[u8], iz: &mut Iz, moof_yeri: usize) -> Result<(), &'static str> {
    const BOZUK: &str = "bozuk MP4 parçası";
    for traf in kutular(moof, b"traf") {
        let tfhd = kutu(traf, b"tfhd").ok_or(BOZUK)?;
        let bayrak = be(tfhd, 0, 4).ok_or(BOZUK)? & 0xFF_FFFF;
        if be(tfhd, 4, 4) != Some(iz.no as u64) {
            continue;
        }
        let mut o = 8;
        let mut taban = moof_yeri as u64;
        if bayrak & 0x01 != 0 {
            taban = be(tfhd, o, 8).ok_or(BOZUK)?;
            o += 8;
        }
        if bayrak & 0x02 != 0 {
            o += 4;
        }
        let mut sure = iz.sure;
        let mut vboy = iz.boy;
        if bayrak & 0x08 != 0 {
            sure = be(tfhd, o, 4).ok_or(BOZUK)? as u32;
            o += 4;
        }
        if bayrak & 0x10 != 0 {
            vboy = be(tfhd, o, 4).ok_or(BOZUK)? as u32;
        }
        if let Some(tfdt) = kutu(traf, b"tfdt") {
            iz.zaman = if tfdt.first() == Some(&1) { be(tfdt, 4, 8) } else { be(tfdt, 4, 4) }.ok_or(BOZUK)? as i64;
        }
        let mut konum = taban;
        for trun in kutular(traf, b"trun") {
            let tb = be(trun, 0, 4).ok_or(BOZUK)? & 0xFF_FFFF;
            let adet = be(trun, 4, 4).ok_or(BOZUK)? as usize;
            if adet > EN_COK_ORNEK - iz.ornekler.len().min(EN_COK_ORNEK) {
                return Err("video çok uzun");
            }
            let mut o = 8;
            if tb & 0x01 != 0 {
                let kayma = be(trun, o, 4).ok_or(BOZUK)? as u32 as i32 as i64;
                konum = taban.checked_add_signed(kayma).ok_or(BOZUK)?;
                o += 4;
            }
            if tb & 0x04 != 0 {
                o += 4;
            }
            for _ in 0..adet {
                let mut al = |var: bool, yoksa: u32| -> Result<u32, &'static str> {
                    if !var {
                        return Ok(yoksa);
                    }
                    let d = be(trun, o, 4).ok_or(BOZUK)? as u32;
                    o += 4;
                    Ok(d)
                };
                let d = al(tb & 0x100 != 0, sure)?;
                let b = al(tb & 0x200 != 0, vboy)? as usize;
                al(tb & 0x400 != 0, 0)?;
                let cto = al(tb & 0x800 != 0, 0)? as i32 as i64;
                let pts = iz.zaman.saturating_add(cto);
                let ilk = *iz.ilk_pts.get_or_insert(pts);
                let ms = (pts.saturating_sub(ilk).max(0) as u64).saturating_mul(1000) / iz.olcek;
                iz.ornekler.push(Ornek { ofset: usize::try_from(konum).map_err(|_| BOZUK)?, boy: b, pts: ms });
                konum = konum.checked_add(b as u64).ok_or(BOZUK)?;
                iz.zaman = iz.zaman.saturating_add(d as i64);
                iz.sure_ms = iz.sure_ms.max(ms + (d as u64).saturating_mul(1000) / iz.olcek);
            }
        }
    }
    Ok(())
}

pub enum Sonraki {
    Kare(u64, YuvFrame),
    /// Sıradaki örnek henüz indirilmedi.
    Bekle,
    Bitti,
}

pub struct Oynatici {
    pub video: Video,
    cozucu: Decoder,
    sira: usize,
    /// Çözücüye verilen ilk örnek (başa SPS/PPS eklenir).
    ilk: usize,
    /// Çözülmüş ama henüz gösterilmemiş kareler (gösterim zamanıyla).
    bekleyen: Vec<(u64, YuvFrame)>,
    tampon: Vec<u8>,
    ses_cozucu: Option<AacDecoder>,
    ses_sira: usize,
    /// Hız dönüştürme: sıradaki çıkış örneğinin kaynaktaki yeri (16 kesir bitli) ve önceki paketin son örneği.
    ses_yer: u64,
    ses_onceki: [i16; 2],
}

fn ses_cozucu(video: &Video) -> Option<AacDecoder> {
    video.ses.as_ref()?;
    AacDecoder::with_config_bytes(&video.ses_ayar).ok()
}

impl Oynatici {
    pub fn yeni(video: Video) -> Self {
        let ses = ses_cozucu(&video);
        Oynatici { video, cozucu: Decoder::new(), sira: 0, ilk: 0, bekleyen: Vec::new(), tampon: Vec::new(), ses_cozucu: ses, ses_sira: 0, ses_yer: 0, ses_onceki: [0; 2] }
    }

    /// Başa sar.
    pub fn bastan(&mut self) {
        self.cozucu = Decoder::new();
        self.sira = 0;
        self.ilk = 0;
        self.bekleyen.clear();
        self.ses_cozucu = ses_cozucu(&self.video);
        self.ses_sira = 0;
        self.ses_yer = 0;
        self.ses_onceki = [0; 2];
    }

    /// `hedef_ms` anına atlar ve oynatmanın sürdüreceği anı döndürür. Henüz inmemiş yere atlanmaz: inen son
    /// kareye gidilir. Çözme, hedeften önceki anahtar kareden (IDR) başlar; aradaki kareleri çağıran atlar.
    pub fn atla(&mut self, veri: &[u8], hedef_ms: u64) -> u64 {
        let o = &self.video.goruntu.ornekler;
        let var = |i: &usize| o[*i].ofset.checked_add(o[*i].boy).is_some_and(|s| s <= veri.len());
        let ust = (0..o.len()).rev().find(|i| o[*i].pts <= hedef_ms && var(i)).unwrap_or(0);
        let bas = (0..=ust).rev().find(|&i| self.video.anahtar_mi(veri, i)).unwrap_or(0);
        let an = o.get(ust).map_or(0, |o| o.pts);
        self.bastan();
        self.sira = bas;
        self.ilk = bas;
        if let Some(ses) = self.video.ses.as_ref() {
            self.ses_sira = ses.ornekler.partition_point(|s| s.pts < an);
        }
        an
    }

    /// Sıradaki ses paketini çözüp `pcm`e 48 kHz iki kanallı 16 bit olarak EKLER.
    /// `false`: şimdilik verecek ses yok (bitti, henüz inmedi ya da çözülemiyor).
    pub fn ses_sonraki(&mut self, veri: &[u8], pcm: &mut Vec<i16>) -> bool {
        let (Some(cozucu), Some(iz)) = (self.ses_cozucu.as_mut(), self.video.ses.as_ref()) else { return false };
        let Some(o) = iz.ornekler.get(self.ses_sira) else { return false };
        let Some(paket) = o.ofset.checked_add(o.boy).and_then(|s| veri.get(o.ofset..s)) else { return false };
        self.ses_sira += 1;
        let Ok(ses) = cozucu.decode(paket, None) else { return true };
        let kanal = ses.channels.max(1) as usize;
        let n = ses.samples.len() / kanal;
        if n == 0 || !(7350..=96_000).contains(&ses.sample_rate) {
            return true;
        }
        let cevir = |v: f32| (v * 32_767.0).clamp(-32_768.0, 32_767.0) as i16;
        let ornek = |i: usize| [cevir(ses.samples[i * kanal]), cevir(ses.samples[i * kanal + (kanal - 1).min(1)])];
        // doğrusal hız dönüştürme; 0 numaralı konum önceki paketin son örneğidir
        let adim = ((ses.sample_rate as u64) << 16) / SES_HZ as u64;
        while (self.ses_yer >> 16) < n as u64 {
            let i = (self.ses_yer >> 16) as usize;
            let k = (self.ses_yer & 0xFFFF) as i32;
            let a = if i == 0 { self.ses_onceki } else { ornek(i - 1) };
            let b = ornek(i);
            for c in 0..2 {
                pcm.push((a[c] as i32 + (((b[c] as i32 - a[c] as i32) * (k >> 1)) >> 15)) as i16);
            }
            self.ses_yer += adim;
        }
        self.ses_yer -= (n as u64) << 16;
        self.ses_onceki = ornek(n - 1);
        true
    }

    /// Gösterim sırasındaki sonraki kare. `tam`: dosyanın tamamı geldi mi.
    pub fn sonraki(&mut self, veri: &[u8], tam: bool) -> Result<Sonraki, &'static str> {
        self.video.guncelle(veri)?;
        while self.bekleyen.len() <= DIZME {
            if self.sira >= self.video.goruntu.ornekler.len() || !self.video.annex_b(veri, self.sira, self.sira == self.ilk, &mut self.tampon) {
                if !tam {
                    return Ok(Sonraki::Bekle);
                }
                break; // dosya bitti (ya da yarım kalmış)
            }
            let pts = self.video.goruntu.ornekler[self.sira].pts;
            self.sira += 1;
            // çözücü belleği SPS'teki boyuta göre ayırır: kaptaki boyuta güvenilmez, akıştaki de denetlenir
            for nal in split_annex_b(&self.tampon) {
                if nal.first().map_or(false, |b| b & 0x1F == 7) {
                    let s = Sps::parse(&emulation_unprevent(&nal[1..])).map_err(|_| "bu H.264 türü çözülemedi")?;
                    if s.coded_width() > EN_COK_G || s.coded_height() > EN_COK_Y || s.max_num_ref_frames > 16 {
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
        let Some(i) = self.bekleyen.iter().enumerate().min_by_key(|(_, k)| k.0).map(|(i, _)| i) else { return Ok(Sonraki::Bitti) };
        let (pts, kare) = self.bekleyen.remove(i);
        Ok(Sonraki::Kare(pts, kare))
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
