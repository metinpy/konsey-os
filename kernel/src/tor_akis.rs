//! `tor_baglan()`: uygulamaların kullanacağı Tor üzerinden TCP akışı (SARTNAME T5).
//! Akış yalıtımı SİTE başınadır: aynı `ana_bilgisayar:port` hedefine sonraki istekler 10 dakika boyunca aynı devreyi
//! kullanır (hızlıdır; çıkış rölesi bu istekleri birbirine bağlayabilir, Tor Browser da site başına böyle yapar).
//! Farklı siteler asla aynı devreyi paylaşmaz. Hedef adı çıkışta çözülür; bu makineden DNS çıkmaz.
//! SINIRLAR: çıkış politikası yalnızca port düzeyinde
//! özetten denetlenir, akış düzeyinde zaman aşımı yok (HTTPS katmanı uygular).
use crate::tor_devre::Devre;
use crate::tor_dizin::{self, Onyukleme};
use crate::tor_uzlasi::R_EXIT;
use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicU32, Ordering};

pub struct TorAkisi {
    devre: Devre,
    akis: u16,
    pub cikis_ip: [u8; 4],
    anahtar: String,
    dogum_ms: u64,
    /// Açıldığı andaki kimlik numarası: sonradan "yeni kimlik" istendiyse devre saklanmaz.
    kimlik: u32,
}

struct Sakli {
    anahtar: String,
    devre: Devre,
    cikis_ip: [u8; 4],
    dogum_ms: u64,
}

static HAVUZ: spin::Mutex<alloc::vec::Vec<Sakli>> = spin::Mutex::new(alloc::vec::Vec::new());
const HAVUZ_EN_COK: usize = 3;
const DEVRE_OMRU_MS: u64 = 10 * 60 * 1000;

/// Her "unut" isteğinde artar.
static KIMLIK: AtomicU32 = AtomicU32::new(0);

pub fn kimlik_no() -> u32 {
    KIMLIK.load(Ordering::SeqCst)
}

/// Süren bir ağ işini, bu arada "yeni kimlik" istenirse yarıda bırakır (bağlantı düşer, sonuç kullanılmaz).
pub async fn kimlikle<F: core::future::Future>(is: F) -> Option<F::Output> {
    let no = kimlik_no();
    let mut is = core::pin::pin!(is);
    core::future::poll_fn(|cx| {
        if kimlik_no() != no {
            return core::task::Poll::Ready(None);
        }
        is.as_mut().poll(cx).map(Some)
    })
    .await
}

/// Saklanan devreleri unut (çerezler silinirken: eski oturumla bağlantı kalmasın). O an kullanımda olan
/// devreler de işleri bitince saklanmaz.
pub fn devreleri_unut() {
    KIMLIK.fetch_add(1, Ordering::SeqCst);
    HAVUZ.lock().clear();
}

/// `host:port` hedefine Tor üzerinden bağlanır. `host` alan adı ya da IP olabilir.
///
/// Her deneme yeni bir yol seçer ve 30 sn ile sınırlıdır (yanıt vermeyen bir röle işlemi sonsuza dek bekletmez);
/// en çok 3 deneme. Ad çözülemedi (RESOLVEFAILED) ya da çıkış politikası (EXITPOLICY) gibi kalıcı ret hataları
/// yeniden denenmez.
pub async fn tor_baglan(o: &Onyukleme, host: &str, port: u16) -> Result<TorAkisi, String> {
    let anahtar = format!("{}:{}", host.to_ascii_lowercase(), port);
    let sakli = {
        let mut h = HAVUZ.lock();
        h.iter().position(|s| s.anahtar == anahtar).map(|i| h.remove(i))
    };
    if let Some(mut s) = sakli {
        if crate::gorev::simdi_ms() < s.dogum_ms + DEVRE_OMRU_MS {
            // ölmüş bir devre uzun süre bekletmesin: kısa süre tanı, olmazsa yenisini kur
            if let Some(Ok(akis)) = crate::gorev::zaman_asimi(20_000, s.devre.akis_ac(&format!("{}:{}", host, port))).await {
                crate::seri_yazdirln!("[tor] {} için saklı devre yeniden kullanıldı", anahtar);
                return Ok(TorAkisi { devre: s.devre, akis, cikis_ip: s.cikis_ip, anahtar, dogum_ms: s.dogum_ms, kimlik: kimlik_no() });
            }
        }
    }
    let mut son_hata = String::from("bilinmeyen hata");
    for deneme in 1..=3 {
        match crate::gorev::zaman_asimi(30_000, tor_baglan_bir(o, host, port)).await {
            Some(Ok(a)) => return Ok(a),
            Some(Err(e)) => {
                let kalici = e.contains("AkisReddedildi(2)") || e.contains("AkisReddedildi(4)");
                son_hata = e;
                if kalici {
                    break;
                }
            }
            None => {
                crate::tor_dizin::giris_zaman_asimi();
                son_hata = String::from("zaman aşımı (yanıt vermeyen röle)");
            }
        }
        crate::yazdirln!("\x03[tor] deneme {} başarısız: {}; yeni yol deneniyor...\x02", deneme, son_hata);
    }
    Err(son_hata)
}

async fn tor_baglan_bir(o: &Onyukleme, host: &str, port: u16) -> Result<TorAkisi, String> {
    let kimlik = kimlik_no();
    let (mut devre, roleler) = tor_dizin::yol_devresi(o, R_EXIT, Some(port)).await?;
    let cikis_ip = roleler[2].ip;
    let akis = devre.akis_ac(&format!("{}:{}", host, port)).await.map_err(|e| format!("akış açılamadı: {:?}", e))?;
    Ok(TorAkisi { devre, akis, cikis_ip, anahtar: format!("{}:{}", host.to_ascii_lowercase(), port), dogum_ms: crate::gorev::simdi_ms(), kimlik })
}

impl crate::tls::BaytAkisi for TorAkisi {
    async fn yaz_hepsi(&mut self, veri: &[u8]) -> Result<(), crate::tls::Hata> {
        TorAkisi::yaz_hepsi(self, veri).await.map_err(crate::tls::Hata::Alt)
    }
    async fn oku(&mut self, tampon: &mut [u8]) -> Result<usize, crate::tls::Hata> {
        TorAkisi::oku(self, tampon).await.map_err(crate::tls::Hata::Alt)
    }
    async fn kapat(self) {
        TorAkisi::kapat(self).await
    }
}

impl TorAkisi {
    pub async fn yaz_hepsi(&mut self, veri: &[u8]) -> Result<(), String> {
        self.devre.akis_yaz(self.akis, veri).await.map_err(|e| format!("{:?}", e))
    }

    /// 0 = karşı taraf kapattı
    pub async fn oku(&mut self, tampon: &mut [u8]) -> Result<usize, String> {
        self.devre.akis_oku(self.akis, tampon).await.map_err(|e| format!("{:?}", e))
    }

    /// Akışı kapatır; devre sağlamsa aynı siteye sonraki istek için saklanır.
    pub async fn kapat(mut self) {
        if !self.devre.akis_birak(self.akis).await || self.kimlik != kimlik_no() {
            self.devre.kapat().await;
            return;
        }
        let tasan = {
            let mut h = HAVUZ.lock();
            h.push(Sakli { anahtar: self.anahtar, devre: self.devre, cikis_ip: self.cikis_ip, dogum_ms: self.dogum_ms });
            (h.len() > HAVUZ_EN_COK).then(|| h.remove(0))
        };
        if let Some(eski) = tasan {
            eski.devre.kapat().await;
        }
    }
}
