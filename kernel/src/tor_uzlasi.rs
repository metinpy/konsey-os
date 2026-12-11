//! Tor dizin otoritesi sertifikalarının ve imzalı uzlaşının (microdesc) doğrulanması, ayrıştırılması ve röle seçimi
//! (SARTNAME T4). Bu doğrulama OLMADAN istemci anonim DEĞİLDİR: saldırgan röle listesini seçebilir.
//!
//! Güven zinciri: çekirdeğe sabitlenmiş 9 otorite kimliği (tor_guven.rs) -> otorite sertifikası (kimlik anahtarı
//! sertifikayı imzalar, imzalama anahtarı kimliği çapraz onaylar) -> uzlaşı imzaları (>= çoğunluk = 5/9 otorite).
//!
//! SINIRLAR (dürüst):
//! - Saat RTC'den gelir (güvenilmez); uzlaşı +-1 gün tolerans içinde olmalı. Bir saldırgan en çok ~1 gün eski
//!   imzalı bir uzlaşıyı yeniden oynatabilir.
//! - Röle seçimi bant genişliğiyle orantılıdır; Tor'un konum ağırlıkları (Wgg, Wmg...) ve aile/aynı-/16 kuralları
//!   yalnızca kısmen uygulanır (aynı /16 ve aynı röle dışlanır; aile bilgisi mikro-tanımlayıcıdan okunmuyor).
//! - Koruma (guard) kalıcılığı yok: her açılışta yeni giriş rölesi seçilir (Tor'un koruma-kalıcılığı anonimlik
//!   özelliğidir; USB'de kalıcı durum tasarımı sonraya kaldı).
use crate::tor_guven::OTORITELER;
use crate::{rng, zaman};
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;
use rsa::pkcs1::DecodeRsaPublicKey;
use rsa::pkcs1v15::{Signature as RsaImza, VerifyingKey};
use rsa::signature::hazmat::PrehashVerifier;
use rsa::RsaPublicKey;
use sha1::Sha1;
use sha2::{Digest, Sha256};

pub const TOLERANS_SN: u64 = 86_400;

#[derive(Debug)]
pub enum Hata {
    Bozuk(&'static str),
    Sertifika(&'static str),
    ImzaYetersiz { gecerli: usize, gerekli: usize },
    Zaman(&'static str),
}

// ---------------------------------------------------------------- yardımcılar

pub fn b64_coz(s: &str) -> Option<Vec<u8>> {
    let mut cikti = Vec::with_capacity(s.len() * 3 / 4);
    let mut birikim = 0u32;
    let mut bit = 0u32;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        };
        birikim = (birikim << 6) | v as u32;
        bit += 6;
        if bit >= 8 {
            bit -= 8;
            cikti.push((birikim >> bit) as u8);
            birikim &= (1 << bit) - 1;
        }
    }
    Some(cikti)
}

pub fn hex_coz20(s: &str) -> Option<[u8; 20]> {
    if s.len() != 40 {
        return None;
    }
    let mut c = [0u8; 20];
    for i in 0..20 {
        c[i] = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(c)
}

/// `tam_satir` ile tam eşleşen satırın SONRASINDAKİ konum.
fn satir_sonrasi(metin: &str, tam_satir: &str) -> Option<usize> {
    let mut p = 0;
    for l in metin.split_inclusive('\n') {
        if l.trim_end_matches('\n') == tam_satir {
            return Some(p + l.len());
        }
        p += l.len();
    }
    None
}

/// Anahtar sözcüğünden hemen sonra gelen -----BEGIN ...----- bloğunun çözülmüş içeriği.
fn blok_al(metin: &str, anahtar: &str) -> Option<Vec<u8>> {
    let bas = satir_sonrasi(metin, anahtar)?;
    let kalan = &metin[bas..];
    if !kalan.starts_with("-----BEGIN ") {
        return None;
    }
    let ilk_satir_sonu = kalan.find('\n')? + 1;
    let son = kalan.find("-----END ")?;
    if son < ilk_satir_sonu {
        return None;
    }
    b64_coz(&kalan[ilk_satir_sonu..son])
}

fn satir_degeri<'a>(metin: &'a str, onek: &str) -> Option<&'a str> {
    metin.lines().find_map(|l| l.strip_prefix(onek))
}

/// Tor'un imza biçimi: SHA digest'i DigestInfo OLMADAN, ham PKCS#1 v1.5 dolgusuyla.
fn rsa_ham_sha1(anahtar: &RsaPublicKey, ozet: &[u8; 20], imza: &[u8]) -> bool {
    let Ok(imza) = RsaImza::try_from(imza) else { return false };
    VerifyingKey::<Sha1>::new_unprefixed(anahtar.clone()).verify_prehash(ozet, &imza).is_ok()
}

fn rsa_ham_sha256(anahtar: &RsaPublicKey, ozet: &[u8; 32], imza: &[u8]) -> bool {
    let Ok(imza) = RsaImza::try_from(imza) else { return false };
    VerifyingKey::<Sha256>::new_unprefixed(anahtar.clone()).verify_prehash(ozet, &imza).is_ok()
}

fn sha1(b: &[u8]) -> [u8; 20] {
    <Sha1 as Digest>::digest(b).into()
}

// ---------------------------------------------------------------- otorite sertifikaları

pub struct OtoriteSertifikasi {
    pub v3_kimlik: [u8; 20],
    pub imzalama_anahtari: RsaPublicKey,
    pub imzalama_anahtari_ozeti: [u8; 20],
}

/// Tek bir "dir-key-certificate-version 3" belgesini doğrular.
pub fn sertifika_dogrula(metin: &str, simdi: u64) -> Result<OtoriteSertifikasi, Hata> {
    if !metin.starts_with("dir-key-certificate-version 3\n") {
        return Err(Hata::Sertifika("sürüm 3 değil"));
    }
    let parmak_izi = satir_degeri(metin, "fingerprint ").and_then(hex_coz20_buyuk).ok_or(Hata::Sertifika("fingerprint"))?;
    let yayin = satir_degeri(metin, "dir-key-published ").and_then(zaman::tarih_ayristir).ok_or(Hata::Sertifika("published"))?;
    let bitis = satir_degeri(metin, "dir-key-expires ").and_then(zaman::tarih_ayristir).ok_or(Hata::Sertifika("expires"))?;
    let kimlik_der = blok_al(metin, "dir-identity-key").ok_or(Hata::Sertifika("kimlik anahtarı"))?;
    let imzalama_der = blok_al(metin, "dir-signing-key").ok_or(Hata::Sertifika("imzalama anahtarı"))?;

    // kimlik anahtarı = sabitlenmiş otorite kimliği (ağdan gelen hiçbir şey güven kökü olamaz)
    let kimlik_ozeti = sha1(&kimlik_der);
    if kimlik_ozeti != parmak_izi {
        return Err(Hata::Sertifika("fingerprint, kimlik anahtarıyla uyuşmuyor"));
    }
    if !OTORITELER.iter().any(|o| o.v3_kimlik == kimlik_ozeti) {
        return Err(Hata::Sertifika("kimlik, sabitlenmiş otoriteler arasında değil"));
    }
    let kimlik = RsaPublicKey::from_pkcs1_der(&kimlik_der).map_err(|_| Hata::Sertifika("kimlik anahtarı ayrıştırılamadı"))?;
    let imzalama = RsaPublicKey::from_pkcs1_der(&imzalama_der).map_err(|_| Hata::Sertifika("imzalama anahtarı ayrıştırılamadı"))?;

    // dir-key-certification: kimlik anahtarı, belgenin başından bu satırın sonuna kadar olan metni imzalar
    let kert_son = satir_sonrasi(metin, "dir-key-certification").ok_or(Hata::Sertifika("certification yok"))?;
    let imza = blok_al(metin, "dir-key-certification").ok_or(Hata::Sertifika("certification imzası"))?;
    if !rsa_ham_sha1(&kimlik, &sha1(&metin.as_bytes()[..kert_son]), &imza) {
        return Err(Hata::Sertifika("certification imzası geçersiz"));
    }
    // dir-key-crosscert: imzalama anahtarı, kimlik anahtarının özetini imzalar
    let capraz = blok_al(metin, "dir-key-crosscert").ok_or(Hata::Sertifika("crosscert yok"))?;
    if !rsa_ham_sha1(&imzalama, &kimlik_ozeti, &capraz) {
        return Err(Hata::Sertifika("crosscert imzası geçersiz"));
    }
    if simdi >= bitis {
        return Err(Hata::Zaman("sertifika süresi dolmuş"));
    }
    if yayin > simdi + TOLERANS_SN {
        return Err(Hata::Zaman("sertifika henüz yayınlanmamış"));
    }
    Ok(OtoriteSertifikasi { v3_kimlik: kimlik_ozeti, imzalama_anahtari_ozeti: sha1(&imzalama_der), imzalama_anahtari: imzalama })
}

fn hex_coz20_buyuk(s: &str) -> Option<[u8; 20]> {
    hex_coz20(s.trim())
}

/// /tor/keys/all yanıtını belgelere böler ve geçerli olanları döndürür (geçersiz olanlar atlanır, sayılır).
pub fn sertifikalari_dogrula(metin: &str, simdi: u64) -> (Vec<OtoriteSertifikasi>, usize) {
    const BASLIK: &str = "dir-key-certificate-version 3\n";
    let mut konumlar: Vec<usize> = metin.match_indices(BASLIK).map(|(i, _)| i).collect();
    konumlar.push(metin.len());
    let mut gecerli = Vec::new();
    let mut gecersiz = 0;
    let mut gorulen = BTreeSet::new();
    for w in konumlar.windows(2) {
        match sertifika_dogrula(&metin[w[0]..w[1]], simdi) {
            Ok(s) => {
                // otorite başına bir sertifika yeter (yinelenenleri yok say)
                if gorulen.insert(s.imzalama_anahtari_ozeti) {
                    gecerli.push(s);
                }
            }
            Err(e) => {
                crate::yazdirln!("[sertifika] atlandı: {:?}", e);
                gecersiz += 1;
            }
        }
    }
    (gecerli, gecersiz)
}

// ---------------------------------------------------------------- uzlaşı

pub const R_RUNNING: u16 = 1 << 0;
pub const R_VALID: u16 = 1 << 1;
pub const R_FAST: u16 = 1 << 2;
pub const R_STABLE: u16 = 1 << 3;
pub const R_GUARD: u16 = 1 << 4;
pub const R_EXIT: u16 = 1 << 5;
pub const R_BADEXIT: u16 = 1 << 6;
pub const R_V2DIR: u16 = 1 << 7;

#[derive(Clone)]
pub struct Role {
    pub rsa: [u8; 20],
    pub ip: [u8; 4],
    pub orport: u16,
    pub bayraklar: u16,
    pub bant: u32,
    pub mikro: [u8; 32],
    /// Yalnızca Exit bayraklı röleler için: ("p" satırı) kabul mü (true) ret listesi mi (false) + port aralıkları
    pub politika: Option<(bool, Vec<(u16, u16)>)>,
}

impl Role {
    /// Çıkış politikası bu porta izin veriyor mu? (Özet "p" satırı; adres bazlı kurallar özette yoktur.)
    pub fn port_izinli(&self, port: u16) -> bool {
        match &self.politika {
            Some((kabul, aralik)) => aralik.iter().any(|&(a, b)| a <= port && port <= b) == *kabul,
            None => false,
        }
    }
}

fn politika_coz(s: &str) -> Option<(bool, Vec<(u16, u16)>)> {
    let (tur, liste) = s.split_once(' ')?;
    let kabul = match tur {
        "accept" => true,
        "reject" => false,
        _ => return None,
    };
    let mut v = Vec::new();
    for p in liste.split(',') {
        let (a, b) = match p.split_once('-') {
            Some((a, b)) => (a.parse().ok()?, b.parse().ok()?),
            None => {
                let x = p.parse().ok()?;
                (x, x)
            }
        };
        v.push((a, b));
    }
    Some((kabul, v))
}

pub struct Uzlasi {
    pub gecerli_baslangic: u64,
    pub taze_bitis: u64,
    pub gecerlilik_sonu: u64,
    pub roleler: Vec<Role>,
    pub gecerli_imza: usize,
}

fn ip_coz(s: &str) -> Option<[u8; 4]> {
    let mut o = [0u8; 4];
    let mut it = s.split('.');
    for b in o.iter_mut() {
        *b = it.next()?.parse().ok()?;
    }
    if it.next().is_some() {
        return None;
    }
    Some(o)
}

/// İmzaları doğrular (>= çoğunluk), zamanı denetler ve röleleri ayrıştırır.
pub fn uzlasi_dogrula(metin: &str, sertifikalar: &[OtoriteSertifikasi], simdi: u64) -> Result<Uzlasi, Hata> {
    if !metin.starts_with("network-status-version 3 microdesc\n") {
        return Err(Hata::Bozuk("başlık: network-status-version 3 microdesc değil"));
    }
    if !metin.contains("\nvote-status consensus\n") {
        return Err(Hata::Bozuk("vote-status consensus değil"));
    }
    const IMZA_ANAHTAR: &str = "\ndirectory-signature ";
    let imza_bas = metin.find(IMZA_ANAHTAR).ok_or(Hata::Bozuk("directory-signature yok"))?;
    let imzali = &metin.as_bytes()[..imza_bas + IMZA_ANAHTAR.len()];
    let ozet1 = sha1(imzali);
    let ozet256: [u8; 32] = Sha256::digest(imzali).into();

    // imza satırlarını işle
    let mut gecerli: BTreeSet<[u8; 20]> = BTreeSet::new();
    let imza_metni = &metin[imza_bas + 1..];
    let mut konumlar: Vec<usize> = imza_metni.match_indices("directory-signature ").map(|(i, _)| i).collect();
    konumlar.push(imza_metni.len());
    for w in konumlar.windows(2) {
        let blok = &imza_metni[w[0]..w[1]];
        let ilk_satir = blok.lines().next().unwrap_or("");
        let mut parcalar = ilk_satir.split_ascii_whitespace().skip(1);
        let mut a = parcalar.next();
        let alg = if a == Some("sha256") || a == Some("sha1") {
            let x = a.unwrap();
            a = parcalar.next();
            x
        } else {
            "sha1"
        };
        let (Some(kimlik_hex), Some(skd_hex)) = (a, parcalar.next()) else { continue };
        let (Some(kimlik), Some(skd)) = (hex_coz20_buyuk(kimlik_hex), hex_coz20_buyuk(skd_hex)) else { continue };
        if !OTORITELER.iter().any(|o| o.v3_kimlik == kimlik) {
            continue; // bilinmeyen/sabitlenmemiş otorite: sayılmaz
        }
        let Some(sertifika) = sertifikalar.iter().find(|s| s.v3_kimlik == kimlik && s.imzalama_anahtari_ozeti == skd) else {
            continue;
        };
        let Some(imza) = blok.find("-----BEGIN SIGNATURE-----\n").and_then(|b| {
            let govde = &blok[b + "-----BEGIN SIGNATURE-----\n".len()..];
            let e = govde.find("-----END SIGNATURE-----")?;
            b64_coz(&govde[..e])
        }) else {
            continue;
        };
        let tamam = match alg {
            "sha256" => rsa_ham_sha256(&sertifika.imzalama_anahtari, &ozet256, &imza),
            _ => rsa_ham_sha1(&sertifika.imzalama_anahtari, &ozet1, &imza),
        };
        if tamam {
            gecerli.insert(kimlik);
        }
    }
    let gerekli = OTORITELER.len() / 2 + 1;
    if gecerli.len() < gerekli {
        return Err(Hata::ImzaYetersiz { gecerli: gecerli.len(), gerekli });
    }

    // zaman
    let baslik = &metin[..metin.find("\nr ").unwrap_or(metin.len())];
    let va = satir_degeri(baslik, "valid-after ").and_then(zaman::tarih_ayristir).ok_or(Hata::Bozuk("valid-after"))?;
    let fu = satir_degeri(baslik, "fresh-until ").and_then(zaman::tarih_ayristir).ok_or(Hata::Bozuk("fresh-until"))?;
    let vu = satir_degeri(baslik, "valid-until ").and_then(zaman::tarih_ayristir).ok_or(Hata::Bozuk("valid-until"))?;
    if simdi + TOLERANS_SN < va {
        return Err(Hata::Zaman("uzlaşı saatimize göre gelecekte (saat yanlış olabilir)"));
    }
    if simdi > vu + TOLERANS_SN {
        return Err(Hata::Zaman("uzlaşı bir günden fazla eski (yeniden oynatma olabilir ya da saat yanlış)"));
    }

    // röleler
    let govde_sonu = metin.find("\ndirectory-footer\n").unwrap_or(imza_bas);
    let mut roleler: Vec<Role> = Vec::new();
    let mut suanki: Option<Role> = None;
    for satir in metin[..govde_sonu].lines() {
        if let Some(r) = satir.strip_prefix("r ") {
            if let Some(onceki) = suanki.take() {
                roleler.push(onceki);
            }
            let p: Vec<&str> = r.split_ascii_whitespace().collect();
            // microdesc uzlaşısında: ad kimlik tarih saat ip orport dirport (açıklama özeti yok)
            if p.len() < 7 {
                continue;
            }
            let (Some(kimlik), Some(ip), Ok(orport)) = (b64_coz(p[1]), ip_coz(p[4]), p[5].parse::<u16>()) else { continue };
            let Ok(kimlik) = <[u8; 20]>::try_from(kimlik) else { continue };
            suanki = Some(Role { rsa: kimlik, ip, orport, bayraklar: 0, bant: 0, mikro: [0; 32], politika: None });
        } else if let (Some(r), Some(m)) = (suanki.as_mut(), satir.strip_prefix("m ")) {
            if let Some(d) = b64_coz(m).and_then(|v| <[u8; 32]>::try_from(v).ok()) {
                r.mikro = d;
            }
        } else if let (Some(r), Some(s)) = (suanki.as_mut(), satir.strip_prefix("s ")) {
            for b in s.split_ascii_whitespace() {
                r.bayraklar |= match b {
                    "Running" => R_RUNNING,
                    "Valid" => R_VALID,
                    "Fast" => R_FAST,
                    "Stable" => R_STABLE,
                    "Guard" => R_GUARD,
                    "Exit" => R_EXIT,
                    "BadExit" => R_BADEXIT,
                    "V2Dir" => R_V2DIR,
                    _ => 0,
                };
            }
        } else if let (Some(r), Some(p)) = (suanki.as_mut(), satir.strip_prefix("p ")) {
            if r.bayraklar & R_EXIT != 0 {
                r.politika = politika_coz(p);
            }
        } else if let (Some(r), Some(w)) = (suanki.as_mut(), satir.strip_prefix("w ")) {
            if let Some(b) = w.split_ascii_whitespace().find_map(|x| x.strip_prefix("Bandwidth=")) {
                r.bant = b.parse().unwrap_or(0);
            }
        }
    }
    if let Some(onceki) = suanki.take() {
        roleler.push(onceki);
    }
    roleler.retain(|r| r.mikro != [0; 32]);
    if roleler.len() < 1000 {
        return Err(Hata::Bozuk("uzlaşıda çok az röle (bozuk belge?)"));
    }
    Ok(Uzlasi { gecerli_baslangic: va, taze_bitis: fu, gecerlilik_sonu: vu, roleler, gecerli_imza: gecerli.len() })
}

// ---------------------------------------------------------------- röle seçimi

fn agirlikli_sec(roleler: &[Role], adaylar: &[usize]) -> Option<usize> {
    let toplam: u64 = adaylar.iter().map(|&i| roleler[i].bant.max(1) as u64).sum();
    if toplam == 0 {
        return None;
    }
    // sapmasız seçim: rng'den alınan 64 bit, toplamın katı sınırında reddedilir
    let sinir = u64::MAX - (u64::MAX % toplam);
    let mut x = rng::u64();
    while x >= sinir {
        x = rng::u64();
    }
    let mut hedef = x % toplam;
    for &i in adaylar {
        let a = roleler[i].bant.max(1) as u64;
        if hedef < a {
            return Some(i);
        }
        hedef -= a;
    }
    None
}

impl Uzlasi {
    /// (giriş, orta, son) röle dizinleri. Son röle `son_bayrak` taşır (dizin sınaması için V2Dir).
    pub fn yol_sec(&self, son_bayrak: u16, port: Option<u16>) -> Option<[usize; 3]> {
        let temel = R_RUNNING | R_VALID | R_FAST | R_STABLE;
        let uygun = |i: &usize, gerekli: u16| {
            let r = &self.roleler[*i];
            r.bayraklar & (gerekli | R_BADEXIT) == gerekli && r.orport != 0
        };
        let tum: Vec<usize> = (0..self.roleler.len()).collect();
        let giris_adaylari: Vec<usize> = tum.iter().copied().filter(|i| uygun(i, temel | R_GUARD)).collect();
        let giris = agirlikli_sec(&self.roleler, &giris_adaylari)?;
        let ayri = |a: usize, b: usize| self.roleler[a].rsa != self.roleler[b].rsa && self.roleler[a].ip[..2] != self.roleler[b].ip[..2];
        let son_adaylari: Vec<usize> = tum.iter().copied().filter(|i| {
            uygun(i, temel | son_bayrak) && ayri(*i, giris) && port.map_or(true, |p| self.roleler[*i].port_izinli(p))
        }).collect();
        let son = agirlikli_sec(&self.roleler, &son_adaylari)?;
        let orta_adaylari: Vec<usize> =
            tum.iter().copied().filter(|i| uygun(i, R_RUNNING | R_VALID | R_FAST) && ayri(*i, giris) && ayri(*i, son)).collect();
        let orta = agirlikli_sec(&self.roleler, &orta_adaylari)?;
        Some([giris, orta, son])
    }
}

impl Uzlasi {
    /// Çıkış adayları: Exit bayraklı, çalışan, hızlı, kararlı, BadExit olmayan röleler.
    pub fn cikis_adaylari(&self) -> Vec<usize> {
        let gerekli = R_RUNNING | R_VALID | R_FAST | R_STABLE | R_EXIT;
        (0..self.roleler.len()).filter(|&i| self.roleler[i].bayraklar & (gerekli | R_BADEXIT) == gerekli).collect()
    }

    /// Bant genişliğiyle orantılı, yinelemesiz örnekleme.
    pub fn agirlikli_ornekle(&self, adaylar: &[usize], n: usize) -> Vec<usize> {
        let mut kalan: Vec<usize> = adaylar.to_vec();
        let mut secilen = Vec::new();
        while secilen.len() < n && !kalan.is_empty() {
            let Some(i) = agirlikli_sec(&self.roleler, &kalan) else { break };
            secilen.push(i);
            kalan.retain(|&x| x != i);
        }
        secilen
    }

    /// RSA kimliğine göre röle dizini.
    pub fn dizin_bul(&self, rsa: &[u8; 20]) -> Option<usize> {
        self.roleler.iter().position(|r| &r.rsa == rsa)
    }

    fn ayri_roleler(&self, a: usize, b: usize) -> bool {
        self.roleler[a].rsa != self.roleler[b].rsa && self.roleler[a].ip[..2] != self.roleler[b].ip[..2]
    }

    /// `i` rölesi, `son` çıkışıyla birlikte GİRİŞ (guard) olarak kullanılabilir mi?
    pub fn giris_uygun(&self, i: usize, son: usize) -> bool {
        let gerekli = R_RUNNING | R_VALID | R_FAST | R_STABLE | R_GUARD;
        let r = &self.roleler[i];
        r.bayraklar & (gerekli | R_BADEXIT) == gerekli && r.orport != 0 && self.ayri_roleler(i, son)
    }

    /// Bant genişliğiyle orantılı yeni bir giriş rölesi örnekler.
    pub fn giris_ornekle(&self, son: usize) -> Option<usize> {
        let adaylar: Vec<usize> = (0..self.roleler.len()).filter(|&i| self.giris_uygun(i, son)).collect();
        agirlikli_sec(&self.roleler, &adaylar)
    }

    /// Verilen son röleye göre giriş ve orta röleyi seçer (ayrı röle, ayrı /16). `giris` verilirse (oturumun kalıcı
    /// giriş rölesi) o kullanılır; verilmezse yeni örneklenir.
    pub fn yol_tamamla(&self, son: usize, giris: Option<usize>) -> Option<[usize; 3]> {
        let temel = R_RUNNING | R_VALID | R_FAST | R_STABLE;
        let uygun = |i: &usize, gerekli: u16| {
            let r = &self.roleler[*i];
            r.bayraklar & (gerekli | R_BADEXIT) == gerekli && r.orport != 0
        };
        let ayri = |a: usize, b: usize| self.ayri_roleler(a, b);
        let tum: Vec<usize> = (0..self.roleler.len()).collect();
        let _ = temel;
        let giris = match giris {
            Some(g) => g,
            None => self.giris_ornekle(son)?,
        };
        let orta_adaylari: Vec<usize> =
            tum.iter().copied().filter(|i| uygun(i, R_RUNNING | R_VALID | R_FAST) && ayri(*i, giris) && ayri(*i, son)).collect();
        let orta = agirlikli_sec(&self.roleler, &orta_adaylari)?;
        Some([giris, orta, son])
    }
}

/// Mikro-tanımlayıcıdaki "p accept/reject ..." çıkış politikası özeti.
pub fn mikro_politika(metin: &str) -> Option<(bool, Vec<(u16, u16)>)> {
    satir_degeri(metin, "p ").and_then(politika_coz)
}

/// Mikro-tanımlayıcıdan (ntor anahtarı, Ed25519 kimliği).
pub fn mikro_ayristir(metin: &str) -> Option<([u8; 32], [u8; 32])> {
    let ntor = satir_degeri(metin, "ntor-onion-key ").and_then(b64_coz).and_then(|v| <[u8; 32]>::try_from(v).ok())?;
    let ed = satir_degeri(metin, "id ed25519 ").and_then(b64_coz).and_then(|v| <[u8; 32]>::try_from(v).ok())?;
    Some((ntor, ed))
}

/// Yanıt gövdesini bulur; yalnızca 200 durumu kabul edilir.
pub fn http_govde(yanit: &[u8]) -> Result<&[u8], Hata> {
    let basliklar_sonu = yanit.windows(4).position(|w| w == b"\r\n\r\n").ok_or(Hata::Bozuk("HTTP başlık sonu yok"))?;
    let ilk = core::str::from_utf8(&yanit[..yanit.iter().position(|&c| c == b'\r').unwrap_or(0)]).unwrap_or("");
    if !(ilk.starts_with("HTTP/1.0 200") || ilk.starts_with("HTTP/1.1 200")) {
        return Err(Hata::Bozuk("HTTP durumu 200 değil"));
    }
    Ok(&yanit[basliklar_sonu + 4..])
}

#[allow(dead_code)]
pub fn ozet_hex(b: &[u8]) -> String {
    crate::tor::hex(b)
}
