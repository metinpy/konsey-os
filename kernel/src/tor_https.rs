//! Tor üzerinden HTTPS (SARTNAME T5 sonrası): `tor_baglan` akışı + web kipi TLS (gerçek sertifika doğrulaması).
//! İstek HTTP/1.0 ile yapılır (parçalı aktarım yok; yanıt bağlantı kapanana kadar gelir). Ad çözümlemeyi çıkış rölesi
//! yapar. İstemci tanımlayıcısı Tor Browser'ınkiyle aynıdır (anonimlik kümesi: tek tip User-Agent).
//! SINIRLAR: sıkıştırma yok (identity), 2 MiB üst sınır, JavaScript yok. Yönlendirme (yalnızca https), GET/POST ve
//! RAM'de oturum çerezleri vardır.
//! Kök sertifikalar `webpki-roots` (Mozilla) paketinden gelir; bu paket denetlenmemiş bir tedarik zinciri bağımlılığıdır.
use crate::tls::{self, BaytAkisi};
use crate::tor_akis;
use crate::tor_dizin::Onyukleme;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;
use spin::Mutex;

pub struct Yanit {
    pub durum: String,
    pub basliklar: String,
    pub govde: Vec<u8>,
}

const EN_FAZLA: usize = 2 * 1024 * 1024;
/// Bağlantı kurulduktan sonra TLS, yazma ve her okuma için sessizlik sınırı: takılan devre beklenmez.
const SESSIZLIK_MS: u64 = 30_000;
const KULLANICI_AJANI: &str = "Mozilla/5.0 (Windows NT 10.0; rv:128.0) Gecko/20100101 Firefox/128.0";

/// SINAMA: `baglanti_adresi:443`'e Tor üzerinden bağlanır, ama sertifikayı `dogrulama_adi` adına göre doğrular.
/// Yalnızca TLS el sıkışmasını dener; Ok(sürüm) = sertifika KABUL EDİLDİ, Err = sebep.
pub async fn el_sikisma_dene(o: &Onyukleme, baglanti_adresi: &str, dogrulama_adi: &str) -> Result<&'static str, String> {
    let akis = tor_akis::tor_baglan(o, baglanti_adresi, 443).await?;
    match tls::baglan_web(akis, dogrulama_adi).await {
        Ok(t) => {
            t.kapat().await;
            Ok(tls::son_surum())
        }
        Err(e) => Err(format!("{:?}", e)),
    }
}

impl Yanit {
    /// Başlık değeri (büyük/küçük harf duyarsız), ör. "content-type".
    pub fn baslik(&self, ad: &str) -> Option<&str> {
        self.basliklar.lines().skip(1).find_map(|l| {
            let (a, d) = l.split_once(':')?;
            if a.trim().eq_ignore_ascii_case(ad) {
                Some(d.trim())
            } else {
                None
            }
        })
    }

    pub fn durum_kodu(&self) -> u16 {
        self.durum.split_whitespace().nth(1).and_then(|k| k.parse().ok()).unwrap_or(0)
    }
}

// ---------------------------------------------------------------- çerezler (yalnızca RAM, oturum boyunca)

/// Çerez kavanozu: ana bilgisayar -> (ad, değer). YALNIZCA RAM'de; yeniden başlatınca/kapatınca silinir. Yalnızca
/// sayfanın kendi ana bilgisayarına gönderilir (Domain özniteliği yok sayılır, "host-only"); üçüncü taraf kaynak
/// yüklenmediği için üçüncü taraf çerezi oluşmaz. Süre/Secure/HttpOnly/SameSite yok sayılır (yalnızca Max-Age=0 siler).
static CEREZLER: Mutex<BTreeMap<String, Vec<(String, String)>>> = Mutex::new(BTreeMap::new());
const CEREZ_HOST_EN_FAZLA: usize = 50;
const CEREZ_ANAHTAR_EN_FAZLA: usize = 30;

pub fn cerezleri_sil() {
    tor_akis::devreleri_unut();
    CEREZLER.lock().clear();
}

/// (ana bilgisayar, çerez sayısı) listesi.
pub fn cerez_ozeti() -> Vec<(String, usize)> {
    CEREZLER.lock().iter().map(|(h, v)| (h.clone(), v.len())).collect()
}

fn cerez_header(host: &str) -> Option<String> {
    let c = CEREZLER.lock();
    let v = c.get(host)?;
    if v.is_empty() {
        return None;
    }
    let parcalar: Vec<String> = v.iter().map(|(a, d)| format!("{}={}", a, d)).collect();
    Some(parcalar.join("; "))
}

fn cerez_kaydet(host: &str, set_cookie: &str) {
    let mut parcalar = set_cookie.split(';');
    let Some((ad, deger)) = parcalar.next().and_then(|p| p.split_once('=')) else { return };
    let (ad, deger) = (ad.trim(), deger.trim());
    if ad.is_empty() || ad.len() > 100 || deger.len() > 4096 {
        return;
    }
    let sil = parcalar.any(|p| {
        let p = p.trim().to_ascii_lowercase();
        p == "max-age=0" || p.starts_with("max-age=-")
    }) || deger.is_empty() && false;
    let mut c = CEREZLER.lock();
    if !c.contains_key(host) && c.len() >= CEREZ_HOST_EN_FAZLA {
        return;
    }
    let v = c.entry(String::from(host)).or_default();
    v.retain(|(a, _)| a != ad);
    if !sil && v.len() < CEREZ_ANAHTAR_EN_FAZLA {
        v.push((String::from(ad), String::from(deger)));
    }
}

/// Açılış sınaması: çerez kavanozu (kaydet, üzerine yaz, Max-Age=0 ile sil, ana bilgisayar yalıtımı).
pub fn cerez_sinama() -> bool {
    let h = "sinama.test";
    let diger = "baska.test";
    cerez_kaydet(h, "a=1; Path=/; HttpOnly; Secure");
    cerez_kaydet(h, "b=2");
    let ilk = cerez_header(h) == Some(String::from("a=1; b=2"));
    cerez_kaydet(h, "a=3");
    let uzerine = cerez_header(h) == Some(String::from("b=2; a=3"));
    cerez_kaydet(h, "b=; Max-Age=0");
    let silindi = cerez_header(h) == Some(String::from("a=3"));
    let yalitim = cerez_header(diger).is_none();
    {
        let mut c = CEREZLER.lock();
        c.remove(h);
    }
    ilk && uzerine && silindi && yalitim && cerez_header(h).is_none()
}

impl Yanit {
    /// Aynı adlı tüm başlıkların değerleri (ör. birden çok Set-Cookie).
    pub fn basliklar_hepsi(&self, ad: &str) -> Vec<&str> {
        self.basliklar
            .lines()
            .skip(1)
            .filter_map(|l| {
                let (a, d) = l.split_once(':')?;
                if a.trim().eq_ignore_ascii_case(ad) {
                    Some(d.trim())
                } else {
                    None
                }
            })
            .collect()
    }
}

// ---------------------------------------------------------------- istekler

/// Tam bir URL'yi (`https://...`; `http://` https'e yükseltilir) getirir; en çok 5 yönlendirmeyi izler.
/// Döner: (son yanıt, son URL).
pub async fn getir_yonlendirmeli(o: &Onyukleme, url: &str) -> Result<(Yanit, String), String> {
    istek_yonlendirmeli(o, url, "GET", None).await
}

/// `metot` ("GET"/"POST") ile istek yapar ve yönlendirmeleri izler. 301/302/303 sonrası GET'e geçilir (gövde atılır);
/// 307/308 metodu ve gövdeyi korur. Her adım YENİ bir devredir. Yalnızca https.
pub async fn istek_yonlendirmeli(o: &Onyukleme, url: &str, metot: &str, govde: Option<Vec<u8>>) -> Result<(Yanit, String), String> {
    let mut simdiki = String::from(url);
    let mut metot = String::from(metot);
    let mut govde = govde;
    for _ in 0..6 {
        let (host, port, yol) = crate::html::url_ayristir(&simdiki).ok_or_else(|| format!("geçersiz adres: {}", simdiki))?;
        // Geçici (ağ/çıkış) hataları YENİ devreyle en çok 3 kez denenir. Sertifika hataları, geçersiz adres ve kalıcı
        // çıkış retleri (ad çözülemedi, çıkış politikası) ASLA yeniden denenmez: güvenlik/doğruluk hatalarıdır.
        let mut y: Option<Yanit> = None;
        let mut son_hata = String::new();
        // POST sunucuya ulaşmış olabilir: yazıldıktan sonra KENDİLİĞİNDEN yeniden gönderilmez.
        let gonderildi = Cell::new(false);
        for deneme in 1..=3 {
            let sonuc = crate::gorev::zaman_asimi(120_000, istek_ic(o, &host, port, &yol, &metot, govde.as_deref(), true, EN_FAZLA, &gonderildi)).await;
            match sonuc {
                Some(Ok(r)) => {
                    y = Some(r);
                    break;
                }
                Some(Err(e)) => {
                    let kalici = e.contains("InvalidCertificate") || e.contains("AkisReddedildi(2)") || e.contains("AkisReddedildi(4)");
                    son_hata = e;
                    if kalici {
                        return Err(son_hata);
                    }
                }
                None => son_hata = String::from("sayfa getirme zaman aşımı (120 sn)"),
            }
            if metot == "POST" && gonderildi.get() {
                return Err(format!("{} (form gönderilmiş olabilir; kendiliğinden tekrarlanmadı)", son_hata));
            }
            crate::yazdirln!("\x03[https] deneme {} başarısız: {}; yeni devreyle yeniden deneniyor...\x02", deneme, son_hata);
        }
        let y = y.ok_or(son_hata)?;
        let kod = y.durum_kodu();
        if matches!(kod, 301 | 302 | 303 | 307 | 308) {
            let konum = y.baslik("location").ok_or_else(|| String::from("yönlendirme var ama Location başlığı yok"))?;
            let tam = crate::html::url_coz(&host, &yol, konum).ok_or_else(|| format!("yönlendirme hedefi geçersiz: {}", konum))?;
            if matches!(kod, 301 | 302 | 303) {
                metot = String::from("GET");
                govde = None;
            }
            if tam.to_ascii_lowercase().starts_with("http://") {
                // düz HTTP'ye DÜŞÜRME yok: https'e yükselt
                simdiki = format!("https://{}", &tam[7..]);
            } else {
                simdiki = tam;
            }
            continue;
        }
        return Ok((y, format!("https://{}{}{}", host, if port == 443 { String::new() } else { format!(":{}", port) }, yol)));
    }
    Err(String::from("çok fazla yönlendirme"))
}

/// `https://ana_bilgisayar<yol>` adresini Tor üzerinden getirir. Sertifika doğrulanamazsa Err döner.
pub async fn https_getir(o: &Onyukleme, ana_bilgisayar: &str, yol: &str) -> Result<Yanit, String> {
    https_istek(o, ana_bilgisayar, 443, yol, "GET", None).await
}

pub async fn https_getir_port(o: &Onyukleme, ana_bilgisayar: &str, port: u16, yol: &str) -> Result<Yanit, String> {
    https_istek(o, ana_bilgisayar, port, yol, "GET", None).await
}

/// Tek bir HTTPS isteği (yönlendirme izlemez). Çerez kavanozundan Cookie gönderir, Set-Cookie'leri kaydeder.
pub async fn https_istek(o: &Onyukleme, ana_bilgisayar: &str, port: u16, yol: &str, metot: &str, govde: Option<&[u8]>) -> Result<Yanit, String> {
    istek_ic(o, ana_bilgisayar, port, yol, metot, govde, true, EN_FAZLA, &Cell::new(false)).await
}

/// Sayfadaki bir resmi indirir: çerez GÖNDERİLMEZ ve KAYDEDİLMEZ (üçüncü taraf izlemesine karşı), en çok 3 adım.
pub async fn resim_getir(o: &Onyukleme, url: &str, en_fazla: usize) -> Option<Vec<u8>> {
    let mut simdiki = String::from(url);
    for _ in 0..3 {
        let (host, port, yol) = crate::html::url_ayristir(&simdiki)?;
        let y = crate::gorev::zaman_asimi(45_000, istek_ic(o, &host, port, &yol, "GET", None, false, en_fazla + 16 * 1024, &Cell::new(false))).await?.ok()?;
        match y.durum_kodu() {
            200 => return (y.govde.len() <= en_fazla).then_some(y.govde),
            301 | 302 | 303 | 307 | 308 => simdiki = crate::html::url_coz(&host, &yol, y.baslik("location")?)?,
            _ => return None,
        }
    }
    None
}

/// Gövdeyi geldikçe `al`a veren GET (video için). `al(parça, toplam_boy)` `false` dönerse indirme kesilir.
/// Sunucu 60 saniye veri göndermezse hata. Döner: toplam boy bildirildiyse gövde eksiksiz geldi mi.
pub async fn akis_getir(o: &Onyukleme, url: &str, mut al: impl FnMut(&[u8], Option<usize>) -> bool) -> Result<(), String> {
    let mut simdiki = String::from(url);
    for _ in 0..6 {
        let (host, port, yol) = crate::html::url_ayristir(&simdiki).ok_or_else(|| format!("geçersiz adres: {}", simdiki))?;
        let akis = crate::gorev::zaman_asimi(90_000, tor_akis::tor_baglan(o, &host, port)).await.ok_or("bağlantı zaman aşımı")??;
        let mut t = crate::gorev::zaman_asimi(60_000, tls::baglan_web(akis, &host)).await.ok_or("TLS zaman aşımı")?.map_err(|e| format!("TLS/sertifika: {:?}", e))?;
        let mut istek = format!(
            "GET {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: {}\r\nAccept: */*\r\nAccept-Language: en-US,en;q=0.5\r\nAccept-Encoding: identity\r\n",
            yol, host, KULLANICI_AJANI
        );
        if let Some(c) = cerez_header(&host) {
            istek.push_str(&format!("Cookie: {}\r\n", c));
        }
        istek.push_str("Connection: close\r\n\r\n");
        t.yaz_hepsi(istek.as_bytes()).await.map_err(|e| format!("yazma: {:?}", e))?;

        let mut bas: Vec<u8> = Vec::new();
        let mut tampon = [0u8; 4096];
        let mut toplam: Option<usize> = None;
        let mut gelen = 0usize;
        let mut govdede = false;
        let mut yeni_adres = None;
        loop {
            let n = match crate::gorev::zaman_asimi(60_000, t.oku(&mut tampon)).await {
                None => return Err(String::from("sunucu 60 sn veri göndermedi")),
                Some(Ok(n)) => n,
                Some(Err(e)) if !govdede => return Err(format!("okuma: {:?}", e)),
                Some(Err(_)) => 0,
            };
            if n == 0 {
                break;
            }
            if govdede {
                gelen += n;
                if !al(&tampon[..n], toplam) {
                    break;
                }
            } else {
                bas.extend_from_slice(&tampon[..n]);
                let Some(son) = bas.windows(4).position(|w| w == b"\r\n\r\n") else {
                    if bas.len() > 64 * 1024 {
                        return Err(String::from("HTTP başlığı çok uzun"));
                    }
                    continue;
                };
                let basliklar = String::from_utf8_lossy(&bas[..son]).into_owned();
                let durum = basliklar.lines().next().unwrap_or("").into();
                let y = Yanit { durum, basliklar, govde: Vec::new() };
                for c in y.basliklar_hepsi("set-cookie") {
                    cerez_kaydet(&host, c);
                }
                match y.durum_kodu() {
                    200 => {}
                    301 | 302 | 303 | 307 | 308 => {
                        let konum = y.baslik("location").ok_or("yönlendirme hedefi yok")?;
                        yeni_adres = crate::html::url_coz(&host, &yol, konum);
                        break;
                    }
                    k => return Err(format!("HTTP {}", k)),
                }
                toplam = y.baslik("content-length").and_then(|v| v.parse().ok());
                govdede = true;
                let ilk = &bas[son + 4..];
                gelen += ilk.len();
                if !al(ilk, toplam) {
                    break;
                }
            }
            if toplam.is_some_and(|t| gelen >= t) {
                break;
            }
        }
        t.kapat().await;
        match yeni_adres {
            Some(a) => simdiki = match a.strip_prefix("http://") {
                Some(k) => format!("https://{}", k),
                None => a,
            },
            None if !govdede => return Err(String::from("HTTP başlığı gelmedi")),
            None if toplam.is_some_and(|t| gelen < t) => return Err(String::from("bağlantı erken kapandı")),
            None => return Ok(()),
        }
    }
    Err(String::from("çok fazla yönlendirme"))
}

#[allow(clippy::too_many_arguments)]
async fn istek_ic(o: &Onyukleme, ana_bilgisayar: &str, port: u16, yol: &str, metot: &str, govde: Option<&[u8]>, cerezli: bool, en_fazla: usize, gonderildi: &Cell<bool>) -> Result<Yanit, String> {
    let t0 = crate::gorev::simdi_ms();
    let akis = tor_akis::tor_baglan(o, ana_bilgisayar, port).await?;
    let t1 = crate::gorev::simdi_ms();
    let mut t = crate::gorev::zaman_asimi(SESSIZLIK_MS, tls::baglan_web(akis, ana_bilgisayar))
        .await
        .ok_or("TLS zaman aşımı")?
        .map_err(|e| format!("TLS/sertifika: {:?}", e))?;
    let t2 = crate::gorev::simdi_ms();
    let mut istek = format!(
        "{} {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: {}\r\nAccept: text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8\r\nAccept-Language: en-US,en;q=0.5\r\nAccept-Encoding: identity\r\n",
        metot, yol, ana_bilgisayar, KULLANICI_AJANI
    );
    if let Some(c) = cerez_header(ana_bilgisayar).filter(|_| cerezli) {
        istek.push_str(&format!("Cookie: {}\r\n", c));
    }
    if let Some(g) = govde {
        istek.push_str(&format!(
            "Origin: https://{}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n",
            ana_bilgisayar,
            g.len()
        ));
    }
    istek.push_str("Connection: close\r\n\r\n");
    let mut tum_istek = istek.into_bytes();
    if let Some(g) = govde {
        tum_istek.extend_from_slice(g);
    }
    gonderildi.set(true);
    crate::gorev::zaman_asimi(SESSIZLIK_MS, t.yaz_hepsi(&tum_istek)).await.ok_or("yazma zaman aşımı")?.map_err(|e| format!("yazma: {:?}", e))?;
    let mut tum: Vec<u8> = Vec::new();
    let mut tampon = [0u8; 4096];
    // Content-Length bildirildiyse yanıtın bittiği bayt: sunucu bağlantıyı açık tutsa da beklenmez.
    let mut beklenen: Option<usize> = None;
    let mut basliksiz = true;
    loop {
        let eksik = beklenen.is_some_and(|b| tum.len() < b);
        match crate::gorev::zaman_asimi(SESSIZLIK_MS, t.oku(&mut tampon)).await {
            None => {
                // uzunluğu bilinmeyen yanıtta eldekini göster; aksi halde yarım yanıt hatadır
                if basliksiz || eksik {
                    return Err(format!("sunucu {} sn veri göndermedi", SESSIZLIK_MS / 1000));
                }
                break;
            }
            Some(Ok(0)) => break,
            Some(Ok(n)) => {
                tum.extend_from_slice(&tampon[..n]);
                if basliksiz {
                    if let Some(son) = tum.windows(4).position(|w| w == b"\r\n\r\n") {
                        basliksiz = false;
                        beklenen = String::from_utf8_lossy(&tum[..son]).lines().skip(1).find_map(|l| {
                            let (a, d) = l.split_once(':')?;
                            a.trim().eq_ignore_ascii_case("content-length").then(|| d.trim().parse::<usize>().ok())?
                        }).map(|b| b.saturating_add(son + 4));
                    }
                }
                if tum.len() > en_fazla || beklenen.is_some_and(|b| tum.len() >= b) {
                    break;
                }
            }
            Some(Err(e)) => {
                // bazı sunucular close_notify göndermeden bağlantıyı kapatır; elimizde yanıt varsa kabul et
                if tum.is_empty() {
                    return Err(format!("okuma: {:?}", e));
                }
                break;
            }
        }
    }
    // yavaşlığın hangi aşamada olduğu seri günlükten görülsün (adres yolu yazılmaz)
    crate::seri_yazdirln!(
        "[https] {}: bağlantı {} ms, TLS {} ms, yanıt {} ms ({} bayt)",
        ana_bilgisayar, t1 - t0, t2 - t1, crate::gorev::simdi_ms() - t2, tum.len()
    );
    t.kapat().await;
    let bas_sonu = tum.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(|| String::from("HTTP başlık sonu yok"))?;
    let basliklar = String::from_utf8_lossy(&tum[..bas_sonu]).into_owned();
    let durum = basliklar.lines().next().unwrap_or("").into();
    let govde = tum[bas_sonu + 4..].to_vec();
    let y = Yanit { durum, basliklar, govde };
    for c in y.basliklar_hepsi("set-cookie").into_iter().filter(|_| cerezli) {
        cerez_kaydet(ana_bilgisayar, c);
    }
    Ok(y)
}
