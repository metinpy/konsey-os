//! Açılış (bootstrap): sabitlenmiş yedek/otorite rölelerinden sertifikaları ve imzalı uzlaşıyı indirip doğrular
//! (SARTNAME T4). Buradaki her indirme tek atlamalı CREATE_FAST dizin devresiyle yapılır; gerçek trafik değildir.
//! GİZLİLİK NOTU: açılış sırasında yedek röle, istemcinin IP adresini görür (Tor'un kendi açılışında da böyledir).
use crate::tor_devre::{self, Devre};
use crate::tor_guven::{OTORITELER, YEDEKLER};
use crate::tor_uzlasi::{self as uz, OtoriteSertifikasi, Uzlasi};
use crate::{rng, tcpip, tls, tor, zaman};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use sha2::{Digest, Sha256};
use spin::Mutex;

/// Bir röleye CREATE_FAST dizin devresiyle bağlanır ve tek bir GET yapar; HTTP gövdesini döndürür.
pub async fn hizli_getir(ip: [u8; 4], port: u16, rsa: &[u8; 20], yol: &str, en_fazla: usize) -> Result<Vec<u8>, String> {
    let akis = tcpip::baglan(ip, port).await.map_err(|e| format!("TCP: {:?}", e))?;
    let t = crate::tls_tor::baglan(akis).await.map_err(|e| format!("TLS: {:?}", e))?;
    let b = tor::baglan(t, ip, Some(rsa)).await.map_err(|e| format!("Tor bağlantısı: {:?}", e))?;
    let mut d = Devre::olustur_hizli(b).await.map_err(|e| format!("CREATE_FAST: {:?}", e))?;
    let istek = format!("GET {} HTTP/1.0\r\nAccept-Encoding: identity\r\n\r\n", yol);
    let sonuc = d.dizin_istegi(istek.as_bytes(), en_fazla, en_fazla).await;
    d.kapat().await;
    let (mut yanit, _, _) = sonuc.map_err(|e| format!("dizin isteği: {:?}", e))?;
    let govde = uz::http_govde(&yanit).map_err(|e| format!("HTTP: {:?}", e))?;
    let kayma = govde.as_ptr() as usize - yanit.as_ptr() as usize;
    yanit.drain(..kayma);
    Ok(yanit)
}

/// Sabitlenmiş yedek röleler, sonra otoritelerle sırayla dener (rastgele başlangıç). (gövde, kullanılan IP)
pub async fn yedekten_getir(yol: &str, en_fazla: usize) -> Result<(Vec<u8>, [u8; 4]), String> {
    let mut hedefler: Vec<([u8; 4], u16, [u8; 20])> = YEDEKLER.iter().map(|y| (y.ip, y.orport, y.rsa)).collect();
    let basla = (rng::u64() % hedefler.len() as u64) as usize;
    hedefler.rotate_left(basla);
    hedefler.truncate(8);
    hedefler.extend(OTORITELER.iter().map(|o| (o.ip, o.orport, o.rsa)));
    let mut son_hata = String::from("hiç hedef denenmedi");
    for (ip, port, rsa) in hedefler.into_iter().take(14) {
        // yalnızca çekirdeğe SABİTLENMİŞ röleler: çıkış filtresine kaydedilir
        crate::cikis::izin_ver(ip, port);
        // yanıt vermeyen bir kaynak açılışı sonsuza dek bekletmez; büyük belgeler (uzlaşı) için süre uzun
        let sure = if en_fazla > 1024 * 1024 { 150_000 } else { 45_000 };
        let sonuc = match crate::gorev::zaman_asimi(sure, hizli_getir(ip, port, &rsa, yol, en_fazla)).await {
            Some(s) => s,
            None => Err(String::from("zaman aşımı")),
        };
        match sonuc {
            Ok(g) => return Ok((g, ip)),
            Err(e) => {
                crate::yazdirln!("[açılış]   {}.{}.{}.{}:{} başarısız: {}", ip[0], ip[1], ip[2], ip[3], port, e);
                son_hata = e;
            }
        }
    }
    Err(format!("hiçbir açılış kaynağı yanıt vermedi (son hata: {})", son_hata))
}

pub struct Onyukleme {
    pub sertifikalar: Vec<OtoriteSertifikasi>,
    pub sertifika_metni: String,
    pub uzlasi_metni: String,
    pub uzlasi: Uzlasi,
    pub simdi: u64,
}

/// Sertifikaları ve uzlaşıyı indirir, SABİTLENMİŞ otoritelere karşı doğrular.
pub async fn onyukle() -> Result<Onyukleme, String> {
    let simdi = zaman::simdi_unix();
    let (anahtarlar, kaynak) = yedekten_getir("/tor/keys/all", 512 * 1024).await?;
    let sertifika_metni = String::from_utf8(anahtarlar).map_err(|_| String::from("sertifikalar UTF-8 değil"))?;
    let (sertifikalar, gecersiz) = uz::sertifikalari_dogrula(&sertifika_metni, simdi);
    crate::yazdirln!(
        "[açılış] otorite sertifikaları ({}.{}.{}.{}'den): {} geçerli, {} geçersiz",
        kaynak[0], kaynak[1], kaynak[2], kaynak[3], sertifikalar.len(), gecersiz
    );
    let gerekli = OTORITELER.len() / 2 + 1;
    if sertifikalar.len() < gerekli {
        return Err(format!("yeterli geçerli otorite sertifikası yok ({} < {})", sertifikalar.len(), gerekli));
    }
    let (govde, kaynak) = yedekten_getir("/tor/status-vote/current/consensus-microdesc", 16 * 1024 * 1024).await?;
    let uzlasi_metni = String::from_utf8(govde).map_err(|_| String::from("uzlaşı UTF-8 değil"))?;
    let uzlasi = uz::uzlasi_dogrula(&uzlasi_metni, &sertifikalar, simdi).map_err(|e| format!("uzlaşı doğrulanamadı: {:?}", e))?;
    // güvenilir saat: RTC, doğrulanmış uzlaşının geçerlilik penceresine sıkıştırılır (RTC çok yanlışsa pencere kazanır)
    crate::zaman::guvenilir_ayarla(simdi.clamp(uzlasi.gecerli_baslangic, uzlasi.gecerlilik_sonu));
    crate::yazdirln!(
        "[açılış] UZLAŞI DOĞRULANDI ({}.{}.{}.{}'den): {} bayt, {}/{} otorite imzası geçerli, {} röle",
        kaynak[0], kaynak[1], kaynak[2], kaynak[3], uzlasi_metni.len(), uzlasi.gecerli_imza, OTORITELER.len(), uzlasi.roleler.len()
    );
    Ok(Onyukleme { sertifikalar, sertifika_metni, uzlasi_metni, uzlasi, simdi })
}

/// Mikro-tanımlayıcı gövdesini parçalar; her parça (özet, metin).
pub fn mikro_parcala(metin: &str) -> Vec<([u8; 32], &str)> {
    let mut b: Vec<usize> = metin.match_indices("onion-key\n").map(|(i, _)| i).collect();
    b.push(metin.len());
    b.windows(2)
        .map(|w| {
            let parca = &metin[w[0]..w[1]];
            (Sha256::digest(parca.as_bytes()).into(), parca)
        })
        .collect()
}

/// Uzlaşıdan 3 röle seç, mikro-tanımlayıcılarını getir (özetleri UZLAŞIDAKİYLE doğrula), 3 atlamalı devre kur ve
/// son atlamadan bir mikro-tanımlayıcı çek. Özet metin döndürür.
// ---------------------------------------------------------------- giriş rölesi (guard) kalıcılığı

/// Oturum boyunca kullanılan giriş röleleri: (RSA kimliği, art arda hata sayısı). Tor'da giriş rölesi aylarca sabit
/// tutulur ki bir saldırgan çok sayıda giriş rölesinden trafiği gözleme şansı bulmasın; her devre için YENİ giriş
/// seçmek bu korumayı kaldırır. Bu işletim sisteminde disk yok: kalıcılık yalnızca OTURUM boyunca (RAM'de) sürer;
/// yeniden başlatınca giriş rölesi değişir. (Açılışlar arası kalıcılık için yazılabilir depolama gerekir.)
static GUARDLAR: Mutex<Vec<([u8; 20], u8)>> = Mutex::new(Vec::new());
static SON_DENENEN: Mutex<Option<[u8; 20]>> = Mutex::new(None);
const GUARD_SAYISI: usize = 3;

fn giris_belirle(o: &Onyukleme, son: usize) -> Option<usize> {
    let mut g = GUARDLAR.lock();
    for (rsa, _) in g.iter() {
        if let Some(i) = o.uzlasi.dizin_bul(rsa) {
            if o.uzlasi.giris_uygun(i, son) {
                return Some(i);
            }
        }
    }
    let i = o.uzlasi.giris_ornekle(son)?;
    if g.len() < GUARD_SAYISI {
        g.push((o.uzlasi.roleler[i].rsa, 0));
    }
    Some(i)
}

fn giris_sonucu(rsa: &[u8; 20], basarili: bool) {
    let mut g = GUARDLAR.lock();
    if let Some(p) = g.iter().position(|(r, _)| r == rsa) {
        if basarili {
            g[p].1 = 0;
        } else {
            g[p].1 += 1;
            if g[p].1 >= 2 {
                g.remove(p); // art arda 2 hata: giriş rölesi listeden çıkarılır
            }
        }
    }
}

/// Zaman aşımı (düşürülen devre kurma) giriş aşamasında olduysa girişi suçla.
pub fn giris_zaman_asimi() {
    let son = SON_DENENEN.lock().take();
    if let Some(r) = son {
        giris_sonucu(&r, false);
    }
}

/// Geçerli oturumun giriş röleleri (RSA kimlikleri).
pub fn giris_listesi() -> Vec<[u8; 20]> {
    GUARDLAR.lock().iter().map(|(r, _)| *r).collect()
}

/// İstenen özetlerdeki mikro-tanımlayıcıları indirir. YALNIZCA istenen (imzalı uzlaşıdaki) özetle SHA-256'sı
/// eşleşenler döndürülür; eşleşmeyenler sessizce atılır.
pub async fn mikro_getir(ozetler: &[[u8; 32]]) -> Result<Vec<([u8; 32], String)>, String> {
    let mut yol = String::from("/tor/micro/d/");
    for (i, d) in ozetler.iter().enumerate() {
        if i > 0 {
            yol.push('-');
        }
        yol.push_str(&tor_devre::base64_dolgusuz(d));
    }
    let (govde, _) = yedekten_getir(&yol, 512 * 1024).await?;
    let metin = String::from_utf8(govde).map_err(|_| String::from("mikro-tanımlayıcılar UTF-8 değil"))?;
    Ok(mikro_parcala(&metin)
        .into_iter()
        .filter(|(d, _)| ozetler.contains(d))
        .map(|(d, p)| (d, String::from(p)))
        .collect())
}

/// 3 atlamalı devre kurar. `port` verilirse son röle, o porta izin veren bir ÇIKIŞ olur (politika, özetleri
/// uzlaşıyla doğrulanmış mikro-tanımlayıcılardan okunur); verilmezse `son_bayrak` taşıyan bir röle seçilir.
pub async fn yol_devresi(o: &Onyukleme, son_bayrak: u16, port: Option<u16>) -> Result<(Devre, [uz::Role; 3]), String> {
    let mut bilinen: Vec<([u8; 32], String)> = Vec::new();
    let yol = if let Some(p) = port {
        let adaylar = o.uzlasi.cikis_adaylari();
        let ornek = o.uzlasi.agirlikli_ornekle(&adaylar, 40);
        let ozetler: Vec<[u8; 32]> = ornek.iter().map(|&i| o.uzlasi.roleler[i].mikro).collect();
        bilinen = mikro_getir(&ozetler).await?;
        let izinli: Vec<usize> = ornek
            .into_iter()
            .filter(|&i| {
                bilinen
                    .iter()
                    .find(|(d, _)| *d == o.uzlasi.roleler[i].mikro)
                    .and_then(|(_, m)| uz::mikro_politika(m))
                    .map_or(false, |(kabul, aralik)| aralik.iter().any(|&(a, b)| a <= p && p <= b) == kabul)
            })
            .collect();
        let son = o.uzlasi.agirlikli_ornekle(&izinli, 1).first().copied().ok_or_else(|| String::from("bu porta izin veren çıkış bulunamadı"))?;
        o.uzlasi.yol_tamamla(son, giris_belirle(o, son)).ok_or_else(|| String::from("uygun yol seçilemedi"))?
    } else {
        o.uzlasi.yol_sec(son_bayrak, None).ok_or_else(|| String::from("uygun yol seçilemedi"))?
    };
    let roleler: Vec<&uz::Role> = yol.iter().map(|&i| &o.uzlasi.roleler[i]).collect();
    let eksik: Vec<[u8; 32]> = roleler.iter().map(|r| r.mikro).filter(|d| !bilinen.iter().any(|(b, _)| b == d)).collect();
    if !eksik.is_empty() {
        bilinen.extend(mikro_getir(&eksik).await?);
    }
    let mut anahtarlar = Vec::new();
    for r in &roleler {
        // özet, uzlaşıdaki (imzalı) özetle birebir eşleşmeli (mikro_getir yalnız eşleşenleri döndürür)
        let p = bilinen.iter().find(|(d, _)| *d == r.mikro).ok_or_else(|| String::from("mikro-tanımlayıcı özeti uzlaşıdakiyle eşleşmiyor"))?;
        anahtarlar.push(uz::mikro_ayristir(&p.1).ok_or_else(|| String::from("mikro-tanımlayıcı ayrıştırılamadı"))?);
    }
    crate::yazdirln!(
        "[açılış] seçilen yol: giriş {}.{}.{}.{} -> orta {}.{}.{}.{} -> son {}.{}.{}.{} (mikro-tanımlayıcı özetleri doğrulandı)",
        roleler[0].ip[0], roleler[0].ip[1], roleler[0].ip[2], roleler[0].ip[3],
        roleler[1].ip[0], roleler[1].ip[1], roleler[1].ip[2], roleler[1].ip[3],
        roleler[2].ip[0], roleler[2].ip[1], roleler[2].ip[2], roleler[2].ip[3]
    );
    // devre: giriş rölesi, İMZASI DOĞRULANMIŞ uzlaşıdan seçildi; çıkış filtresine kaydedilir
    crate::cikis::izin_ver(roleler[0].ip, roleler[0].orport);
    let giris_rsa = roleler[0].rsa;
    *SON_DENENEN.lock() = Some(giris_rsa); // giriş aşamasında zaman aşımı olursa suç girişe yüklenir
    let giris_sonuc: Result<Devre, String> = async {
        let akis = tcpip::baglan(roleler[0].ip, roleler[0].orport).await.map_err(|e| format!("TCP: {:?}", e))?;
        let t = crate::tls_tor::baglan(akis).await.map_err(|e| format!("TLS: {:?}", e))?;
        let b = tor::baglan(t, roleler[0].ip, Some(&roleler[0].rsa)).await.map_err(|e| format!("Tor bağlantısı: {:?}", e))?;
        Devre::olustur(b, &roleler[0].rsa, &anahtarlar[0].0).await.map_err(|e| format!("1. atlama: {:?}", e))
    }
    .await;
    *SON_DENENEN.lock() = None;
    let mut d = match giris_sonuc {
        Ok(d) => {
            giris_sonucu(&giris_rsa, true);
            d
        }
        Err(e) => {
            giris_sonucu(&giris_rsa, false);
            return Err(e);
        }
    };
    for n in 1..3 {
        d.uzat(roleler[n].ip, roleler[n].orport, &roleler[n].rsa, &anahtarlar[n].1, &anahtarlar[n].0)
            .await
            .map_err(|e| format!("{}. atlama: {:?}", n + 1, e))?;
    }
    Ok((d, [roleler[0].clone(), roleler[1].clone(), roleler[2].clone()]))
}

pub async fn yol_ve_devre(o: &Onyukleme) -> Result<String, String> {
    let (mut d, yol_roleleri) = yol_devresi(o, uz::R_V2DIR, None).await?;
    let roleler: Vec<&uz::Role> = yol_roleleri.iter().collect();
    // son atlamadan, son rölenin kendi mikro-tanımlayıcısını iste ve özetini doğrula
    let istek = format!(
        "GET /tor/micro/d/{} HTTP/1.0\r\nAccept-Encoding: identity\r\n\r\n",
        tor_devre::base64_dolgusuz(&roleler[2].mikro)
    );
    let sonuc = d.dizin_istegi(istek.as_bytes(), 64 * 1024, 64 * 1024).await;
    d.kapat().await;
    let (yanit, _, _) = sonuc.map_err(|e| format!("devre üzerinden dizin isteği: {:?}", e))?;
    let govde = uz::http_govde(&yanit).map_err(|e| format!("HTTP: {:?}", e))?;
    let ozet: [u8; 32] = Sha256::digest(govde).into();
    if ozet != roleler[2].mikro {
        return Err(String::from("3 atlamalı devreden gelen mikro-tanımlayıcının özeti uzlaşıdakiyle eşleşmiyor"));
    }
    Ok(format!("3 atlamalı devre kuruldu; uzlaşıda imzalı özetle eşleşen mikro-tanımlayıcı devreden alındı ({} bayt)", govde.len()))
}
