//! Tor üzerinden HTTPS (SARTNAME T5 sonrası): `tor_baglan` akışı + web kipi TLS (gerçek sertifika doğrulaması).
//! İstek HTTP/1.0 ile yapılır (parçalı aktarım yok; yanıt bağlantı kapanana kadar gelir). Ad çözümlemeyi çıkış rölesi
//! yapar. İstemci tanımlayıcısı Tor Browser'ınkiyle aynıdır (anonimlik kümesi: tek tip User-Agent).
//! SINIRLAR: yönlendirme izlenmez, sıkıştırma yok (identity), 2 MiB üst sınır, çerez/oturum yok, JavaScript yok.
//! Kök sertifikalar `webpki-roots` (Mozilla) paketinden gelir; bu paket denetlenmemiş bir tedarik zinciri bağımlılığıdır.
use crate::tls::{self, BaytAkisi};
use crate::tor_akis;
use crate::tor_dizin::Onyukleme;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub struct Yanit {
    pub durum: String,
    pub basliklar: String,
    pub govde: Vec<u8>,
}

const EN_FAZLA: usize = 2 * 1024 * 1024;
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

/// Tam bir URL'yi (`https://...`; `http://` https'e yükseltilir) getirir; en çok 5 yönlendirmeyi izler. Her adım
/// YENİ bir devredir. Döner: (son yanıt, son URL). Yalnızca https yönlendirmeleri izlenir.
pub async fn getir_yonlendirmeli(o: &Onyukleme, url: &str) -> Result<(Yanit, String), String> {
    let mut simdiki = String::from(url);
    for _ in 0..6 {
        let (host, port, yol) = crate::html::url_ayristir(&simdiki).ok_or_else(|| format!("geçersiz adres: {}", simdiki))?;
        let y = crate::gorev::zaman_asimi(120_000, https_getir_port(o, &host, port, &yol))
            .await
            .ok_or_else(|| String::from("sayfa getirme zaman aşımı (120 sn)"))??;
        let kod = y.durum_kodu();
        if matches!(kod, 301 | 302 | 303 | 307 | 308) {
            let konum = y.baslik("location").ok_or_else(|| String::from("yönlendirme var ama Location başlığı yok"))?;
            let tam = crate::html::url_coz(&host, &yol, konum).ok_or_else(|| format!("yönlendirme hedefi geçersiz: {}", konum))?;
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
    https_getir_port(o, ana_bilgisayar, 443, yol).await
}

pub async fn https_getir_port(o: &Onyukleme, ana_bilgisayar: &str, port: u16, yol: &str) -> Result<Yanit, String> {
    let akis = tor_akis::tor_baglan(o, ana_bilgisayar, port).await?;
    let mut t = tls::baglan_web(akis, ana_bilgisayar).await.map_err(|e| format!("TLS/sertifika: {:?}", e))?;
    let istek = format!(
        "GET {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: {}\r\nAccept: */*\r\nAccept-Language: en-US,en;q=0.5\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
        yol, ana_bilgisayar, KULLANICI_AJANI
    );
    t.yaz_hepsi(istek.as_bytes()).await.map_err(|e| format!("yazma: {:?}", e))?;
    let mut tum: Vec<u8> = Vec::new();
    let mut tampon = [0u8; 4096];
    loop {
        match t.oku(&mut tampon).await {
            Ok(0) => break,
            Ok(n) => {
                tum.extend_from_slice(&tampon[..n]);
                if tum.len() > EN_FAZLA {
                    break;
                }
            }
            Err(e) => {
                // bazı sunucular close_notify göndermeden bağlantıyı kapatır; elimizde yanıt varsa kabul et
                if tum.is_empty() {
                    return Err(format!("okuma: {:?}", e));
                }
                break;
            }
        }
    }
    t.kapat().await;
    let bas_sonu = tum.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(|| String::from("HTTP başlık sonu yok"))?;
    let basliklar = String::from_utf8_lossy(&tum[..bas_sonu]).into_owned();
    let durum = basliklar.lines().next().unwrap_or("").into();
    let govde = tum[bas_sonu + 4..].to_vec();
    Ok(Yanit { durum, basliklar, govde })
}
