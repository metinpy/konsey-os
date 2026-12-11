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
pub async fn tor_baglan(o: &Onyukleme, host: &str, port: u16) -> Result<TorAkisi, String> {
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
