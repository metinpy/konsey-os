//! Tor bağlantı protokolü CERTS hücresinin doğrulanması (tor-spec "Verifying the identity", cert-spec).
//!
//! Doğrulanan zincir (hepsi sağlanmazsa röle REDDEDİLİR):
//!   RSA kimliği (tür 2, X.509 öz-imzalı)  ->  Ed25519 kimliğine çapraz sertifika (tür 7)
//!   Ed25519 kimliği  ->  imzalama anahtarı (tür 4)  ->  TLS bağlantı sertifikasının SHA-256 özeti (tür 5)
//! Son halka, TLS katmanında gördüğümüz sertifikayı (tls::son_sertifika) röle kimliğine bağlar: bir saldırgan
//! gerçek rölenin sertifikalarını kopyalasa da kendi TLS anahtarıyla bağlanırsa özet uyuşmaz.
//!
//! SINIRLAR (dürüst):
//! - Sertifika geçerlilik süreleri yalnızca SABİT bir "şimdi" değeriyle (tls::SABIT_UNIX_ZAMAN_SN) karşılaştırılır. Gerçek, güvenilir
//!   zaman T4'te imzalı uzlaşıdan öğrenilecek; o zamana kadar süresi dolmuş sertifikalar kaçabilir.
//! - X.509 (tür 2) yalnızca RSA-SHA256 öz-imzası için çözülür; geçerlilik tarihi (notBefore/notAfter) denetlenmez.
//! - Yalnızca Ed25519 kimlikli (tür 2+4+5+7) röleler desteklenir; eski yalnız-RSA (tür 1) röleler reddedilir.
use alloc::vec::Vec;
use ed25519_dalek::{Signature, VerifyingKey};
use rsa::pkcs1::DecodeRsaPublicKey;
use rsa::pkcs1v15::{Signature as RsaImza, VerifyingKey as RsaDogrulayici};
use rsa::signature::hazmat::PrehashVerifier;
use rsa::traits::PublicKeyParts;
use rsa::RsaPublicKey;
use sha1::Sha1;
use sha2::{Digest, Sha256};

#[derive(Debug, PartialEq, Eq)]
pub enum Hata {
    EksikSertifika(&'static str),
    CiftSertifika(u8),
    Bozuk(&'static str),
    ImzaGecersiz(&'static str),
    SuresiDolmus(&'static str),
    TlsSertifikasiEslesmiyor,
    KimlikUyusmuyor,
    DesteklenmeyenAlgoritma,
}

#[derive(Debug, Clone)]
pub struct Kimlik {
    /// RSA kimliğinin parmak izi: DER RSAPublicKey'in SHA-1'i (uzlaşıdaki "identity" alanı).
    pub rsa_parmak_izi: [u8; 20],
    pub ed25519_kimlik: [u8; 32],
}

// ---------------------------------------------------------------- DER

/// (etiket, içerik, kalan, başlık+içerik)
fn tlv(b: &[u8]) -> Option<(u8, &[u8], &[u8], &[u8])> {
    let tag = *b.first()?;
    let l0 = *b.get(1)?;
    let (uzunluk, baslik) = if l0 & 0x80 == 0 {
        (l0 as usize, 2)
    } else {
        let n = (l0 & 0x7F) as usize;
        if n == 0 || n > 3 {
            return None;
        }
        let mut u = 0usize;
        for i in 0..n {
            u = (u << 8) | *b.get(2 + i)? as usize;
        }
        (u, 2 + n)
    };
    let son = baslik.checked_add(uzunluk)?;
    let tum = b.get(..son)?;
    Some((tag, &b[baslik..son], &b[son..], tum))
}

struct X509 {
    tbs: Vec<u8>,
    imza: Vec<u8>,
    rsa_anahtar_der: Vec<u8>,
}

const OID_SHA256_RSA: [u8; 9] = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0b];

fn x509_coz(der: &[u8]) -> Result<X509, Hata> {
    let kotu = Hata::Bozuk("X.509");
    let (t, cert, _, _) = tlv(der).ok_or(Hata::Bozuk("X.509 dış yapı"))?;
    if t != 0x30 {
        return Err(kotu);
    }
    let (t, tbs_icerik, kalan, tbs_tum) = tlv(cert).ok_or(Hata::Bozuk("tbs"))?;
    if t != 0x30 {
        return Err(Hata::Bozuk("tbs etiketi"));
    }
    let (t, alg, kalan, _) = tlv(kalan).ok_or(Hata::Bozuk("imza algoritması"))?;
    if t != 0x30 {
        return Err(Hata::Bozuk("imza algoritması etiketi"));
    }
    let (t, oid, _, _) = tlv(alg).ok_or(Hata::Bozuk("OID"))?;
    if t != 0x06 || oid != OID_SHA256_RSA {
        return Err(Hata::DesteklenmeyenAlgoritma);
    }
    let (t, imza_bs, _, _) = tlv(kalan).ok_or(Hata::Bozuk("imza"))?;
    if t != 0x03 || imza_bs.first() != Some(&0) {
        return Err(Hata::Bozuk("imza bit dizisi"));
    }
    // tbs alanları: [0] sürüm (isteğe bağlı), seri, algoritma, veren, geçerlilik, özne, spki
    let mut p = tbs_icerik;
    let (t, _, r, _) = tlv(p).ok_or(Hata::Bozuk("tbs alanı"))?;
    if t == 0xA0 {
        p = r; // sürüm atlandı
    }
    for _ in 0..5 {
        // seri, algoritma, veren, geçerlilik, özne
        let (_, _, r, _) = tlv(p).ok_or(Hata::Bozuk("tbs alanı"))?;
        p = r;
    }
    let (t, spki, _, _) = tlv(p).ok_or(Hata::Bozuk("spki"))?;
    if t != 0x30 {
        return Err(Hata::Bozuk("spki etiketi"));
    }
    let (_, _, r, _) = tlv(spki).ok_or(Hata::Bozuk("spki algoritması"))?;
    let (t, bs, _, _) = tlv(r).ok_or(Hata::Bozuk("spki anahtarı"))?;
    if t != 0x03 || bs.first() != Some(&0) {
        return Err(Hata::Bozuk("spki bit dizisi"));
    }
    Ok(X509 { tbs: tbs_tum.to_vec(), imza: imza_bs[1..].to_vec(), rsa_anahtar_der: bs[1..].to_vec() })
}

fn rsa_dogrula(anahtar_der: &[u8], ozet: &[u8], imza: &[u8], ne: &'static str) -> Result<(), Hata> {
    let anahtar = RsaPublicKey::from_pkcs1_der(anahtar_der).map_err(|_| Hata::Bozuk("RSA anahtarı"))?;
    let dogrulayici = RsaDogrulayici::<Sha256>::new(anahtar);
    let imza = RsaImza::try_from(imza).map_err(|_| Hata::Bozuk("RSA imza biçimi"))?;
    dogrulayici.verify_prehash(ozet, &imza).map_err(|_| Hata::ImzaGecersiz(ne))
}

/// Tor'un çapraz sertifikası (tür 7) için: SHA-256 özeti DigestInfo sarmalayıcısı OLMADAN, ham PKCS#1 v1.5
/// dolgusuyla imzalanır (tor: crypto_pk_public_checksig_digest). X.509 (tür 2) ise normal sarmalayıcılıdır.
fn rsa_dogrula_ham(anahtar_der: &[u8], ozet: &[u8], imza: &[u8], ne: &'static str) -> Result<(), Hata> {
    let anahtar = RsaPublicKey::from_pkcs1_der(anahtar_der).map_err(|_| Hata::Bozuk("RSA anahtarı"))?;
    let dogrulayici = RsaDogrulayici::<Sha256>::new_unprefixed(anahtar);
    let imza = RsaImza::try_from(imza).map_err(|_| Hata::Bozuk("RSA imza biçimi"))?;
    dogrulayici.verify_prehash(ozet, &imza).map_err(|_| Hata::ImzaGecersiz(ne))
}

// ---------------------------------------------------------------- Ed25519 sertifikaları (cert-spec)

struct EdSertifika<'a> {
    tur: u8,
    bitis_saat: u32,
    anahtar_turu: u8,
    anahtar: [u8; 32],
    imzalayan: Option<[u8; 32]>,
    imzali_kisim: &'a [u8],
    imza: [u8; 64],
}

fn ed_sertifika_coz(b: &[u8]) -> Result<EdSertifika<'_>, Hata> {
    if b.len() < 40 + 64 || b[0] != 1 {
        return Err(Hata::Bozuk("Ed25519 sertifikası başlığı"));
    }
    let n_uzanti = b[39] as usize;
    let mut p = 40usize;
    let mut imzalayan = None;
    for _ in 0..n_uzanti {
        let len = u16::from_be_bytes(b.get(p..p + 2).ok_or(Hata::Bozuk("uzantı"))?.try_into().unwrap()) as usize;
        let tur = *b.get(p + 2).ok_or(Hata::Bozuk("uzantı"))?;
        let bayrak = *b.get(p + 3).ok_or(Hata::Bozuk("uzantı"))?;
        let veri = b.get(p + 4..p + 4 + len).ok_or(Hata::Bozuk("uzantı verisi"))?;
        match tur {
            4 => {
                imzalayan = Some(<[u8; 32]>::try_from(veri).map_err(|_| Hata::Bozuk("imzalayan anahtar uzunluğu"))?);
            }
            _ if bayrak & 1 != 0 => return Err(Hata::Bozuk("bilinmeyen zorunlu uzantı")),
            _ => {}
        }
        p += 4 + len;
    }
    if b.len() != p + 64 {
        return Err(Hata::Bozuk("Ed25519 sertifikası uzunluğu"));
    }
    Ok(EdSertifika {
        tur: b[1],
        bitis_saat: u32::from_be_bytes(b[2..6].try_into().unwrap()),
        anahtar_turu: b[6],
        anahtar: b[7..39].try_into().unwrap(),
        imzalayan,
        imzali_kisim: &b[..p],
        imza: b[p..p + 64].try_into().unwrap(),
    })
}

fn ed_imza_dogrula(anahtar: &[u8; 32], mesaj: &[u8], imza: &[u8; 64], ne: &'static str) -> Result<(), Hata> {
    let vk = VerifyingKey::from_bytes(anahtar).map_err(|_| Hata::Bozuk("Ed25519 anahtarı"))?;
    vk.verify_strict(mesaj, &Signature::from_bytes(imza)).map_err(|_| Hata::ImzaGecersiz(ne))
}

fn bul<'a>(sertifikalar: &'a [(u8, Vec<u8>)], tur: u8, ad: &'static str) -> Result<&'a [u8], Hata> {
    let mut bulunan = sertifikalar.iter().filter(|(t, _)| *t == tur);
    let ilk = bulunan.next().ok_or(Hata::EksikSertifika(ad))?;
    if bulunan.next().is_some() {
        return Err(Hata::CiftSertifika(tur));
    }
    Ok(&ilk.1)
}

/// CERTS hücresinin yükünü (N | {tür, uzunluk(2), sertifika}...) ayrıştırır.
pub fn certs_ayristir(yuk: &[u8]) -> Result<Vec<(u8, Vec<u8>)>, Hata> {
    let n = *yuk.first().ok_or(Hata::Bozuk("CERTS boş"))? as usize;
    let mut p = 1;
    let mut sonuc = Vec::new();
    for _ in 0..n {
        let tur = *yuk.get(p).ok_or(Hata::Bozuk("CERTS girdisi"))?;
        let len = u16::from_be_bytes(yuk.get(p + 1..p + 3).ok_or(Hata::Bozuk("CERTS uzunluğu"))?.try_into().unwrap()) as usize;
        let sert = yuk.get(p + 3..p + 3 + len).ok_or(Hata::Bozuk("CERTS verisi"))?;
        sonuc.push((tur, sert.to_vec()));
        p += 3 + len;
    }
    if p != yuk.len() {
        return Err(Hata::Bozuk("CERTS sonunda fazla bayt"));
    }
    Ok(sonuc)
}

/// Röle kimliğini doğrular. `tls_sertifikasi`: TLS katmanında görülen uç sertifika (DER).
/// `simdi_saat`: epoch'tan beri saat (süre denetimi için). `beklenen_rsa`: uzlaşıdan beklenen RSA parmak izi.
pub fn kimlik_dogrula(
    sertifikalar: &[(u8, Vec<u8>)],
    tls_sertifikasi: &[u8],
    simdi_saat: u32,
    beklenen_rsa: Option<&[u8; 20]>,
) -> Result<Kimlik, Hata> {
    // tür 4: kimlik -> imzalama anahtarı
    let c4 = ed_sertifika_coz(bul(sertifikalar, 4, "tür 4 (Ed25519 imzalama anahtarı)")?)?;
    if c4.tur != 4 || c4.anahtar_turu != 1 {
        return Err(Hata::Bozuk("tür 4 sertifika türü/anahtar türü"));
    }
    let ed_kimlik = c4.imzalayan.ok_or(Hata::Bozuk("tür 4: imzalayan kimlik anahtarı yok"))?;
    ed_imza_dogrula(&ed_kimlik, c4.imzali_kisim, &c4.imza, "tür 4 (kimlik -> imzalama anahtarı)")?;
    if c4.bitis_saat <= simdi_saat {
        return Err(Hata::SuresiDolmus("tür 4"));
    }
    let imzalama_anahtari = c4.anahtar;

    // tür 5: imzalama anahtarı -> TLS sertifikasının SHA-256'sı
    let c5 = ed_sertifika_coz(bul(sertifikalar, 5, "tür 5 (TLS bağlantı sertifikası)")?)?;
    if c5.tur != 5 || c5.anahtar_turu != 3 {
        return Err(Hata::Bozuk("tür 5 sertifika türü/anahtar türü"));
    }
    if let Some(i) = c5.imzalayan {
        if i != imzalama_anahtari {
            return Err(Hata::Bozuk("tür 5: imzalayan anahtar, tür 4'teki imzalama anahtarı değil"));
        }
    }
    ed_imza_dogrula(&imzalama_anahtari, c5.imzali_kisim, &c5.imza, "tür 5 (imzalama anahtarı -> TLS sertifikası)")?;
    if c5.bitis_saat <= simdi_saat {
        return Err(Hata::SuresiDolmus("tür 5"));
    }
    let tls_ozet: [u8; 32] = Sha256::digest(tls_sertifikasi).into();
    if c5.anahtar != tls_ozet {
        return Err(Hata::TlsSertifikasiEslesmiyor);
    }

    // tür 2: RSA kimlik sertifikası (öz-imzalı X.509)
    let x = x509_coz(bul(sertifikalar, 2, "tür 2 (RSA kimliği)")?)?;
    let rsa_anahtar = RsaPublicKey::from_pkcs1_der(&x.rsa_anahtar_der).map_err(|_| Hata::Bozuk("RSA kimlik anahtarı"))?;
    if rsa_anahtar.size() != 128 {
        return Err(Hata::Bozuk("RSA kimlik anahtarı 1024 bit değil"));
    }
    let tbs_ozet: [u8; 32] = Sha256::digest(&x.tbs).into();
    rsa_dogrula(&x.rsa_anahtar_der, &tbs_ozet, &x.imza, "tür 2 (RSA kimlik sertifikası öz-imzası)")?;
    let rsa_parmak_izi: [u8; 20] = <Sha1 as Digest>::digest(&x.rsa_anahtar_der).into();

    // tür 7: RSA kimliği -> Ed25519 kimliği (çapraz sertifika)
    let c7 = bul(sertifikalar, 7, "tür 7 (RSA -> Ed25519 çapraz sertifika)")?;
    if c7.len() < 37 {
        return Err(Hata::Bozuk("tür 7 kısa"));
    }
    let c7_anahtar: [u8; 32] = c7[..32].try_into().unwrap();
    let c7_bitis = u32::from_be_bytes(c7[32..36].try_into().unwrap());
    let imza_uzunluk = c7[36] as usize;
    let c7_imza = c7.get(37..37 + imza_uzunluk).ok_or(Hata::Bozuk("tür 7 imza uzunluğu"))?;
    if c7_anahtar != ed_kimlik {
        return Err(Hata::Bozuk("tür 7: çapraz sertifikadaki Ed25519 anahtarı, tür 4'teki kimlik değil"));
    }
    if c7_bitis <= simdi_saat {
        return Err(Hata::SuresiDolmus("tür 7"));
    }
    let mut h = Sha256::new();
    h.update(b"Tor TLS RSA/Ed25519 cross-certificate");
    h.update(&c7[..36]);
    let c7_ozet: [u8; 32] = h.finalize().into();
    rsa_dogrula_ham(&x.rsa_anahtar_der, &c7_ozet, c7_imza, "tür 7 (RSA kimliği Ed25519 kimliğini onaylıyor)")?;

    if let Some(b) = beklenen_rsa {
        if *b != rsa_parmak_izi {
            return Err(Hata::KimlikUyusmuyor);
        }
    }
    Ok(Kimlik { rsa_parmak_izi, ed25519_kimlik: ed_kimlik })
}
