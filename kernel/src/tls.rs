//! TLS istemcisi (SARTNAME T1): rustls'ın tamponsuz (no_std) API'si + saf-Rust RustCrypto sağlayıcısı,
//! `tcpip::Akis` üzerinde async.
//!
//! TOR'A ÖZGÜ TASARIM: Tor, TLS sertifika zincirine/ismine güvenmez (röleler kendinden imzalı veya rastgele
//! adlı sertifikalar sunar); röle kimliği, TLS'in ÜSTÜNDE, Tor bağlantı protokolünün CERTS hücresiyle doğrulanır (T2).
//! Bu yüzden `Dogrulayici` sertifika zincirini ve adı doğrulamaz. AMA el sıkışma imzasını GERÇEKTEN doğrular:
//! bu, bağlantıdaki tarafın sunduğu sertifikanın özel anahtarına sahip olduğunu kanıtlar ve T2'de "TLS
//! sertifikası = CERTS hücresindeki bağlantı sertifikası" eşleşmesinin anlamlı olmasını sağlar.
//! Sunulan uç sertifika `son_sertifika()` ile T2'ye verilir. SNI, Tor istemcileri gibi rastgele bir ad olarak gönderilir.
use crate::rng;
use crate::tcpip::{Akis, Hata as AgHata};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU8, Ordering};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::UnbufferedClientConnection;
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::time_provider::TimeProvider;
use rustls::unbuffered::{ConnectionState, EncodeError, UnbufferedStatus};
use rustls::{ClientConfig, DigitallySignedStruct, Error as RustlsHata, SignatureScheme};
use spin::Mutex;

#[derive(Debug)]
pub enum Hata {
    Ag(AgHata),
    Tls(RustlsHata),
    Kapandi,
    Yapilandirma(&'static str),
    /// Alttaki akıştan (ör. Tor akışı) gelen hata
    Alt(String),
}

/// TLS'in üzerinde çalıştığı bayt akışı: doğrudan TCP ya da Tor akışı.
pub trait BaytAkisi {
    async fn yaz_hepsi(&mut self, veri: &[u8]) -> Result<(), Hata>;
    /// 0 = karşı taraf kapattı
    async fn oku(&mut self, tampon: &mut [u8]) -> Result<usize, Hata>;
    async fn kapat(self);
}

impl BaytAkisi for Akis {
    async fn yaz_hepsi(&mut self, veri: &[u8]) -> Result<(), Hata> {
        Akis::yaz_hepsi(self, veri).await.map_err(Hata::Ag)
    }
    async fn oku(&mut self, tampon: &mut [u8]) -> Result<usize, Hata> {
        Akis::oku(self, tampon).await.map_err(Hata::Ag)
    }
    async fn kapat(self) {
        Akis::kapat(self).await
    }
}

impl From<AgHata> for Hata {
    fn from(e: AgHata) -> Self {
        Hata::Ag(e)
    }
}

impl From<RustlsHata> for Hata {
    fn from(e: RustlsHata) -> Self {
        Hata::Tls(e)
    }
}

/// SABİT zaman: rustls bir saat değeri ister, ama sertifika geçerlilik süresi bu istemcide zaten denetlenmez
/// (bkz. üst açıklama). Gerçek saati (RTC) okumamak bir parmak izi/kimlik kaynağını da kapatır. Değer yalnızca
/// yerelde kullanılır, ağa gönderilmez. (Tor protokolünde gerçek zaman T4'te uzlaşıdan öğrenilecek.)
#[derive(Debug)]
struct SabitZaman;

pub const SABIT_UNIX_ZAMAN_SN: u64 = 1_796_947_200; // 2026-12-11 00:00:00 UTC

impl TimeProvider for SabitZaman {
    fn current_time(&self) -> Option<UnixTime> {
        Some(UnixTime::since_unix_epoch(core::time::Duration::from_secs(SABIT_UNIX_ZAMAN_SN)))
    }
}

static SON_SERTIFIKA: Mutex<Option<Vec<u8>>> = Mutex::new(None);
static SURUM: AtomicU8 = AtomicU8::new(0); // 12 veya 13: el sıkışmada kullanılan imza doğrulayıcıya göre

/// Karşı tarafın sunduğu uç sertifika (DER). T2: CERTS hücresindeki bağlantı sertifikasıyla eşleştirilecek.
pub fn son_sertifika() -> Option<Vec<u8>> {
    SON_SERTIFIKA.lock().clone()
}

/// Başka bir TLS gerçeklemesinin (tls_tor) sunucu uç sertifikasını T2'ye vermesi için.
pub fn dis_sertifika_kaydet(c: Vec<u8>) {
    *SON_SERTIFIKA.lock() = Some(c);
    SURUM.store(13, Ordering::Relaxed);
}

pub fn son_surum() -> &'static str {
    match SURUM.load(Ordering::Relaxed) {
        13 => "TLS 1.3",
        12 => "TLS 1.2",
        _ => "bilinmiyor",
    }
}

#[derive(Debug)]
struct Dogrulayici {
    algs: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for Dogrulayici {
    fn verify_server_cert(
        &self,
        uc_sertifika: &CertificateDer<'_>,
        _ara: &[CertificateDer<'_>],
        _ad: &ServerName<'_>,
        _ocsp: &[u8],
        _simdi: UnixTime,
    ) -> Result<ServerCertVerified, RustlsHata> {
        *SON_SERTIFIKA.lock() = Some(uc_sertifika.as_ref().to_vec());
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        mesaj: &[u8],
        sertifika: &CertificateDer<'_>,
        imza: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsHata> {
        SURUM.store(12, Ordering::Relaxed);
        verify_tls12_signature(mesaj, sertifika, imza, &self.algs)
    }

    fn verify_tls13_signature(
        &self,
        mesaj: &[u8],
        sertifika: &CertificateDer<'_>,
        imza: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsHata> {
        SURUM.store(13, Ordering::Relaxed);
        verify_tls13_signature(mesaj, sertifika, imza, &self.algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algs.supported_schemes()
    }
}

/// YALNIZCA SINAMA: true iken web kipi kök listesi BOŞ olur (bilinmeyen yayıncı reddi sınanır).
pub static SINAMA_BOS_KOK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Web kipi zamanı: yalnızca imzası doğrulanmış uzlaşıdan türeyen güvenilir saat; yoksa None (sertifika REDDEDİLİR).
#[derive(Debug)]
struct GuvenilirZaman;

impl TimeProvider for GuvenilirZaman {
    fn current_time(&self) -> Option<UnixTime> {
        crate::zaman::guvenilir_simdi().map(|s| UnixTime::since_unix_epoch(core::time::Duration::from_secs(s)))
    }
}

/// Web (HTTPS) kipi: sertifika zinciri Mozilla kök sertifikalarına karşı, ad ve süre dahil GERÇEKTEN doğrulanır.
fn web_yapilandirma() -> Result<Arc<ClientConfig>, Hata> {
    use rustls::client::WebPkiServerVerifier;
    use rustls::RootCertStore;
    let saglayici = Arc::new(rustls_rustcrypto::provider());
    let mut kok = RootCertStore::empty();
    if SINAMA_BOS_KOK.load(Ordering::Relaxed) {
        // sınama: yalnızca TEK, alakasız kök (gerçek yayıncı listede yok -> UnknownIssuer beklenir)
        kok.extend(webpki_roots::TLS_SERVER_ROOTS.iter().take(1).cloned());
    } else {
        kok.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    }
    let dogrulayici = WebPkiServerVerifier::builder_with_provider(Arc::new(kok), saglayici.clone())
        .build()
        .map_err(|_| Hata::Yapilandirma("web doğrulayıcı"))?;
    let cfg = ClientConfig::builder_with_details(saglayici, Arc::new(GuvenilirZaman))
        .with_safe_default_protocol_versions()
        .map_err(|_| Hata::Yapilandirma("protokol sürümleri"))?
        .with_webpki_verifier(dogrulayici)
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

fn yapilandirma() -> Result<Arc<ClientConfig>, Hata> {
    let saglayici = Arc::new(rustls_rustcrypto::provider());
    let algs = saglayici.signature_verification_algorithms;
    let cfg = ClientConfig::builder_with_details(saglayici, Arc::new(SabitZaman))
        .with_safe_default_protocol_versions()
        .map_err(|_| Hata::Yapilandirma("protokol sürümleri"))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Dogrulayici { algs }))
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

/// Tor istemcileri gibi rastgele bir "www.<harfler>.com" adı (parmak izi için tek tip SNI yok).
fn rastgele_ad() -> String {
    let mut b = [0u8; 12];
    rng::doldur(&mut b);
    let mut s = String::from("www.");
    for x in b {
        s.push((b'a' + x % 26) as char);
    }
    s.push_str(".com");
    s
}

enum Amac<'a> {
    ElSikisma,
    Yaz(&'a [u8]),
    Oku,
}

enum Is {
    Devam,
    Gonder,
    OkuIste,
    Bitti,
}

/// TLS ile sarılmış bir TCP akışı.
pub struct TlsAkis<A = Akis> {
    akis: A,
    bag: UnbufferedClientConnection,
    gelen: Vec<u8>,  // soketten gelen, henüz çözülmemiş TLS baytları
    giden: Vec<u8>,  // gönderilmeyi bekleyen TLS baytları
    acik: Vec<u8>,   // çözülmüş uygulama verisi
    hazir: bool,
    kapandi: bool,
}

/// Akış üzerinde TOR BAĞLANTISI kipinde TLS el sıkışması yapar (zincir doğrulanmaz, imza doğrulanır).
pub async fn baglan<A: BaytAkisi>(akis: A) -> Result<TlsAkis<A>, Hata> {
    let ad = ServerName::try_from(rastgele_ad()).map_err(|_| Hata::Yapilandirma("SNI adı"))?;
    let bag = UnbufferedClientConnection::new(yapilandirma()?, ad)?;
    let mut t = TlsAkis { akis, bag, gelen: Vec::new(), giden: Vec::new(), acik: Vec::new(), hazir: false, kapandi: false };
    t.calistir(Amac::ElSikisma).await?;
    Ok(t)
}

/// Akış üzerinde WEB kipinde TLS: gerçek ad (SNI), sertifika zinciri ve süre doğrulaması. Doğrulanamazsa HATA döner.
pub async fn baglan_web<A: BaytAkisi>(akis: A, ana_bilgisayar: &str) -> Result<TlsAkis<A>, Hata> {
    let ad = ServerName::try_from(String::from(ana_bilgisayar)).map_err(|_| Hata::Yapilandirma("sunucu adı"))?;
    let bag = UnbufferedClientConnection::new(web_yapilandirma()?, ad)?;
    let mut t = TlsAkis { akis, bag, gelen: Vec::new(), giden: Vec::new(), acik: Vec::new(), hazir: false, kapandi: false };
    t.calistir(Amac::ElSikisma).await?;
    Ok(t)
}

impl<A: BaytAkisi> TlsAkis<A> {
    async fn calistir(&mut self, amac: Amac<'_>) -> Result<(), Hata> {
        let mut yazildi = false;
        loop {
            let mut at: usize;
            let is = {
                let UnbufferedStatus { discard, state } = self.bag.process_tls_records(&mut self.gelen);
                at = discard;
                match state? {
                    ConnectionState::EncodeTlsData(mut s) => {
                        let mut gecici = vec![0u8; 16 * 1024];
                        let n = match s.encode(&mut gecici) {
                            Ok(n) => n,
                            Err(EncodeError::InsufficientSize(e)) => {
                                gecici = vec![0u8; e.required_size];
                                s.encode(&mut gecici).map_err(|_| Hata::Yapilandirma("encode"))?
                            }
                            Err(EncodeError::AlreadyEncoded) => 0,
                        };
                        self.giden.extend_from_slice(&gecici[..n]);
                        Is::Devam
                    }
                    ConnectionState::TransmitTlsData(s) => {
                        s.done();
                        Is::Gonder
                    }
                    ConnectionState::BlockedHandshake => Is::OkuIste,
                    ConnectionState::WriteTraffic(mut s) => {
                        self.hazir = true;
                        match &amac {
                            Amac::Yaz(veri) if !yazildi => {
                                let mut gecici = vec![0u8; veri.len() + 1024];
                                let n = s.encrypt(veri, &mut gecici).map_err(|_| Hata::Yapilandirma("encrypt"))?;
                                self.giden.extend_from_slice(&gecici[..n]);
                                yazildi = true;
                                Is::Gonder
                            }
                            Amac::Yaz(_) => Is::Bitti,
                            Amac::ElSikisma => Is::Bitti,
                            Amac::Oku => Is::OkuIste,
                        }
                    }
                    ConnectionState::ReadTraffic(mut s) => {
                        while let Some(kayit) = s.next_record() {
                            let kayit = kayit?;
                            at += kayit.discard;
                            self.acik.extend_from_slice(kayit.payload);
                        }
                        if matches!(amac, Amac::Oku) && !self.acik.is_empty() { Is::Bitti } else { Is::Devam }
                    }
                    ConnectionState::PeerClosed | ConnectionState::Closed => {
                        self.kapandi = true;
                        Is::Bitti
                    }
                    _ => return Err(Hata::Yapilandirma("beklenmeyen TLS durumu")),
                }
            };
            self.gelen.drain(..at);
            match is {
                Is::Devam => {}
                Is::Gonder => {
                    if !self.giden.is_empty() {
                        let g = core::mem::take(&mut self.giden);
                        self.akis.yaz_hepsi(&g).await?;
                    }
                    if yazildi && matches!(amac, Amac::Yaz(_)) {
                        return Ok(());
                    }
                }
                Is::OkuIste => {
                    // gönderilecek bir şey varsa önce gönder
                    if !self.giden.is_empty() {
                        let g = core::mem::take(&mut self.giden);
                        self.akis.yaz_hepsi(&g).await?;
                    }
                    let mut tampon = [0u8; 4096];
                    let n = self.akis.oku(&mut tampon).await?;
                    if n == 0 {
                        self.kapandi = true;
                        return Err(Hata::Kapandi);
                    }
                    self.gelen.extend_from_slice(&tampon[..n]);
                }
                Is::Bitti => return Ok(()),
            }
        }
    }

    pub fn hazir_mi(&self) -> bool {
        self.hazir
    }

    pub async fn yaz_hepsi(&mut self, veri: &[u8]) -> Result<(), Hata> {
        self.calistir(Amac::Yaz(veri)).await
    }

    /// En az 1 bayt uygulama verisi okur; Ok(0) = karşı taraf bağlantıyı kapattı.
    pub async fn oku(&mut self, tampon: &mut [u8]) -> Result<usize, Hata> {
        if self.acik.is_empty() && !self.kapandi {
            match self.calistir(Amac::Oku).await {
                Ok(()) => {}
                Err(Hata::Kapandi) => {}
                Err(e) => return Err(e),
            }
        }
        let n = self.acik.len().min(tampon.len());
        tampon[..n].copy_from_slice(&self.acik[..n]);
        self.acik.drain(..n);
        Ok(n)
    }

    pub async fn kapat(self) {
        self.akis.kapat().await;
    }
}
