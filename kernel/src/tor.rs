//! Tor bağlantı protokolü (SARTNAME T2): hücre kodlayıcı/çözücü ve istemci tarafı el sıkışması
//! (VERSIONS -> CERTS, AUTH_CHALLENGE, NETINFO -> kimlik doğrulama -> NETINFO).
//! Yalnızca bağlantı sürümleri 4 ve 5 (4 baytlık devre kimliği) desteklenir.
//! İstemci kimlik doğrulaması (AUTHENTICATE) yapılmaz: istemciler Tor'da kimlik sunmaz.
use crate::tls;
use crate::tls_tor::OzelTls;

/// Tor röle bağlantısının TLS katmanı: gerçek Tor ClientHello düzenini taklit eden özel TLS 1.3 istemcisi.
pub type TorTls = OzelTls<crate::tcpip::Akis>;
use crate::tor_sertifika::{self, Kimlik};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub const HUCRE_YUK: usize = 509;
const KOMUT_PADDING: u8 = 0;
const KOMUT_NETINFO: u8 = 8;
const KOMUT_VERSIONS: u8 = 7;
const KOMUT_VPADDING: u8 = 128;
const KOMUT_CERTS: u8 = 129;
const KOMUT_AUTH_CHALLENGE: u8 = 130;
const DESTEKLENEN: [u16; 2] = [4, 5];

#[derive(Debug)]
pub enum Hata {
    Tls(tls::Hata),
    Sertifika(tor_sertifika::Hata),
    Protokol(&'static str),
    SurumUyusmuyor,
    BeklenmeyenHucre(u8),
    /// Çıkış rölesi akışı reddetti (END sebebi: 1 MISC, 2 RESOLVEFAILED, 3 CONNECTREFUSED, 4 EXITPOLICY, 5 DESTROY, 6 DONE, 7 TIMEOUT...)
    AkisReddedildi(u8),
}

impl From<tls::Hata> for Hata {
    fn from(e: tls::Hata) -> Self {
        Hata::Tls(e)
    }
}

impl From<tor_sertifika::Hata> for Hata {
    fn from(e: tor_sertifika::Hata) -> Self {
        Hata::Sertifika(e)
    }
}

#[derive(Debug, Clone)]
pub struct Hucre {
    pub devre: u32,
    pub komut: u8,
    pub yuk: Vec<u8>,
}

fn degisken_mi(komut: u8) -> bool {
    komut == KOMUT_VERSIONS || komut >= 128
}

/// Hücreyi bayt dizisine çevirir. `devre_boyutu`: 2 (yalnızca VERSIONS el sıkışmasında) veya 4.
pub fn hucre_kodla(h: &Hucre, devre_boyutu: usize) -> Result<Vec<u8>, Hata> {
    let mut b = Vec::with_capacity(devre_boyutu + 3 + h.yuk.len().max(HUCRE_YUK));
    if devre_boyutu == 2 {
        b.extend_from_slice(&(h.devre as u16).to_be_bytes());
    } else {
        b.extend_from_slice(&h.devre.to_be_bytes());
    }
    b.push(h.komut);
    if degisken_mi(h.komut) {
        if h.yuk.len() > u16::MAX as usize {
            return Err(Hata::Protokol("değişken hücre yükü çok büyük"));
        }
        b.extend_from_slice(&(h.yuk.len() as u16).to_be_bytes());
        b.extend_from_slice(&h.yuk);
    } else {
        if h.yuk.len() > HUCRE_YUK {
            return Err(Hata::Protokol("sabit hücre yükü 509 baytı aşıyor"));
        }
        b.extend_from_slice(&h.yuk);
        b.resize(devre_boyutu + 1 + HUCRE_YUK, 0);
    }
    Ok(b)
}

pub struct Baglanti {
    tls: TorTls,
    tampon: Vec<u8>,
    pub surum: u16,
    pub kimlik: Kimlik,
    pub gorulen_adresimiz: Option<[u8; 4]>,
    pub role_zamani: u32,
    /// Doğrulamada kullanılan ham CERTS yükü ve TLS sertifikası (sınamalar için saklanır)
    pub certs_yuku: Vec<u8>,
}

/// Tampondaki ilk tam hücreyi ayırır. `Ok(None)`: daha veri gerekiyor (tampona dokunulmaz).
pub(crate) fn hucre_ayristir(tampon: &mut Vec<u8>, devre_boyutu: usize) -> Result<Option<Hucre>, Hata> {
    if tampon.len() < devre_boyutu + 1 {
        return Ok(None);
    }
    let devre = if devre_boyutu == 2 {
        u16::from_be_bytes([tampon[0], tampon[1]]) as u32
    } else {
        u32::from_be_bytes([tampon[0], tampon[1], tampon[2], tampon[3]])
    };
    let komut = tampon[devre_boyutu];
    let (bas, uzunluk) = if degisken_mi(komut) {
        let Some(l) = tampon.get(devre_boyutu + 1..devre_boyutu + 3) else { return Ok(None) };
        let uzunluk = u16::from_be_bytes([l[0], l[1]]) as usize;
        if uzunluk > 16 * 1024 {
            return Err(Hata::Protokol("değişken hücre çok büyük"));
        }
        (devre_boyutu + 3, uzunluk)
    } else {
        (devre_boyutu + 1, HUCRE_YUK)
    };
    if tampon.len() < bas + uzunluk {
        return Ok(None);
    }
    let yuk = tampon[bas..bas + uzunluk].to_vec();
    tampon.drain(..bas + uzunluk);
    Ok(Some(Hucre { devre, komut, yuk }))
}

async fn hucre_oku(tls: &mut TorTls, tampon: &mut Vec<u8>, devre_boyutu: usize) -> Result<Hucre, Hata> {
    loop {
        if let Some(h) = hucre_ayristir(tampon, devre_boyutu)? {
            return Ok(h);
        }
        let mut parca = [0u8; 2048];
        let k = tls.oku(&mut parca).await?;
        if k == 0 {
            return Err(Hata::Protokol("röle bağlantıyı kapattı"));
        }
        tampon.extend_from_slice(&parca[..k]);
    }
}

/// `tls` üzerinde Tor bağlantı el sıkışmasını yapar ve röle kimliğini doğrular.
/// `role_ip`: bağlandığımız adres (NETINFO'da "karşı tarafın adresi" olarak bildirilir).
/// `beklenen_rsa`: uzlaşıdan beklenen RSA kimlik parmak izi (verilirse uyuşmazlık REDDEDİLİR).
pub async fn baglan(
    mut tls: TorTls,
    role_ip: [u8; 4],
    beklenen_rsa: Option<&[u8; 20]>,
) -> Result<Baglanti, Hata> {
    let tls_sertifikasi = tls::son_sertifika().ok_or(Hata::Protokol("TLS sertifikası kaydedilmedi"))?;

    // 1) VERSIONS gönder
    let mut surumler = Vec::new();
    for s in DESTEKLENEN {
        surumler.extend_from_slice(&s.to_be_bytes());
    }
    let v = Hucre { devre: 0, komut: KOMUT_VERSIONS, yuk: surumler };
    tls.yaz_hepsi(&hucre_kodla(&v, 2)?).await?;

    let mut tampon = Vec::new();
    // 2) karşı tarafın VERSIONS'ı (2 baytlık devre kimliğiyle)
    let rv = hucre_oku(&mut tls, &mut tampon, 2).await?;
    if rv.komut != KOMUT_VERSIONS {
        return Err(Hata::BeklenmeyenHucre(rv.komut));
    }
    let rol_surumleri: Vec<u16> = rv.yuk.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
    let surum = DESTEKLENEN.iter().copied().filter(|s| rol_surumleri.contains(s)).max().ok_or(Hata::SurumUyusmuyor)?;

    // 3) CERTS, AUTH_CHALLENGE, NETINFO (4 baytlık devre kimliğiyle)
    let mut certs_yuku = None;
    let mut netinfo = None;
    for _ in 0..16 {
        let h = hucre_oku(&mut tls, &mut tampon, 4).await?;
        match h.komut {
            KOMUT_CERTS if certs_yuku.is_none() && netinfo.is_none() => certs_yuku = Some(h.yuk),
            KOMUT_AUTH_CHALLENGE => {} // istemci kimlik doğrulaması yapmayacağımız için yok sayılır
            KOMUT_PADDING | KOMUT_VPADDING => {}
            KOMUT_NETINFO => {
                netinfo = Some(h.yuk);
                break;
            }
            k => return Err(Hata::BeklenmeyenHucre(k)),
        }
    }
    let certs_yuku = certs_yuku.ok_or(Hata::Protokol("CERTS hücresi gelmedi"))?;
    let netinfo = netinfo.ok_or(Hata::Protokol("NETINFO gelmedi"))?;

    // 4) kimlik doğrulama (başarısızsa bağlantı kullanılmaz)
    let sertifikalar = tor_sertifika::certs_ayristir(&certs_yuku)?;
    let simdi_saat = (crate::zaman::simdi_unix() / 3600) as u32;
    let kimlik = tor_sertifika::kimlik_dogrula(&sertifikalar, &tls_sertifikasi, simdi_saat, beklenen_rsa)?;

    // 5) NETINFO'yu çözümle
    let role_zamani = u32::from_be_bytes(netinfo.get(0..4).ok_or(Hata::Protokol("NETINFO kısa"))?.try_into().unwrap());
    let tur = *netinfo.get(4).ok_or(Hata::Protokol("NETINFO adres türü"))?;
    let alen = *netinfo.get(5).ok_or(Hata::Protokol("NETINFO adres uzunluğu"))? as usize;
    let adres = netinfo.get(6..6 + alen).ok_or(Hata::Protokol("NETINFO adresi"))?;
    let gorulen = (tur == 4 && alen == 4).then(|| <[u8; 4]>::try_from(adres).unwrap());

    // 6) bizim NETINFO'muz: ZAMAN 0 (istemciler saatlerini bildirmez), karşı adres = bağlandığımız röle, kendi adresimiz yok
    let mut yuk = vec![0u8; 4];
    yuk.extend_from_slice(&[4, 4]);
    yuk.extend_from_slice(&role_ip);
    yuk.push(0); // NMYADDR
    let bizim = Hucre { devre: 0, komut: KOMUT_NETINFO, yuk };
    tls.yaz_hepsi(&hucre_kodla(&bizim, 4)?).await?;

    Ok(Baglanti { tls, tampon, surum, kimlik, gorulen_adresimiz: gorulen, role_zamani, certs_yuku })
}

impl Baglanti {
    /// Doğrulanmış bağlantıda bir hücre gönderir (4 baytlık devre kimliği).
    pub async fn hucre_gonder(&mut self, h: &Hucre) -> Result<(), Hata> {
        let b = hucre_kodla(h, 4)?;
        self.tls.yaz_hepsi(&b).await?;
        Ok(())
    }

    pub async fn hucre_al(&mut self) -> Result<Hucre, Hata> {
        hucre_oku(&mut self.tls, &mut self.tampon, 4).await
    }

    pub async fn kapat(self) {
        self.tls.kapat().await;
    }

    #[allow(dead_code)]
    pub fn tampon_bos(&self) -> bool {
        self.tampon.is_empty()
    }
}

pub fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push(char::from_digit((x >> 4) as u32, 16).unwrap());
        s.push(char::from_digit((x & 15) as u32, 16).unwrap());
    }
    s
}

pub fn hex_coz(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    s.as_bytes()
        .chunks(2)
        .map(|p| Some((char::from(p[0]).to_digit(16)? as u8) << 4 | char::from(p[1]).to_digit(16)? as u8))
        .collect()
}
