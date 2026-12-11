//! `tor_baglan()`: uygulamaların kullanacağı Tor üzerinden TCP akışı (SARTNAME T5).
//! Her çağrı YENİ bir 3 atlamalı devre kurar (akış yalıtımı: farklı hedefler aynı devreyi paylaşmaz) ve son atlamadan
//! (çıkış) hedefe BEGIN açar. Hedef adı çıkışta çözülür; bu makineden DNS çıkmaz.
//! SINIRLAR: devre yeniden kullanımı/önbelleği yok (yavaş ama yalıtımlı), çıkış politikası yalnızca port düzeyinde
//! özetten denetlenir, gelen SENDME etiketleri doğrulanmaz, akış başına zaman aşımı yok.
use crate::tor_devre::Devre;
use crate::tor_dizin::{self, Onyukleme};
use crate::tor_uzlasi::R_EXIT;
use alloc::format;
use alloc::string::String;

pub struct TorAkisi {
    devre: Devre,
    akis: u16,
    pub cikis_ip: [u8; 4],
}

/// `host:port` hedefine Tor üzerinden bağlanır. `host` alan adı ya da IP olabilir.
///
/// Her deneme yeni bir yol seçer ve 60 sn ile sınırlıdır (yanıt vermeyen bir röle işlemi sonsuza dek bekletmez);
/// en çok 3 deneme. Ad çözülemedi (RESOLVEFAILED) ya da çıkış politikası (EXITPOLICY) gibi kalıcı ret hataları
/// yeniden denenmez.
pub async fn tor_baglan(o: &Onyukleme, host: &str, port: u16) -> Result<TorAkisi, String> {
    let mut son_hata = String::from("bilinmeyen hata");
    for deneme in 1..=3 {
        match crate::gorev::zaman_asimi(60_000, tor_baglan_bir(o, host, port)).await {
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
    let (mut devre, roleler) = tor_dizin::yol_devresi(o, R_EXIT, Some(port)).await?;
    let cikis_ip = roleler[2].ip;
    let akis = devre.akis_ac(&format!("{}:{}", host, port)).await.map_err(|e| format!("akış açılamadı: {:?}", e))?;
    Ok(TorAkisi { devre, akis, cikis_ip })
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

    pub async fn kapat(self) {
        self.devre.akis_kapat(self.akis).await;
    }
}
