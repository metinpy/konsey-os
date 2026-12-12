//! Tor RÖLE BAĞLANTISI için özel TLS 1.3 istemcisi (SARTNAME: TLS parmak izi).
//!
//! AMAÇ: ağı izleyen taraf, bu istemcinin ilk uçuşunu (ClientHello) gerçek bir Tor istemcisinden (OpenSSL 3.5) AYIRT
//! edememeli. rustls bunu yapamaz (CBC şifreleri yok, uzantı sırasını rastgeleleştirir, ML-KEM yok). Bu modül, gerçek
//! Debian Tor 0.4.9'un yakalanan ClientHello'sunu BAYT BAYT taklit eder: 17 şifre takımı, 12 uzantı aynı sırada,
//! `key_share` içinde X25519MLKEM768 (1216 bayt) + secp256r1 (65 bayt), 32 baytlık session id, Tor'un rastgele SNI kalıbı.
//!
//! GERÇEKTEN UYGULANAN: yalnızca TLS 1.3 (TLS_AES_128_GCM_SHA256, TLS_AES_256_GCM_SHA384, TLS_CHACHA20_POLY1305_SHA256);
//! gruplar X25519MLKEM768, secp256r1 ve (HelloRetryRequest sonrası) x25519. ClientHello'da ilan edilen CBC/RSA/TLS 1.2
//! şifreleri GERÇEKTE UYGULANMAZ (gerçek Tor da TLS 1.3 yapabilen rölelerde 1.3 seçer). Sunucu başka bir şey seçerse
//! bağlantı HATAYLA biter; rustls'a SESSİZCE DÜŞÜLMEZ (ikinci bir parmak izi göndermemek için).
//!
//! Sertifika zinciri doğrulanmaz (Tor kimliği ÜSTTE, CERTS hücresiyle doğrulanır); ama CertificateVerify imzası ve
//! Finished GERÇEKTEN doğrulanır. Uç sertifika `tls::son_sertifika()` ile T2'ye verilir.
//!
//! ÖLÇÜLEN LİMİT: yalnızca ilk uçuşun (ClientHello) bayt düzeni gerçek Tor ile karşılaştırıldı. Sonraki trafik (kayıt
//! boyutları, zamanlama) ve HelloRetryRequest sonrası ikinci ClientHello'nun ince ayrıntıları gerçek Tor ile birebir
//! doğrulanmadı.
use crate::rng;
use crate::tls::{BaytAkisi, Hata};
use aes_gcm::aead::{Aead, KeyInit, Payload};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use hmac::{Hmac, Mac};
use ml_kem::kem::{Decapsulate, Decapsulator, KeyExport};
use ml_kem::{Ciphertext, DecapsulationKey768, MlKem768, Seed};
use sha2::{Digest, Sha256, Sha384};

const SIFRELER: [u16; 17] = [
    0x1301, 0x1303, 0x1302, 0xc02b, 0xc02f, 0xcca9, 0xcca8, 0xc02c, 0xc030, 0xc00a, 0xc009, 0xc013, 0xc014, 0x009c, 0x009d, 0x002f, 0x0035,
];
const IMZALAR: [u16; 26] = [
    0x0905, 0x0906, 0x0904, 0x0403, 0x0503, 0x0603, 0x0807, 0x0808, 0x081a, 0x081b, 0x081c, 0x0809, 0x080a, 0x080b, 0x0804, 0x0805, 0x0806,
    0x0401, 0x0501, 0x0601, 0x0303, 0x0301, 0x0302, 0x0402, 0x0502, 0x0602,
];
const GRUP_MLKEM_X25519: u16 = 0x11ec;
const GRUP_P256: u16 = 0x0017;
const GRUP_X25519: u16 = 0x001d;
const HRR_RASTGELE: [u8; 32] = [
    0xcf, 0x21, 0xad, 0x74, 0xe5, 0x9a, 0x61, 0x11, 0xbe, 0x1d, 0x8c, 0x02, 0x1e, 0x65, 0xb8, 0x91, 0xc2, 0xa2, 0x11, 0x16, 0x7a, 0xbb, 0x8c, 0x5e,
    0x07, 0x9e, 0x09, 0xe2, 0xc8, 0xa8, 0x33, 0x9c,
];

fn protokol<T>(m: &'static str) -> Result<T, Hata> {
    Err(Hata::Yapilandirma(m))
}

// ---------------------------------------------------------------- özet / HKDF

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ozet {
    S256,
    S384,
}

impl Ozet {
    fn uzunluk(self) -> usize {
        match self {
            Ozet::S256 => 32,
            Ozet::S384 => 48,
        }
    }
    fn ozet(self, v: &[u8]) -> Vec<u8> {
        match self {
            Ozet::S256 => Sha256::digest(v).to_vec(),
            Ozet::S384 => Sha384::digest(v).to_vec(),
        }
    }
    fn hmac(self, anahtar: &[u8], v: &[u8]) -> Vec<u8> {
        match self {
            Ozet::S256 => {
                let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(anahtar).expect("HMAC anahtarı");
                m.update(v);
                m.finalize().into_bytes().to_vec()
            }
            Ozet::S384 => {
                let mut m = <Hmac<Sha384> as KeyInit>::new_from_slice(anahtar).expect("HMAC anahtarı");
                m.update(v);
                m.finalize().into_bytes().to_vec()
            }
        }
    }
}

fn hkdf_cikar(o: Ozet, tuz: &[u8], ikm: &[u8]) -> Vec<u8> {
    let tuz = if tuz.is_empty() { vec![0u8; o.uzunluk()] } else { tuz.to_vec() };
    o.hmac(&tuz, ikm)
}

fn hkdf_genislet(o: Ozet, prk: &[u8], bilgi: &[u8], uzunluk: usize) -> Vec<u8> {
    let mut cikti = Vec::with_capacity(uzunluk + o.uzunluk());
    let mut onceki: Vec<u8> = Vec::new();
    let mut sayac = 1u8;
    while cikti.len() < uzunluk {
        let mut girdi = onceki.clone();
        girdi.extend_from_slice(bilgi);
        girdi.push(sayac);
        onceki = o.hmac(prk, &girdi);
        cikti.extend_from_slice(&onceki);
        sayac += 1;
    }
    cikti.truncate(uzunluk);
    cikti
}

fn hkdf_etiket(o: Ozet, gizli: &[u8], etiket: &str, baglam: &[u8], uzunluk: usize) -> Vec<u8> {
    let mut bilgi = Vec::new();
    bilgi.extend_from_slice(&(uzunluk as u16).to_be_bytes());
    bilgi.push((6 + etiket.len()) as u8);
    bilgi.extend_from_slice(b"tls13 ");
    bilgi.extend_from_slice(etiket.as_bytes());
    bilgi.push(baglam.len() as u8);
    bilgi.extend_from_slice(baglam);
    hkdf_genislet(o, gizli, &bilgi, uzunluk)
}

fn turet(o: Ozet, gizli: &[u8], etiket: &str, dokum: &[u8]) -> Vec<u8> {
    hkdf_etiket(o, gizli, etiket, dokum, o.uzunluk())
}

// ---------------------------------------------------------------- AEAD kayıt katmanı

enum Sifre {
    A128(aes_gcm::Aes128Gcm),
    A256(aes_gcm::Aes256Gcm),
    Cha(chacha20poly1305::ChaCha20Poly1305),
}

impl Sifre {
    fn yeni(takim: u16, anahtar: &[u8]) -> Option<Sifre> {
        match takim {
            0x1301 => aes_gcm::Aes128Gcm::new_from_slice(anahtar).ok().map(Sifre::A128),
            0x1302 => aes_gcm::Aes256Gcm::new_from_slice(anahtar).ok().map(Sifre::A256),
            0x1303 => chacha20poly1305::ChaCha20Poly1305::new_from_slice(anahtar).ok().map(Sifre::Cha),
            _ => None,
        }
    }

    fn kapat(&self, nonce: &[u8; 12], aad: &[u8], duz: &[u8]) -> Vec<u8> {
        let yuk = Payload { msg: duz, aad };
        match self {
            Sifre::A128(c) => c.encrypt(&(*nonce).into(), yuk).expect("AES-128-GCM"),
            Sifre::A256(c) => c.encrypt(&(*nonce).into(), yuk).expect("AES-256-GCM"),
            Sifre::Cha(c) => c.encrypt(&(*nonce).into(), yuk).expect("ChaCha20-Poly1305"),
        }
    }

    fn ac(&self, nonce: &[u8; 12], aad: &[u8], sifreli: &[u8]) -> Option<Vec<u8>> {
        let yuk = Payload { msg: sifreli, aad };
        match self {
            Sifre::A128(c) => c.decrypt(&(*nonce).into(), yuk).ok(),
            Sifre::A256(c) => c.decrypt(&(*nonce).into(), yuk).ok(),
            Sifre::Cha(c) => c.decrypt(&(*nonce).into(), yuk).ok(),
        }
    }
}

struct Yon {
    sifre: Sifre,
    iv: [u8; 12],
    sira: u64,
    gizli: Vec<u8>, // trafik sırrı (KeyUpdate için)
    takim: u16,
    ozet: Ozet,
}

fn anahtar_uzunlugu(takim: u16) -> usize {
    if takim == 0x1301 {
        16
    } else {
        32
    }
}

impl Yon {
    fn kur(ozet: Ozet, takim: u16, gizli: &[u8]) -> Option<Yon> {
        let anahtar = hkdf_etiket(ozet, gizli, "key", &[], anahtar_uzunlugu(takim));
        let iv: [u8; 12] = hkdf_etiket(ozet, gizli, "iv", &[], 12).try_into().ok()?;
        Some(Yon { sifre: Sifre::yeni(takim, &anahtar)?, iv, sira: 0, gizli: gizli.to_vec(), takim, ozet })
    }

    fn nonce(&self) -> [u8; 12] {
        let mut n = self.iv;
        for (i, b) in self.sira.to_be_bytes().iter().enumerate() {
            n[4 + i] ^= b;
        }
        n
    }

    /// İç içerik türüyle bir kaydı şifreler ve TAM TLS kaydını (başlık dahil) döndürür.
    fn kayit_yap(&mut self, tur: u8, veri: &[u8]) -> Vec<u8> {
        let mut ic = veri.to_vec();
        ic.push(tur);
        let uz = (ic.len() + 16) as u16;
        let baslik = [0x17, 0x03, 0x03, (uz >> 8) as u8, uz as u8];
        let sifreli = self.sifre.kapat(&self.nonce(), &baslik, &ic);
        self.sira += 1;
        let mut kayit = baslik.to_vec();
        kayit.extend_from_slice(&sifreli);
        kayit
    }

    /// Şifreli kaydı çözer: (iç içerik türü, veri).
    fn kayit_coz(&mut self, baslik: &[u8; 5], govde: &[u8]) -> Result<(u8, Vec<u8>), Hata> {
        let mut duz = match self.sifre.ac(&self.nonce(), baslik, govde) {
            Some(d) => d,
            None => return protokol("TLS kaydı çözülemedi (AEAD doğrulaması başarısız)"),
        };
        self.sira += 1;
        // sondaki sıfır dolgusunu at; son sıfır olmayan bayt iç içerik türüdür
        while duz.last() == Some(&0) {
            duz.pop();
        }
        let tur = match duz.pop() {
            Some(t) => t,
            None => return protokol("boş TLS iç kaydı"),
        };
        Ok((tur, duz))
    }

    /// RFC 8446 7.2: sonraki trafik sırrı ve anahtarları.
    fn anahtar_guncelle(&mut self) -> Option<()> {
        let yeni = hkdf_etiket(self.ozet, &self.gizli, "traffic upd", &[], self.ozet.uzunluk());
        let k = Yon::kur(self.ozet, self.takim, &yeni)?;
        *self = k;
        Some(())
    }
}

// ---------------------------------------------------------------- ClientHello

struct Gizli {
    x25519: [u8; 32],
    x25519_acik: [u8; 32],
    mlkem: DecapsulationKey768,
    mlkem_acik: Vec<u8>,
    p256: p256::SecretKey,
    p256_acik: Vec<u8>,
}

impl Gizli {
    fn uret() -> Gizli {
        let mut x = [0u8; 32];
        rng::doldur(&mut x);
        let mut tohum = [0u8; 64];
        rng::doldur(&mut tohum);
        let p256 = loop {
            let mut b = [0u8; 32];
            rng::doldur(&mut b);
            if let Ok(k) = p256::SecretKey::from_slice(&b) {
                break k;
            }
        };
        Self::tohumdan(x, tohum, p256)
    }

    fn tohumdan(x: [u8; 32], tohum: [u8; 64], p256: p256::SecretKey) -> Gizli {
        let x_acik = x25519_dalek::x25519(x, x25519_dalek::X25519_BASEPOINT_BYTES);
        let mlkem = DecapsulationKey768::from_seed(Seed::from(tohum));
        let mlkem_acik = mlkem.encapsulation_key().to_bytes().to_vec();
        use p256::elliptic_curve::sec1::ToSec1Point;
        let p256_acik = p256.public_key().to_sec1_point(false).as_bytes().to_vec();
        Gizli { x25519: x, x25519_acik: x_acik, mlkem, mlkem_acik, p256, p256_acik }
    }
}

/// Açılış sınaması (rastgelelik gerektirmez): RFC 8446/8448 bilinen HKDF değerleri, her AEAD için kayıt gidiş-dönüşü ve
/// gerçek Tor ClientHello'sunun BAYT DÜZENİ (kayıt uzunluğu = 1543 + SNI uzunluğu; ölçüm: Debian Tor 0.4.9, 2026-12).
pub fn sinama() -> bool {
    // RFC 8448 bölüm 3: PSK yokken "early" sırrı ve "derived" sırrı (SHA-256)
    let erken = hkdf_cikar(Ozet::S256, &[], &[0u8; 32]);
    let erken_tamam = erken
        == [
            0x33, 0xad, 0x0a, 0x1c, 0x60, 0x7e, 0xc0, 0x3b, 0x09, 0xe6, 0xcd, 0x98, 0x93, 0x68, 0x0c, 0xe2, 0x10, 0xad, 0xf3, 0x00, 0xaa, 0x1f, 0x26,
            0x60, 0xe1, 0xb2, 0x2e, 0x10, 0xf1, 0x70, 0xf9, 0x2a,
        ];
    let turet_tamam = turet(Ozet::S256, &erken, "derived", &Ozet::S256.ozet(&[]))
        == [
            0x6f, 0x26, 0x15, 0xa1, 0x08, 0xc7, 0x02, 0xc5, 0x67, 0x8f, 0x54, 0xfc, 0x9d, 0xba, 0xb6, 0x97, 0x16, 0xc0, 0x76, 0x18, 0x9c, 0x48, 0x25,
            0x0c, 0xeb, 0xea, 0xc3, 0x57, 0x6c, 0x36, 0x11, 0xba,
        ];
    // her AEAD: şifrele -> çöz, bozulmuş kayıt reddedilir
    let mut aead_tamam = true;
    for (takim, ozet) in [(0x1301u16, Ozet::S256), (0x1302, Ozet::S384), (0x1303, Ozet::S256)] {
        let sir = vec![7u8; ozet.uzunluk()];
        let (Some(mut a), Some(mut b), Some(mut c)) = (Yon::kur(ozet, takim, &sir), Yon::kur(ozet, takim, &sir), Yon::kur(ozet, takim, &sir)) else {
            return false;
        };
        let kayit = a.kayit_yap(0x17, b"merhaba tor");
        let baslik: [u8; 5] = kayit[..5].try_into().unwrap();
        let ok = matches!(b.kayit_coz(&baslik, &kayit[5..]), Ok((0x17, ref v)) if v == b"merhaba tor");
        let mut bozuk = kayit.clone();
        let son = bozuk.len() - 1;
        bozuk[son] ^= 1;
        let red = c.kayit_coz(&baslik, &bozuk[5..]).is_err();
        aead_tamam &= ok && red;
    }
    // ClientHello bayt düzeni
    let mut x = [0u8; 32];
    for (i, b) in x.iter_mut().enumerate() {
        *b = i as u8 + 1;
    }
    let mut ps = [0u8; 32];
    ps[31] = 5;
    let Ok(p) = p256::SecretKey::from_slice(&ps) else { return false };
    let g = Gizli::tohumdan(x, [9u8; 64], p);
    let sni = "www.mlvfapfefg5y5.com"; // gerçek yakalamadaki SNI uzunluğu (21)
    let hello = istemci_hello(&[1u8; 32], &[2u8; 32], sni, &g, false, None);
    let uzunluk_tamam = hello.len() + 5 == 1543 + sni.len() && hello[0] == 1 && g.mlkem_acik.len() == 1184 && g.p256_acik.len() == 65;
    // 17 şifre, ilk uzantı renegotiation_info, son uzantı compress_certificate (gerçek Tor sırası)
    let ilk_uzanti = hello[4 + 2 + 32 + 1 + 32 + 2 + 34 + 2 + 2..][..4] == [0xff, 0x01, 0x00, 0x01];
    let son_uzanti = hello[hello.len() - 9..] == [0x00, 0x1b, 0x00, 0x05, 0x04, 0x00, 0x01, 0x00, 0x03];
    erken_tamam && turet_tamam && aead_tamam && uzunluk_tamam && ilk_uzanti && son_uzanti
}

/// Tor'un SNI kalıbı: "www." + 4..25 karakter base32 (a-z, 2-7) + ".com".
fn tor_sni() -> String {
    let mut b = [0u8; 2];
    rng::doldur(&mut b);
    let uzunluk = 4 + (u16::from_be_bytes(b) as usize % 22);
    let mut ham = vec![0u8; uzunluk];
    rng::doldur(&mut ham);
    let mut s = String::from("www.");
    for x in ham {
        s.push(b"abcdefghijklmnopqrstuvwxyz234567"[(x & 31) as usize] as char);
    }
    s.push_str(".com");
    s
}

fn u16_ekle(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_be_bytes());
}

fn uzanti(v: &mut Vec<u8>, tur: u16, govde: &[u8]) {
    u16_ekle(v, tur);
    u16_ekle(v, govde.len() as u16);
    v.extend_from_slice(govde);
}

/// ClientHello el sıkışma mesajı (4 baytlık başlık dahil). `sadece_x25519`: HelloRetryRequest sonrası ikinci hello.
fn istemci_hello(rastgele: &[u8; 32], oturum: &[u8; 32], sni: &str, g: &Gizli, sadece_x25519: bool, cerez: Option<&[u8]>) -> Vec<u8> {
    let mut gov = Vec::new();
    gov.extend_from_slice(&[0x03, 0x03]);
    gov.extend_from_slice(rastgele);
    gov.push(32);
    gov.extend_from_slice(oturum);
    u16_ekle(&mut gov, (SIFRELER.len() * 2) as u16);
    for s in SIFRELER {
        u16_ekle(&mut gov, s);
    }
    gov.extend_from_slice(&[0x01, 0x00]); // sıkıştırma: yok

    let mut ext = Vec::new();
    uzanti(&mut ext, 65281, &[0x00]); // renegotiation_info
    let mut sni_govde = Vec::new();
    u16_ekle(&mut sni_govde, (sni.len() + 3) as u16);
    sni_govde.push(0);
    u16_ekle(&mut sni_govde, sni.len() as u16);
    sni_govde.extend_from_slice(sni.as_bytes());
    uzanti(&mut ext, 0, &sni_govde);
    uzanti(&mut ext, 11, &[0x03, 0x00, 0x01, 0x02]); // ec_point_formats
    let mut gruplar = Vec::new();
    u16_ekle(&mut gruplar, 10);
    for x in [0x11ecu16, 0x11eb, 0x0017, 0x001d, 0x0015] {
        u16_ekle(&mut gruplar, x);
    }
    uzanti(&mut ext, 10, &gruplar);
    uzanti(&mut ext, 35, &[]); // session_ticket
    uzanti(&mut ext, 22, &[]); // encrypt_then_mac
    uzanti(&mut ext, 23, &[]); // extended_master_secret
    let mut imza = Vec::new();
    u16_ekle(&mut imza, (IMZALAR.len() * 2) as u16);
    for x in IMZALAR {
        u16_ekle(&mut imza, x);
    }
    uzanti(&mut ext, 13, &imza);
    uzanti(&mut ext, 43, &[0x04, 0x03, 0x04, 0x03, 0x03]); // supported_versions: 1.3, 1.2
    if let Some(c) = cerez {
        let mut cg = Vec::new();
        u16_ekle(&mut cg, c.len() as u16);
        cg.extend_from_slice(c);
        uzanti(&mut ext, 44, &cg);
    }
    uzanti(&mut ext, 45, &[0x01, 0x01]); // psk_key_exchange_modes: psk_dhe_ke
    let mut ks = Vec::new();
    if sadece_x25519 {
        u16_ekle(&mut ks, GRUP_X25519);
        u16_ekle(&mut ks, 32);
        ks.extend_from_slice(&g.x25519_acik);
    } else {
        u16_ekle(&mut ks, GRUP_MLKEM_X25519);
        u16_ekle(&mut ks, (g.mlkem_acik.len() + 32) as u16);
        ks.extend_from_slice(&g.mlkem_acik);
        ks.extend_from_slice(&g.x25519_acik);
        u16_ekle(&mut ks, GRUP_P256);
        u16_ekle(&mut ks, g.p256_acik.len() as u16);
        ks.extend_from_slice(&g.p256_acik);
    }
    let mut ks_govde = Vec::new();
    u16_ekle(&mut ks_govde, ks.len() as u16);
    ks_govde.extend_from_slice(&ks);
    uzanti(&mut ext, 51, &ks_govde);
    uzanti(&mut ext, 27, &[0x04, 0x00, 0x01, 0x00, 0x03]); // compress_certificate: zlib, zstd

    u16_ekle(&mut gov, ext.len() as u16);
    gov.extend_from_slice(&ext);

    let mut mesaj = vec![0x01, (gov.len() >> 16) as u8, (gov.len() >> 8) as u8, gov.len() as u8];
    mesaj.extend_from_slice(&gov);
    mesaj
}

fn acik_kayit(tur: u8, surum: [u8; 2], govde: &[u8]) -> Vec<u8> {
    let mut k = vec![tur, surum[0], surum[1], (govde.len() >> 8) as u8, govde.len() as u8];
    k.extend_from_slice(govde);
    k
}

// ---------------------------------------------------------------- el sıkışma ayrıştırma

pub(crate) struct SunucuHello {
    takim: u16,
    rastgele: [u8; 32],
    surum13: bool,
    grup: Option<u16>,
    paylasim: Vec<u8>,
    cerez: Option<Vec<u8>>,
}

pub(crate) fn sunucu_hello_coz(govde: &[u8]) -> Result<SunucuHello, Hata> {
    let o = |i: usize, n: usize| govde.get(i..i + n).ok_or(Hata::Yapilandirma("kısa ServerHello"));
    let mut p = 2;
    let rastgele: [u8; 32] = o(p, 32)?.try_into().unwrap();
    p += 32;
    let sid = o(p, 1)?[0] as usize;
    p += 1 + sid;
    let takim = u16::from_be_bytes(o(p, 2)?.try_into().unwrap());
    p += 3; // şifre + sıkıştırma
    let ext_uz = u16::from_be_bytes(o(p, 2)?.try_into().unwrap()) as usize;
    p += 2;
    let son = p + ext_uz;
    if son > govde.len() {
        return protokol("ServerHello uzantıları taşıyor");
    }
    let mut h = SunucuHello { takim, rastgele, surum13: false, grup: None, paylasim: Vec::new(), cerez: None };
    while p + 4 <= son {
        let t = u16::from_be_bytes([govde[p], govde[p + 1]]);
        let l = u16::from_be_bytes([govde[p + 2], govde[p + 3]]) as usize;
        let v = govde.get(p + 4..p + 4 + l).ok_or(Hata::Yapilandirma("ServerHello uzantısı taşıyor"))?;
        match t {
            43 => h.surum13 = v == [0x03, 0x04],
            51 => {
                if v.len() >= 2 {
                    h.grup = Some(u16::from_be_bytes([v[0], v[1]]));
                    if v.len() >= 4 {
                        let n = u16::from_be_bytes([v[2], v[3]]) as usize;
                        h.paylasim = v.get(4..4 + n).ok_or(Hata::Yapilandirma("key_share taşıyor"))?.to_vec();
                    }
                }
            }
            44 => {
                if v.len() >= 2 {
                    h.cerez = Some(v[2..].to_vec());
                }
            }
            _ => {}
        }
        p += 4 + l;
    }
    Ok(h)
}

/// Seçilen gruba göre paylaşılan sırrı hesaplar.
fn paylasilan_sir(g: &Gizli, grup: u16, paylasim: &[u8]) -> Result<Vec<u8>, Hata> {
    match grup {
        GRUP_MLKEM_X25519 => {
            if paylasim.len() != 1088 + 32 {
                return protokol("X25519MLKEM768 sunucu payı uzunluğu geçersiz");
            }
            let ct = Ciphertext::<MlKem768>::try_from(&paylasim[..1088]).map_err(|_| Hata::Yapilandirma("ML-KEM şifreli metin"))?;
            let ml = g.mlkem.decapsulate(&ct);
            let sunucu_x: [u8; 32] = paylasim[1088..].try_into().unwrap();
            let x = x25519_dalek::x25519(g.x25519, sunucu_x);
            if x == [0u8; 32] {
                return protokol("x25519: sıfır paylaşılan sır");
            }
            let mut s = ml.to_vec();
            s.extend_from_slice(&x);
            Ok(s)
        }
        GRUP_X25519 => {
            let sunucu_x: [u8; 32] = paylasim.try_into().map_err(|_| Hata::Yapilandirma("x25519 payı uzunluğu"))?;
            let x = x25519_dalek::x25519(g.x25519, sunucu_x);
            if x == [0u8; 32] {
                return protokol("x25519: sıfır paylaşılan sır");
            }
            Ok(x.to_vec())
        }
        GRUP_P256 => {
            let es = p256::PublicKey::from_sec1_bytes(paylasim).map_err(|_| Hata::Yapilandirma("P-256 sunucu noktası"))?;
            let ort = p256::ecdh::diffie_hellman(g.p256.to_nonzero_scalar(), es.as_affine());
            Ok(ort.raw_secret_bytes().to_vec())
        }
        _ => protokol("sunucu desteklemediğimiz bir key_share grubu seçti"),
    }
}

// ---------------------------------------------------------------- akış

pub struct OzelTls<A: BaytAkisi> {
    akis: A,
    gelen: Vec<u8>,
    okuma: Yon,
    yazma: Yon,
    acik: Vec<u8>,
    kapandi: bool,
}

/// El sıkışmada sunucudan kabul edilen en fazla bayt ve kayıt: bellek tüketme ve sonsuz kayıt saldırısına karşı sınır.
const HS_EN_COK_BAYT: usize = 128 * 1024;
const HS_EN_COK_KAYIT: usize = 128;

/// Tampondaki ilk tam TLS kaydını ayırır. `Ok(None)`: daha veri gerekiyor.
pub(crate) fn kayit_ayristir(gelen: &mut Vec<u8>) -> Result<Option<([u8; 5], Vec<u8>)>, Hata> {
    let Some(b) = gelen.get(..5) else { return Ok(None) };
    let baslik: [u8; 5] = [b[0], b[1], b[2], b[3], b[4]];
    let uz = u16::from_be_bytes([baslik[3], baslik[4]]) as usize;
    if uz > 16384 + 256 {
        return protokol("TLS kaydı çok büyük");
    }
    if gelen.len() < 5 + uz {
        return Ok(None);
    }
    let govde = gelen[5..5 + uz].to_vec();
    gelen.drain(..5 + uz);
    Ok(Some((baslik, govde)))
}

async fn kayit_oku<A: BaytAkisi>(akis: &mut A, gelen: &mut Vec<u8>) -> Result<([u8; 5], Vec<u8>), Hata> {
    loop {
        if let Some(k) = kayit_ayristir(gelen)? {
            return Ok(k);
        }
        let mut t = [0u8; 4096];
        let n = akis.oku(&mut t).await?;
        if n == 0 {
            return Err(Hata::Kapandi);
        }
        gelen.extend_from_slice(&t[..n]);
    }
}

pub(crate) fn hs_mesajlari_al(tampon: &mut Vec<u8>) -> Option<Vec<u8>> {
    if tampon.len() < 4 {
        return None;
    }
    let uz = ((tampon[1] as usize) << 16) | ((tampon[2] as usize) << 8) | tampon[3] as usize;
    if tampon.len() < 4 + uz {
        return None;
    }
    Some(tampon.drain(..4 + uz).collect())
}

/// Certificate gövdesinden ilk (uç) sertifikayı çıkarır: bağlam(1) liste(3) { veri(3) ... }
pub(crate) fn sertifika_mesaji_coz(g: &[u8]) -> Result<&[u8], Hata> {
    let bag = *g.first().ok_or(Hata::Yapilandirma("Certificate boş"))? as usize;
    let p = 1 + bag + 3;
    let uz = g.get(p..p + 3).ok_or(Hata::Yapilandirma("Certificate kısa"))?;
    let n = ((uz[0] as usize) << 16) | ((uz[1] as usize) << 8) | uz[2] as usize;
    g.get(p + 3..p + 3 + n).ok_or(Hata::Yapilandirma("Certificate taşıyor"))
}

/// CertificateVerify gövdesi: şema(2) uzunluk(2) imza
pub(crate) fn imza_mesaji_coz(g: &[u8]) -> Result<(u16, &[u8]), Hata> {
    if g.len() < 4 {
        return protokol("CertificateVerify kısa");
    }
    let sema = u16::from_be_bytes([g[0], g[1]]);
    let sl = u16::from_be_bytes([g[2], g[3]]) as usize;
    let imza = g.get(4..4 + sl).ok_or(Hata::Yapilandirma("CertificateVerify taşıyor"))?;
    Ok((sema, imza))
}

/// `akis` üzerinde Tor-benzeri TLS 1.3 el sıkışması yapar.
pub async fn baglan<A: BaytAkisi>(mut akis: A) -> Result<OzelTls<A>, Hata> {
    let gizli = Gizli::uret();
    let mut rastgele = [0u8; 32];
    rng::doldur(&mut rastgele);
    let mut oturum = [0u8; 32];
    rng::doldur(&mut oturum);
    let sni = tor_sni();

    let ch1 = istemci_hello(&rastgele, &oturum, &sni, &gizli, false, None);
    akis.yaz_hepsi(&acik_kayit(0x16, [0x03, 0x01], &ch1)).await?;
    let mut gelen: Vec<u8> = Vec::new();
    let mut transkript: Vec<u8> = ch1.clone();
    let mut hrr_oldu = false;

    // --- ServerHello (ya da HelloRetryRequest)
    let mut kayit_sayisi = 0usize;
    let (sh, sh_mesaj) = loop {
        let (baslik, govde) = kayit_oku(&mut akis, &mut gelen).await?;
        kayit_sayisi += 1;
        if kayit_sayisi > HS_EN_COK_KAYIT {
            return protokol("el sıkışmada çok fazla kayıt");
        }
        match baslik[0] {
            0x14 => continue, // ChangeCipherSpec (uyumluluk kipi): yok say
            0x15 => return protokol("sunucu el sıkışmada uyarı (alert) gönderdi"),
            0x16 => {
                if govde.len() < 4 || govde[0] != 0x02 {
                    return protokol("ServerHello bekleniyordu");
                }
                let mut tampon = govde.clone();
                let mesaj = hs_mesajlari_al(&mut tampon).ok_or(Hata::Yapilandirma("ServerHello parçalanmış"))?;
                let sh = sunucu_hello_coz(&mesaj[4..])?;
                if sh.rastgele == HRR_RASTGELE {
                    if hrr_oldu {
                        return protokol("ikinci HelloRetryRequest");
                    }
                    if sh.grup != Some(GRUP_X25519) {
                        return protokol("HelloRetryRequest yalnızca x25519 için desteklenir");
                    }
                    hrr_oldu = true;
                    // transkript: message_hash(CH1) || HRR; ikinci ClientHello
                    let hash_uz = if sh.takim == 0x1302 { Ozet::S384 } else { Ozet::S256 };
                    let ch1_ozet = hash_uz.ozet(&ch1);
                    let mut yeni = vec![0xFE, 0, 0, ch1_ozet.len() as u8];
                    yeni.extend_from_slice(&ch1_ozet);
                    yeni.extend_from_slice(&mesaj);
                    let ch2 = istemci_hello(&rastgele, &oturum, &sni, &gizli, true, sh.cerez.as_deref());
                    yeni.extend_from_slice(&ch2);
                    transkript = yeni;
                    akis.yaz_hepsi(&acik_kayit(0x16, [0x03, 0x03], &ch2)).await?;
                    continue;
                }
                transkript.extend_from_slice(&mesaj);
                break (sh, mesaj);
            }
            _ => return protokol("el sıkışmada beklenmeyen kayıt türü"),
        }
    };
    let _ = sh_mesaj;
    if !sh.surum13 {
        return protokol("sunucu TLS 1.3 seçmedi (yalnızca TLS 1.3 desteklenir)");
    }
    let ozet = match sh.takim {
        0x1301 | 0x1303 => Ozet::S256,
        0x1302 => Ozet::S384,
        _ => return protokol("sunucu desteklemediğimiz bir şifre takımı seçti"),
    };
    let grup = sh.grup.ok_or(Hata::Yapilandirma("ServerHello key_share yok"))?;
    if hrr_oldu && grup != GRUP_X25519 {
        return protokol("HelloRetryRequest sonrası beklenmeyen grup");
    }
    let sir = paylasilan_sir(&gizli, grup, &sh.paylasim)?;

    // --- anahtar çizelgesi (RFC 8446 7.1)
    let bos = ozet.ozet(&[]);
    let erken = hkdf_cikar(ozet, &[], &vec![0u8; ozet.uzunluk()]);
    let turetilmis = turet(ozet, &erken, "derived", &bos);
    let el_sikisma_sirri = hkdf_cikar(ozet, &turetilmis, &sir);
    let th = ozet.ozet(&transkript);
    let c_hs = turet(ozet, &el_sikisma_sirri, "c hs traffic", &th);
    let s_hs = turet(ozet, &el_sikisma_sirri, "s hs traffic", &th);
    let mut hs_okuma = Yon::kur(ozet, sh.takim, &s_hs).ok_or(Hata::Yapilandirma("anahtar"))?;
    let mut hs_yazma = Yon::kur(ozet, sh.takim, &c_hs).ok_or(Hata::Yapilandirma("anahtar"))?;

    // --- şifreli sunucu mesajları
    let mut hs_tampon: Vec<u8> = Vec::new();
    let mut son_sertifika: Option<Vec<u8>> = None;
    let mut cv_dogrulandi = false;
    let mut sunucu_bitti: Option<Vec<u8>> = None;
    let mut transkript_sf: Vec<u8> = Vec::new();
    while sunucu_bitti.is_none() {
        let (baslik, govde) = kayit_oku(&mut akis, &mut gelen).await?;
        kayit_sayisi += 1;
        if kayit_sayisi > HS_EN_COK_KAYIT {
            return protokol("el sıkışmada çok fazla kayıt");
        }
        match baslik[0] {
            0x14 => continue,
            0x15 => return protokol("sunucu el sıkışmada uyarı (alert) gönderdi"),
            0x17 => {}
            _ => return protokol("şifreli el sıkışmada beklenmeyen kayıt türü"),
        }
        let (tur, veri) = hs_okuma.kayit_coz(&baslik, &govde)?;
        if tur != 0x16 {
            return protokol("el sıkışmada el sıkışma dışı iç kayıt");
        }
        hs_tampon.extend_from_slice(&veri);
        if hs_tampon.len() + transkript_sf.len() > HS_EN_COK_BAYT {
            return protokol("el sıkışma verisi sınırı aştı");
        }
        while let Some(mesaj) = hs_mesajlari_al(&mut hs_tampon) {
            match mesaj[0] {
                8 => {} // EncryptedExtensions
                11 => son_sertifika = Some(sertifika_mesaji_coz(&mesaj[4..])?.to_vec()),
                15 => {
                    // CertificateVerify: imza, o ana kadarki transkript üzerinden
                    let sertifika = son_sertifika.as_ref().ok_or(Hata::Yapilandirma("CertificateVerify, Certificate'tan önce"))?;
                    let (sema, imza) = imza_mesaji_coz(&mesaj[4..])?;
                    let mut girdi = vec![0x20u8; 64];
                    girdi.extend_from_slice(b"TLS 1.3, server CertificateVerify");
                    girdi.push(0);
                    girdi.extend_from_slice(&ozet.ozet(&transkript_sf_birlestir(&transkript, &transkript_sf)));
                    imza_dogrula(sertifika, sema, &girdi, imza)?;
                    cv_dogrulandi = true;
                }
                20 => {
                    if !cv_dogrulandi {
                        return protokol("Finished, CertificateVerify'dan önce geldi");
                    }
                    let bitis_anahtari = hkdf_etiket(ozet, &s_hs, "finished", &[], ozet.uzunluk());
                    let beklenen = ozet.hmac(&bitis_anahtari, &ozet.ozet(&transkript_sf_birlestir(&transkript, &transkript_sf)));
                    if !sabit_zamanli_esit(&beklenen, &mesaj[4..]) {
                        return protokol("sunucu Finished doğrulanamadı");
                    }
                    sunucu_bitti = Some(mesaj.clone());
                }
                13 => return protokol("sunucu istemci sertifikası istedi (desteklenmiyor)"),
                _ => return protokol("el sıkışmada beklenmeyen mesaj"),
            }
            transkript_sf.extend_from_slice(&mesaj);
        }
    }
    let tum_transkript = transkript_sf_birlestir(&transkript, &transkript_sf);
    let th_sf = ozet.ozet(&tum_transkript);

    // --- istemci Finished + uygulama anahtarları
    let c_bitis_anahtari = hkdf_etiket(ozet, &c_hs, "finished", &[], ozet.uzunluk());
    let c_dogrulama = ozet.hmac(&c_bitis_anahtari, &th_sf);
    let mut fin = vec![20, 0, 0, c_dogrulama.len() as u8];
    fin.extend_from_slice(&c_dogrulama);
    let mut cikis = acik_kayit(0x14, [0x03, 0x03], &[0x01]); // ChangeCipherSpec (uyumluluk kipi, OpenSSL gibi)
    cikis.extend_from_slice(&hs_yazma.kayit_yap(0x16, &fin));
    akis.yaz_hepsi(&cikis).await?;

    let turetilmis2 = turet(ozet, &el_sikisma_sirri, "derived", &bos);
    let ana = hkdf_cikar(ozet, &turetilmis2, &vec![0u8; ozet.uzunluk()]);
    let c_ap = turet(ozet, &ana, "c ap traffic", &th_sf);
    let s_ap = turet(ozet, &ana, "s ap traffic", &th_sf);
    let okuma = Yon::kur(ozet, sh.takim, &s_ap).ok_or(Hata::Yapilandirma("anahtar"))?;
    let yazma = Yon::kur(ozet, sh.takim, &c_ap).ok_or(Hata::Yapilandirma("anahtar"))?;

    crate::tls::dis_sertifika_kaydet(son_sertifika.ok_or(Hata::Yapilandirma("sertifika yok"))?);
    Ok(OzelTls { akis, gelen, okuma, yazma, acik: Vec::new(), kapandi: false })
}

fn transkript_sf_birlestir(once: &[u8], sonra: &[u8]) -> Vec<u8> {
    let mut v = once.to_vec();
    v.extend_from_slice(sonra);
    v
}

fn sabit_zamanli_esit(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut f = 0u8;
    for (x, y) in a.iter().zip(b) {
        f |= x ^ y;
    }
    f == 0
}

/// CertificateVerify imzasını, rustls'ın saf-Rust sağlayıcısının algoritma tablosuyla doğrular.
fn imza_dogrula(sertifika_der: &[u8], sema: u16, mesaj: &[u8], imza: &[u8]) -> Result<(), Hata> {
    let saglayici = rustls_rustcrypto::provider();
    let tablo = saglayici.signature_verification_algorithms.mapping;
    let istenen = rustls::SignatureScheme::from(sema);
    let adaylar = tablo.iter().find(|(s, _)| *s == istenen).map(|(_, a)| *a).ok_or(Hata::Yapilandirma("imza şeması desteklenmiyor"))?;
    let der = rustls::pki_types::CertificateDer::from(sertifika_der);
    let uc = webpki::EndEntityCert::try_from(&der).map_err(|_| Hata::Yapilandirma("sertifika ayrıştırılamadı"))?;
    for a in adaylar {
        if uc.verify_signature(*a, mesaj, imza).is_ok() {
            return Ok(());
        }
    }
    protokol("CertificateVerify imzası GEÇERSİZ")
}

impl<A: BaytAkisi> OzelTls<A> {
    pub async fn yaz_hepsi(&mut self, veri: &[u8]) -> Result<(), Hata> {
        for parca in veri.chunks(16384) {
            let k = self.yazma.kayit_yap(0x17, parca);
            self.akis.yaz_hepsi(&k).await?;
        }
        Ok(())
    }

    /// En az 1 bayt uygulama verisi okur; Ok(0) = karşı taraf kapattı.
    pub async fn oku(&mut self, tampon: &mut [u8]) -> Result<usize, Hata> {
        while self.acik.is_empty() && !self.kapandi {
            let (baslik, govde) = match kayit_oku(&mut self.akis, &mut self.gelen).await {
                Ok(x) => x,
                Err(Hata::Kapandi) => {
                    self.kapandi = true;
                    break;
                }
                Err(e) => return Err(e),
            };
            match baslik[0] {
                0x14 => continue,
                0x15 => {
                    self.kapandi = true; // uyarı: close_notify ya da ölümcül; her durumda bitir
                    break;
                }
                0x17 => {}
                _ => return protokol("beklenmeyen kayıt türü"),
            }
            let (tur, veri) = self.okuma.kayit_coz(&baslik, &govde)?;
            match tur {
                0x17 => self.acik.extend_from_slice(&veri),
                0x15 => {
                    self.kapandi = true;
                }
                0x16 => {
                    // el sıkışma sonrası: NewSessionTicket yok sayılır; KeyUpdate işlenir
                    let mut t = veri;
                    while let Some(m) = hs_mesajlari_al(&mut t) {
                        match m[0] {
                            4 => {}
                            24 => {
                                if self.okuma.anahtar_guncelle().is_none() {
                                    return protokol("KeyUpdate anahtarı");
                                }
                                if m.get(4) == Some(&1) {
                                    let k = self.yazma.kayit_yap(0x16, &[24, 0, 0, 1, 0]);
                                    self.akis.yaz_hepsi(&k).await?;
                                    if self.yazma.anahtar_guncelle().is_none() {
                                        return protokol("KeyUpdate anahtarı");
                                    }
                                }
                            }
                            _ => return protokol("el sıkışma sonrası beklenmeyen mesaj"),
                        }
                    }
                }
                _ => return protokol("beklenmeyen iç kayıt türü"),
            }
        }
        let n = self.acik.len().min(tampon.len());
        tampon[..n].copy_from_slice(&self.acik[..n]);
        self.acik.drain(..n);
        Ok(n)
    }

    pub async fn kapat(mut self) {
        let k = self.yazma.kayit_yap(0x15, &[1, 0]); // close_notify
        let _ = self.akis.yaz_hepsi(&k).await;
        self.akis.kapat().await;
    }
}
