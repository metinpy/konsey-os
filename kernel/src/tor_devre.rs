//! Tor devreleri (SARTNAME T3): ntor anahtar anlaşması, CREATE2/EXTEND2, katmanlı (soğan) hücre şifrelemesi,
//! BEGIN_DIR dizin akışı ve kimlik doğrulamalı SENDME (sürüm 1) akış denetimi.
//!
//! Güvenlik notları:
//! - ntor'da röleden gelen AUTH sabit zamanlı karşılaştırılır; uyuşmazlık ya da sıfır paylaşılan sır devreyi REDDEDER.
//! - Her atlamanın kendi AES-128-CTR akışı ve SHA-1 çalışan özeti vardır; "recognized" sıfır olsa bile özet
//!   tutmazsa hücre o atlamaya ait sayılmaz.
//! - Bu aşamada yalnızca dizin akışı (BEGIN_DIR) vardır; dışarı (exit) akışı T5'te.
use crate::rng;
use crate::tor::{Baglanti, Hata, Hucre};
use aes::cipher::{BlockCipherEncrypt, KeyInit};
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha1::{Digest, Sha1};
use sha2::Sha256;

const KOMUT_RELAY: u8 = 3;
const KOMUT_DESTROY: u8 = 4;
const KOMUT_RELAY_EARLY: u8 = 9;
const KOMUT_CREATE_FAST: u8 = 5;
const KOMUT_CREATED_FAST: u8 = 6;
const KOMUT_CREATE2: u8 = 10;
const KOMUT_CREATED2: u8 = 11;

const R_BEGIN: u8 = 1;
const R_BEGIN_DIR: u8 = 13;
const R_DATA: u8 = 2;
const R_END: u8 = 3;
const R_CONNECTED: u8 = 4;
const R_SENDME: u8 = 5;
const R_EXTEND2: u8 = 14;
const R_EXTENDED2: u8 = 15;
const R_TRUNCATED: u8 = 9;

const PROTOID: &[u8] = b"ntor-curve25519-sha256-1";
const RELAY_VERI_EN_COK: usize = 498;
const DEVRE_SENDME_ARALIGI: u32 = 100;
const AKIS_SENDME_ARALIGI: u32 = 50;

// ---------------------------------------------------------------- AES-128-CTR

struct Ctr {
    aes: aes::Aes128,
    sayac: [u8; 16],
    anahtar_akisi: [u8; 16],
    konum: usize,
}

impl Ctr {
    fn yeni(anahtar: &[u8; 16]) -> Self {
        Ctr { aes: aes::Aes128::new(&(*anahtar).into()), sayac: [0; 16], anahtar_akisi: [0; 16], konum: 16 }
    }
    fn sayac_ile(anahtar: &[u8; 16], sayac: [u8; 16]) -> Self {
        Ctr { aes: aes::Aes128::new(&(*anahtar).into()), sayac, anahtar_akisi: [0; 16], konum: 16 }
    }
    fn isle(&mut self, veri: &mut [u8]) {
        for b in veri.iter_mut() {
            if self.konum == 16 {
                let mut blok = aes::Block::from(self.sayac);
                self.aes.encrypt_block(&mut blok);
                self.anahtar_akisi.copy_from_slice(blok.as_slice());
                // 128 bitlik büyük-endian sayaç artırımı
                for i in (0..16).rev() {
                    self.sayac[i] = self.sayac[i].wrapping_add(1);
                    if self.sayac[i] != 0 {
                        break;
                    }
                }
                self.konum = 0;
            }
            *b ^= self.anahtar_akisi[self.konum];
            self.konum += 1;
        }
    }
}

/// NIST SP 800-38A F.5.1 (CTR-AES128): iki blok.
pub fn ctr_kat() -> bool {
    let anahtar: [u8; 16] = [0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf, 0x4f, 0x3c];
    let sayac: [u8; 16] = [0xf0, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xfb, 0xfc, 0xfd, 0xfe, 0xff];
    let mut veri: [u8; 32] = [
        0x6b, 0xc1, 0xbe, 0xe2, 0x2e, 0x40, 0x9f, 0x96, 0xe9, 0x3d, 0x7e, 0x11, 0x73, 0x93, 0x17, 0x2a, 0xae, 0x2d, 0x8a,
        0x57, 0x1e, 0x03, 0xac, 0x9c, 0x9e, 0xb7, 0x6f, 0xac, 0x45, 0xaf, 0x8e, 0x51,
    ];
    let beklenen: [u8; 32] = [
        0x87, 0x4d, 0x61, 0x91, 0xb6, 0x20, 0xe3, 0x26, 0x1b, 0xef, 0x68, 0x64, 0x99, 0x0d, 0xb6, 0xce, 0x98, 0x06, 0xf6,
        0x6b, 0x79, 0x70, 0xfd, 0xff, 0x86, 0x17, 0x18, 0x7b, 0xb9, 0xff, 0xfd, 0xff,
    ];
    let mut c = Ctr::sayac_ile(&anahtar, sayac);
    // parça parça işlemek de aynı sonucu vermeli (hücre sınırlarında akış sürer)
    let (a, b) = veri.split_at_mut(7);
    c.isle(a);
    c.isle(b);
    veri == beklenen
}

// ---------------------------------------------------------------- ntor

fn h(x: &[u8], t: &[u8]) -> [u8; 32] {
    let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(t).expect("HMAC anahtarı");
    m.update(x);
    m.finalize().into_bytes().into()
}

fn sabit_zamanli_esit(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut fark = 0u8;
    for (x, y) in a.iter().zip(b) {
        fark |= x ^ y;
    }
    fark == 0
}

struct NtorDurumu {
    x: [u8; 32],
    xp: [u8; 32],
    kimlik: [u8; 20],
    b: [u8; 32],
}

/// (durum, 84 baytlık el sıkışma verisi: KİMLİK | B | X)
fn ntor_baslat(kimlik: &[u8; 20], b: &[u8; 32]) -> (NtorDurumu, Vec<u8>) {
    let mut x = [0u8; 32];
    rng::doldur(&mut x);
    let xp = x25519_dalek::x25519(x, x25519_dalek::X25519_BASEPOINT_BYTES);
    let mut veri = Vec::with_capacity(84);
    veri.extend_from_slice(kimlik);
    veri.extend_from_slice(b);
    veri.extend_from_slice(&xp);
    (NtorDurumu { x, xp, kimlik: *kimlik, b: *b }, veri)
}

fn ntor_bitir(d: &NtorDurumu, yanit: &[u8]) -> Result<[u8; 72], Hata> {
    if yanit.len() != 64 {
        return Err(Hata::Protokol("ntor yanıtı 64 bayt değil"));
    }
    let y: [u8; 32] = yanit[..32].try_into().unwrap();
    let auth = &yanit[32..64];
    let s1 = x25519_dalek::x25519(d.x, y);
    let s2 = x25519_dalek::x25519(d.x, d.b);
    if s1 == [0u8; 32] || s2 == [0u8; 32] {
        return Err(Hata::Protokol("ntor: sıfır paylaşılan sır (zayıf nokta)"));
    }
    let mut si = Vec::with_capacity(32 * 5 + 20 + PROTOID.len());
    si.extend_from_slice(&s1);
    si.extend_from_slice(&s2);
    si.extend_from_slice(&d.kimlik);
    si.extend_from_slice(&d.b);
    si.extend_from_slice(&d.xp);
    si.extend_from_slice(&y);
    si.extend_from_slice(PROTOID);

    let t_key = b"ntor-curve25519-sha256-1:key_extract";
    let t_verify = b"ntor-curve25519-sha256-1:verify";
    let t_mac = b"ntor-curve25519-sha256-1:mac";
    let m_expand = b"ntor-curve25519-sha256-1:key_expand";

    let anahtar_tohumu = h(&si, t_key);
    let dogrulama = h(&si, t_verify);
    let mut ai = Vec::with_capacity(32 + 20 + 32 * 3 + PROTOID.len() + 6);
    ai.extend_from_slice(&dogrulama);
    ai.extend_from_slice(&d.kimlik);
    ai.extend_from_slice(&d.b);
    ai.extend_from_slice(&y);
    ai.extend_from_slice(&d.xp);
    ai.extend_from_slice(PROTOID);
    ai.extend_from_slice(b"Server");
    let beklenen = h(&ai, t_mac);
    if !sabit_zamanli_esit(&beklenen, auth) {
        return Err(Hata::Protokol("ntor: röle AUTH değeri doğrulanamadı"));
    }
    let hk = Hkdf::<Sha256>::from_prk(&anahtar_tohumu).map_err(|_| Hata::Protokol("HKDF PRK"))?;
    let mut km = [0u8; 72];
    hk.expand(m_expand, &mut km).map_err(|_| Hata::Protokol("HKDF genişletme"))?;
    Ok(km)
}

// ---------------------------------------------------------------- atlama ve devre

struct Atlama {
    df: Sha1,
    db: Sha1,
    kf: Ctr,
    kb: Ctr,
}

impl Atlama {
    /// ntor anahtar malzemesi: Df(20) Db(20) Kf(16) Kb(16)
    fn yeni(km: &[u8; 72]) -> Self {
        Self::tohumlardan(&km[0..20], &km[20..40], km[40..56].try_into().unwrap(), km[56..72].try_into().unwrap())
    }

    fn tohumlardan(df_tohumu: &[u8], db_tohumu: &[u8], kf: &[u8; 16], kb: &[u8; 16]) -> Self {
        let mut df = Sha1::new();
        df.update(df_tohumu);
        let mut db = Sha1::new();
        db.update(db_tohumu);
        Atlama { df, db, kf: Ctr::yeni(kf), kb: Ctr::yeni(kb) }
    }
}

/// KDF-TOR (tor-spec 5.2.1): K = H(K0|0) | H(K0|1) | ...  (SHA-1)
fn kdf_tor(k0: &[u8], uzunluk: usize) -> Vec<u8> {
    let mut k = Vec::with_capacity(uzunluk + 20);
    let mut i = 0u8;
    while k.len() < uzunluk {
        let mut h = Sha1::new();
        h.update(k0);
        h.update([i]);
        k.extend_from_slice(h.finalize().as_slice());
        i += 1;
    }
    k.truncate(uzunluk);
    k
}

pub struct RoleHucresi {
    pub atlama: usize,
    pub komut: u8,
    pub akis: u16,
    pub veri: Vec<u8>,
    /// Bu hücrenin SHA-1 çalışan özeti (SENDME v1 etiketi)
    pub etiket: [u8; 20],
}

pub struct Devre {
    baglanti: Baglanti,
    id: u32,
    atlamalar: Vec<Atlama>,
    alinan_veri_hucresi: u32,
    // --- tek akışlı kullanım (T5) ---
    akis_alinan: u32,
    devre_gonderme: i32,
    akis_gonderme: i32,
    gelen: Vec<u8>,
    akis_bitti: Option<u8>,
    /// Bu devrede kapatılmış akışlar: geç gelen hücreleri yok sayılır (devre yeniden kullanılırken).
    eski_akislar: Vec<u16>,
    /// Gönderilen DATA hücreleri ve çıkışın SENDME ile geri yollaması gereken özetler (her 100. hücre).
    gonderilen_veri: u32,
    beklenen_etiketler: VecDeque<[u8; 20]>,
}

fn rastgele_devre_kimligi() -> u32 {
    loop {
        let mut b = [0u8; 4];
        rng::doldur(&mut b);
        let id = u32::from_be_bytes(b) | 0x8000_0000; // bağlantıyı başlatan taraf: yüksek bit 1
        if id != 0 {
            return id;
        }
    }
}

impl Devre {
    /// Bir röleyle (CREATE2 + ntor) tek atlamalı devre kurar.
    pub async fn olustur(mut baglanti: Baglanti, kimlik: &[u8; 20], ntor_anahtari: &[u8; 32]) -> Result<Devre, Hata> {
        let id = rastgele_devre_kimligi();
        let (durum, hdata) = ntor_baslat(kimlik, ntor_anahtari);
        let mut yuk = Vec::new();
        yuk.extend_from_slice(&2u16.to_be_bytes()); // HTYPE ntor
        yuk.extend_from_slice(&(hdata.len() as u16).to_be_bytes());
        yuk.extend_from_slice(&hdata);
        baglanti.hucre_gonder(&Hucre { devre: id, komut: KOMUT_CREATE2, yuk }).await?;
        for _ in 0..8 {
            let h = baglanti.hucre_al().await?;
            match h.komut {
                0 | 128 => continue,
                KOMUT_DESTROY => return Err(Hata::Protokol("röle devreyi reddetti (DESTROY)")),
                KOMUT_CREATED2 if h.devre == id => {
                    if h.yuk.len() < 2 {
                        return Err(Hata::Protokol("CREATED2 kısa"));
                    }
                    let uz = u16::from_be_bytes([h.yuk[0], h.yuk[1]]) as usize;
                    let yanit = h.yuk.get(2..2 + uz).ok_or(Hata::Protokol("CREATED2 uzunluğu"))?;
                    let km = ntor_bitir(&durum, yanit)?;
                    return Ok(Devre { baglanti, id, atlamalar: alloc::vec![Atlama::yeni(&km)], alinan_veri_hucresi: 0, akis_alinan: 0, devre_gonderme: 1000, akis_gonderme: 500, gelen: Vec::new(), akis_bitti: None, eski_akislar: Vec::new(), gonderilen_veri: 0, beklenen_etiketler: VecDeque::new() });
                }
                k => return Err(Hata::BeklenmeyenHucre(k)),
            }
        }
        Err(Hata::Protokol("CREATED2 gelmedi"))
    }

    /// CREATE_FAST ile tek atlamalı devre: ntor anahtarı gerektirmez; güvenlik, doğrulanmış TLS+Tor bağlantısının
    /// kimlik doğrulamasına dayanır (ileriye dönük gizlilik YOK). Yalnızca açılış/dizin istekleri içindir
    /// (Tor da dizin otoritelerine/yedek rölelere böyle bağlanır); gerçek trafik asla bu devreden geçmez.
    pub async fn olustur_hizli(mut baglanti: Baglanti) -> Result<Devre, Hata> {
        let id = rastgele_devre_kimligi();
        let mut x = [0u8; 20];
        rng::doldur(&mut x);
        baglanti.hucre_gonder(&Hucre { devre: id, komut: KOMUT_CREATE_FAST, yuk: x.to_vec() }).await?;
        for _ in 0..8 {
            let h = baglanti.hucre_al().await?;
            match h.komut {
                0 | 128 => continue,
                KOMUT_DESTROY => return Err(Hata::Protokol("röle CREATE_FAST'i reddetti (DESTROY)")),
                KOMUT_CREATED_FAST if h.devre == id => {
                    if h.yuk.len() < 40 {
                        return Err(Hata::Protokol("CREATED_FAST kısa"));
                    }
                    let y = &h.yuk[..20];
                    let kh = &h.yuk[20..40];
                    let mut k0 = Vec::with_capacity(40);
                    k0.extend_from_slice(&x);
                    k0.extend_from_slice(y);
                    let k = kdf_tor(&k0, 92);
                    if !sabit_zamanli_esit(&k[..20], kh) {
                        return Err(Hata::Protokol("CREATED_FAST: KH doğrulanamadı"));
                    }
                    let atlama = Atlama::tohumlardan(&k[20..40], &k[40..60], k[60..76].try_into().unwrap(), k[76..92].try_into().unwrap());
                    return Ok(Devre { baglanti, id, atlamalar: alloc::vec![atlama], alinan_veri_hucresi: 0, akis_alinan: 0, devre_gonderme: 1000, akis_gonderme: 500, gelen: Vec::new(), akis_bitti: None, eski_akislar: Vec::new(), gonderilen_veri: 0, beklenen_etiketler: VecDeque::new() });
                }
                k => return Err(Hata::BeklenmeyenHucre(k)),
            }
        }
        Err(Hata::Protokol("CREATED_FAST gelmedi"))
    }

    pub fn atlama_sayisi(&self) -> usize {
        self.atlamalar.len()
    }

    async fn role_gonder(&mut self, hedef: usize, komut: u8, akis: u16, veri: &[u8], erken: bool) -> Result<(), Hata> {
        if veri.len() > RELAY_VERI_EN_COK || hedef >= self.atlamalar.len() {
            return Err(Hata::Protokol("relay hücresi: geçersiz boyut/atlama"));
        }
        let mut yuk = alloc::vec![0u8; 509];
        yuk[0] = komut;
        yuk[3..5].copy_from_slice(&akis.to_be_bytes());
        yuk[9..11].copy_from_slice(&(veri.len() as u16).to_be_bytes());
        yuk[11..11 + veri.len()].copy_from_slice(veri);
        // çalışan özet: özet alanı sıfırken hesaplanır
        let a = &mut self.atlamalar[hedef];
        a.df.update(&yuk);
        let ozet = a.df.clone().finalize();
        yuk[5..9].copy_from_slice(&ozet.as_slice()[..4]);
        if komut == R_DATA {
            self.gonderilen_veri += 1;
            if self.gonderilen_veri % DEVRE_SENDME_ARALIGI == 0 {
                let mut etiket = [0u8; 20];
                etiket.copy_from_slice(ozet.as_slice());
                self.beklenen_etiketler.push_back(etiket);
            }
        }
        for i in (0..=hedef).rev() {
            self.atlamalar[i].kf.isle(&mut yuk);
        }
        let k = if erken { KOMUT_RELAY_EARLY } else { KOMUT_RELAY };
        self.baglanti.hucre_gonder(&Hucre { devre: self.id, komut: k, yuk }).await
    }

    async fn role_al(&mut self) -> Result<RoleHucresi, Hata> {
        loop {
            let h = self.baglanti.hucre_al().await?;
            match h.komut {
                0 | 128 => continue,
                KOMUT_DESTROY => return Err(Hata::Protokol("devre yıkıldı (DESTROY)")),
                KOMUT_RELAY if h.devre == self.id => {
                    let mut yuk = h.yuk;
                    if yuk.len() != 509 {
                        return Err(Hata::Protokol("relay hücresi 509 bayt değil"));
                    }
                    for i in 0..self.atlamalar.len() {
                        self.atlamalar[i].kb.isle(&mut yuk);
                        if yuk[1] == 0 && yuk[2] == 0 {
                            let alinan = [yuk[5], yuk[6], yuk[7], yuk[8]];
                            let mut sifirli = yuk.clone();
                            sifirli[5..9].fill(0);
                            let mut deneme = self.atlamalar[i].db.clone();
                            deneme.update(&sifirli);
                            let ozet = deneme.clone().finalize();
                            if ozet.as_slice()[..4] == alinan {
                                self.atlamalar[i].db = deneme;
                                let uz = u16::from_be_bytes([yuk[9], yuk[10]]) as usize;
                                if uz > RELAY_VERI_EN_COK {
                                    return Err(Hata::Protokol("relay uzunluğu geçersiz"));
                                }
                                let mut etiket = [0u8; 20];
                                etiket.copy_from_slice(ozet.as_slice());
                                return Ok(RoleHucresi {
                                    atlama: i,
                                    komut: yuk[0],
                                    akis: u16::from_be_bytes([yuk[3], yuk[4]]),
                                    veri: yuk[11..11 + uz].to_vec(),
                                    etiket,
                                });
                            }
                        }
                    }
                    return Err(Hata::Protokol("relay hücresi hiçbir atlamaya ait değil (özet uyuşmuyor)"));
                }
                k => return Err(Hata::BeklenmeyenHucre(k)),
            }
        }
    }

    /// Devre düzeyinde SENDME: sürüm 1 olmalı ve etiketi, gerçekten gönderdiğimiz sıradaki 100. hücrenin özeti
    /// olmalı. Beklenmeyen ya da uydurma SENDME devreyi düşürür (görmediği veriyi "aldım" diyen röle).
    fn devre_sendme(&mut self, veri: &[u8]) -> Result<(), Hata> {
        let beklenen = self.beklenen_etiketler.pop_front().ok_or(Hata::Protokol("beklenmeyen SENDME"))?;
        if veri.len() < 23 || veri[0] != 1 || veri[1..3] != [0, 20] || !sabit_zamanli_esit(&veri[3..23], &beklenen) {
            return Err(Hata::Protokol("SENDME etiketi doğrulanamadı"));
        }
        self.devre_gonderme += DEVRE_SENDME_ARALIGI as i32;
        Ok(())
    }

    /// Devreyi bir atlama daha uzatır (EXTEND2, RELAY_EARLY içinde).
    pub async fn uzat(&mut self, ip: [u8; 4], port: u16, rsa: &[u8; 20], ed: &[u8; 32], ntor: &[u8; 32]) -> Result<(), Hata> {
        let (durum, hdata) = ntor_baslat(rsa, ntor);
        let mut v = Vec::new();
        v.push(3); // NSPEC
        v.extend_from_slice(&[0, 6]);
        v.extend_from_slice(&ip);
        v.extend_from_slice(&port.to_be_bytes());
        v.extend_from_slice(&[2, 20]);
        v.extend_from_slice(rsa);
        v.extend_from_slice(&[3, 32]);
        v.extend_from_slice(ed);
        v.extend_from_slice(&2u16.to_be_bytes());
        v.extend_from_slice(&(hdata.len() as u16).to_be_bytes());
        v.extend_from_slice(&hdata);
        let son = self.atlamalar.len() - 1;
        self.role_gonder(son, R_EXTEND2, 0, &v, true).await?;
        let r = self.role_al().await?;
        match r.komut {
            R_EXTENDED2 if r.atlama == son => {
                if r.veri.len() < 2 {
                    return Err(Hata::Protokol("EXTENDED2 kısa"));
                }
                let uz = u16::from_be_bytes([r.veri[0], r.veri[1]]) as usize;
                let yanit = r.veri.get(2..2 + uz).ok_or(Hata::Protokol("EXTENDED2 uzunluğu"))?;
                let km = ntor_bitir(&durum, yanit)?;
                self.atlamalar.push(Atlama::yeni(&km));
                Ok(())
            }
            R_TRUNCATED => Err(Hata::Protokol("devre uzatılamadı (TRUNCATED)")),
            _ => Err(Hata::Protokol("EXTEND2'ye beklenmeyen yanıt")),
        }
    }

    /// Son atlamanın dizin hizmetinden (BEGIN_DIR) bir HTTP isteği yapar; ham yanıtı (başlıklar dahil) döndürür.
    /// Kimlik doğrulamalı SENDME ile akış denetimi yapar.
    pub async fn dizin_istegi(&mut self, istek: &[u8], en_fazla: usize, sakla: usize) -> Result<(Vec<u8>, usize, u32), Hata> {
        let son = self.atlamalar.len() - 1;
        let mut ak = [0u8; 2];
        rng::doldur(&mut ak);
        let akis = (u16::from_be_bytes(ak) % 60000) + 1;
        self.role_gonder(son, R_BEGIN_DIR, akis, &[], false).await?;
        let r = self.role_al().await?;
        if r.komut != R_CONNECTED || r.akis != akis {
            crate::yazdirln!(
                "[tor_devre] BEGIN_DIR yanıtı: komut {} akış {} (beklenen akış {}) atlama {} veri {:?}",
                r.komut, r.akis, akis, r.atlama, &r.veri[..r.veri.len().min(8)]
            );
            return Err(Hata::Protokol("BEGIN_DIR'e CONNECTED gelmedi"));
        }
        for parca in istek.chunks(RELAY_VERI_EN_COK) {
            self.role_gonder(son, R_DATA, akis, parca, false).await?;
        }
        let mut yanit = Vec::new();
        let mut toplam = 0usize;
        let mut akis_sayaci = 0u32;
        let mut gonderilen_sendme = 0u32;
        loop {
            let r = self.role_al().await?;
            if r.akis != akis && !(r.akis == 0 && r.komut == R_SENDME) {
                return Err(Hata::Protokol("beklenmeyen akış kimliği"));
            }
            match r.komut {
                R_DATA => {
                    if r.atlama != son {
                        return Err(Hata::Protokol("DATA beklenmeyen atlamadan"));
                    }
                    toplam += r.veri.len();
                    if yanit.len() < sakla {
                        let kalan = sakla - yanit.len();
                        yanit.extend_from_slice(&r.veri[..r.veri.len().min(kalan)]);
                    }
                    if toplam > en_fazla {
                        return Err(Hata::Protokol("dizin yanıtı sınırı aştı"));
                    }
                    self.alinan_veri_hucresi += 1;
                    akis_sayaci += 1;
                    if self.alinan_veri_hucresi % DEVRE_SENDME_ARALIGI == 0 {
                        // sürüm 1: sürüm(1) | veri uzunluğu(2) | etiket (bu hücrenin özeti)
                        let mut v = Vec::with_capacity(23);
                        v.push(1);
                        v.extend_from_slice(&20u16.to_be_bytes());
                        v.extend_from_slice(&r.etiket);
                        self.role_gonder(son, R_SENDME, 0, &v, false).await?;
                        gonderilen_sendme += 1;
                    }
                    if akis_sayaci % AKIS_SENDME_ARALIGI == 0 {
                        self.role_gonder(son, R_SENDME, akis, &[], false).await?;
                    }
                }
                R_SENDME if r.akis == 0 => self.devre_sendme(&r.veri)?,
                R_SENDME => {}
                R_END => return Ok((yanit, toplam, gonderilen_sendme)),
                _ => return Err(Hata::Protokol("dizin akışında beklenmeyen relay komutu")),
            }
        }
    }

    // ------------------------------------------------------------ dışarı akış (T5)

    /// Son atlama (çıkış) üzerinden `adres` ("ana_bilgisayar:port") için akış açar. Ad çözümlemesini ÇIKIŞ yapar;
    /// bizden DNS çıkmaz. Akış kimliğini döndürür.
    pub async fn akis_ac(&mut self, adres: &str) -> Result<u16, Hata> {
        if adres.len() > 400 || adres.bytes().any(|b| b == 0) {
            return Err(Hata::Protokol("geçersiz hedef adresi"));
        }
        let son = self.atlamalar.len() - 1;
        let mut ak = [0u8; 2];
        rng::doldur(&mut ak);
        let akis = (u16::from_be_bytes(ak) % 60000) + 1;
        let mut v = adres.as_bytes().to_vec();
        v.push(0);
        v.extend_from_slice(&0u32.to_be_bytes()); // bayraklar: yalnız IPv4 tercihi yok, varsayılan
        self.role_gonder(son, R_BEGIN, akis, &v, false).await?;
        self.akis_alinan = 0;
        self.akis_gonderme = 500;
        self.gelen.clear();
        self.akis_bitti = None;
        loop {
            let r = self.role_al().await?;
            if self.eski_hucre(&r).await? {
                continue;
            }
            match r.komut {
                R_CONNECTED if r.akis == akis && r.atlama == son => return Ok(akis),
                R_END if r.akis == akis => return Err(Hata::AkisReddedildi(r.veri.first().copied().unwrap_or(0))),
                R_SENDME if r.akis == 0 => self.devre_sendme(&r.veri)?,
                R_SENDME => {}
                _ => return Err(Hata::Protokol("BEGIN'e beklenmeyen yanıt")),
            }
        }
    }

    /// Bir relay hücresi okuyup durumu günceller (DATA -> tampon, END, SENDME'ler).
    async fn bir_hucre_isle(&mut self, akis: u16) -> Result<(), Hata> {
        let son = self.atlamalar.len() - 1;
        let r = self.role_al().await?;
        if r.atlama != son {
            return Err(Hata::Protokol("relay hücresi beklenmeyen atlamadan"));
        }
        if self.eski_hucre(&r).await? {
            return Ok(());
        }
        match r.komut {
            R_DATA if r.akis == akis => {
                if self.gelen.len() + r.veri.len() > 8 * 1024 * 1024 {
                    return Err(Hata::Protokol("alım tamponu sınırı aşıldı"));
                }
                self.gelen.extend_from_slice(&r.veri);
                self.alinan_veri_hucresi += 1;
                self.akis_alinan += 1;
                if self.alinan_veri_hucresi % DEVRE_SENDME_ARALIGI == 0 {
                    let mut v = Vec::with_capacity(23);
                    v.push(1);
                    v.extend_from_slice(&20u16.to_be_bytes());
                    v.extend_from_slice(&r.etiket);
                    self.role_gonder(son, R_SENDME, 0, &v, false).await?;
                }
                if self.akis_alinan % AKIS_SENDME_ARALIGI == 0 {
                    self.role_gonder(son, R_SENDME, akis, &[], false).await?;
                }
            }
            R_END if r.akis == akis => self.akis_bitti = Some(r.veri.first().copied().unwrap_or(0)),
            R_SENDME if r.akis == 0 => self.devre_sendme(&r.veri)?,
            R_SENDME if r.akis == akis => self.akis_gonderme += AKIS_SENDME_ARALIGI as i32,
            _ => return Err(Hata::Protokol("akışta beklenmeyen relay hücresi")),
        }
        Ok(())
    }

    /// Akışa veri yazar; gönderme penceresi dolarsa karşı tarafın SENDME'ini bekler.
    pub async fn akis_yaz(&mut self, akis: u16, veri: &[u8]) -> Result<(), Hata> {
        let son = self.atlamalar.len() - 1;
        for parca in veri.chunks(RELAY_VERI_EN_COK) {
            while self.akis_gonderme <= 0 || self.devre_gonderme <= 0 {
                if self.akis_bitti.is_some() {
                    return Err(Hata::Protokol("akış kapandı"));
                }
                self.bir_hucre_isle(akis).await?;
            }
            self.role_gonder(son, R_DATA, akis, parca, false).await?;
            self.akis_gonderme -= 1;
            self.devre_gonderme -= 1;
        }
        Ok(())
    }

    /// Akıştan okur; 0 = karşı taraf akışı kapattı (END).
    pub async fn akis_oku(&mut self, akis: u16, tampon: &mut [u8]) -> Result<usize, Hata> {
        loop {
            if !self.gelen.is_empty() {
                let n = self.gelen.len().min(tampon.len());
                tampon[..n].copy_from_slice(&self.gelen[..n]);
                self.gelen.drain(..n);
                return Ok(n);
            }
            if self.akis_bitti.is_some() {
                return Ok(0);
            }
            self.bir_hucre_isle(akis).await?;
        }
    }

    /// Kapatılmış bir akışa ait hücre mi? Veri hücresi devre penceresinden düşüldüğü için yine sayılır.
    async fn eski_hucre(&mut self, r: &RoleHucresi) -> Result<bool, Hata> {
        if r.akis == 0 || !self.eski_akislar.contains(&r.akis) {
            return Ok(false);
        }
        if r.komut == R_DATA {
            self.alinan_veri_hucresi += 1;
            if self.alinan_veri_hucresi % DEVRE_SENDME_ARALIGI == 0 {
                let mut v = Vec::with_capacity(23);
                v.push(1);
                v.extend_from_slice(&20u16.to_be_bytes());
                v.extend_from_slice(&r.etiket);
                let son = self.atlamalar.len() - 1;
                self.role_gonder(son, R_SENDME, 0, &v, false).await?;
            }
        }
        Ok(true)
    }

    /// Akışı kapatır ama devreyi açık bırakır (aynı siteye sonraki istek için). `false`: devre saklanmamalı.
    pub async fn akis_birak(&mut self, akis: u16) -> bool {
        let son = self.atlamalar.len() - 1;
        if self.akis_bitti.is_none() && self.role_gonder(son, R_END, akis, &[6], false).await.is_err() {
            return false;
        }
        self.eski_akislar.push(akis);
        self.gelen.clear();
        self.akis_bitti = None;
        self.eski_akislar.len() < 64
    }

    /// Akışı bizden kapatır (END, sebep DONE) ve devreyi yıkar.
    pub async fn akis_kapat(mut self, akis: u16) {
        let son = self.atlamalar.len() - 1;
        let _ = self.role_gonder(son, R_END, akis, &[6], false).await;
        self.baglanti.kapat().await;
    }

    pub async fn kapat(self) {
        self.baglanti.kapat().await;
    }
}

// ---------------------------------------------------------------- yardımcılar

/// Dolgusuz standart base64 (dizin özetlerini karşılaştırmak için).
pub fn base64_dolgusuz(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for p in b.chunks(3) {
        let n = (p[0] as u32) << 16 | (*p.get(1).unwrap_or(&0) as u32) << 8 | *p.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        if p.len() > 1 {
            s.push(T[(n >> 6) as usize & 63] as char);
        }
        if p.len() > 2 {
            s.push(T[n as usize & 63] as char);
        }
    }
    s
}

/// Aynı ntor anahtarıyla ama bilerek bozulmuş bir AUTH ile bitirmeyi dener: reddedilmeli.
pub fn ntor_olumsuz_sinama() -> bool {
    // Rastgele "röle": gerçek bir X25519 anahtarı ve yanlış AUTH ile ntor_bitir ÇALIŞMAMALI.
    let mut b_gizli = [0u8; 32];
    rng::doldur(&mut b_gizli);
    let b = x25519_dalek::x25519(b_gizli, x25519_dalek::X25519_BASEPOINT_BYTES);
    let kimlik = [7u8; 20];
    let (durum, _) = ntor_baslat(&kimlik, &b);
    let mut y_gizli = [0u8; 32];
    rng::doldur(&mut y_gizli);
    let y = x25519_dalek::x25519(y_gizli, x25519_dalek::X25519_BASEPOINT_BYTES);
    let mut yanit = Vec::new();
    yanit.extend_from_slice(&y);
    yanit.extend_from_slice(&[0u8; 32]); // yanlış AUTH
    let yanlis_auth_reddedildi = ntor_bitir(&durum, &yanit).is_err();
    // sıfır nokta (düşük dereceli) Y reddedilmeli
    let mut sifir_y = Vec::new();
    sifir_y.extend_from_slice(&[0u8; 32]);
    sifir_y.extend_from_slice(&[0u8; 32]);
    let sifir_reddedildi = ntor_bitir(&durum, &sifir_y).is_err();
    // kısa yanıt reddedilmeli
    let kisa_reddedildi = ntor_bitir(&durum, &[0u8; 63]).is_err();
    yanlis_auth_reddedildi && sifir_reddedildi && kisa_reddedildi
}
