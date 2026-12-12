//! Tarayıcı penceresinin motoru: adres → Tor üzerinden HTTPS → metne çevirme → tıklanabilir bağlantılı satırlar.
//! Çizim `masaustu.rs`'dedir; burada yalnızca durum ve ağ görevi vardır.
//! Gizlilik: yalnızca istenen sayfanın kendisi indirilir (resim, stil, betik İNDİRİLMEZ, JavaScript çalışmaz); trafik
//! yalnızca Tor'dan geçer (`tor_https`), geçmiş yalnızca RAM'dedir.
//! Sınır: formlar pencerede doldurulamaz (kabukta `form`/`gonder`); arama DuckDuckGo'nun JavaScript'siz sürümüyledir.
use crate::{gorev, html, tor_https};
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use spin::Mutex;

// ------------------------------------------------------------------------------------------------ ağ kilidi

/// Kabuk ve tarayıcı aynı anda ağ işlemi yapmasın: TLS/Tor kodu eşzamanlı kullanım için yazılmadı.
static AG_MESGUL: AtomicBool = AtomicBool::new(false);

pub struct AgBekci;

impl Drop for AgBekci {
    fn drop(&mut self) {
        AG_MESGUL.store(false, Ordering::SeqCst);
    }
}

pub async fn ag_kilidi() -> AgBekci {
    while AG_MESGUL.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        gorev::uyku_ms(50).await;
    }
    AgBekci
}

// ------------------------------------------------------------------------------------------------ durum

/// Sayfadaki bir satır; `baglar`: (başlangıç sütunu, bitiş sütunu (hariç), bağlantı sırası).
pub struct Satir {
    pub metin: String,
    pub baglar: Vec<(usize, usize, usize)>,
}

pub struct Tarayici {
    /// Adres kutusundaki metin.
    pub adres: String,
    /// İlk yazılan harf kutudaki adresin yerine mi geçsin (kutu "seçili").
    pub secili: bool,
    pub baslik: String,
    pub satirlar: Vec<Satir>,
    baglantilar: Vec<String>,
    pub durum: String,
    pub yukleniyor: bool,
    /// Görünen ilk satır.
    pub kaydirma: usize,
    /// Sayfa genişliği (sütun); pencere belirler.
    pub sutun: usize,
    /// İçerik ya da durum her değiştiğinde artar (masaüstü yeniden çizer).
    pub surum: u32,
    gecmis: VecDeque<String>,
    su_an: Option<String>,
    istek: Option<(String, bool)>, // (hedef, geçmişe eklensin mi)
}

const EN_COK_GECMIS: usize = 50;

pub static TARAYICI: Mutex<Tarayici> = Mutex::new(Tarayici {
    adres: String::new(),
    secili: true,
    baslik: String::new(),
    satirlar: Vec::new(),
    baglantilar: Vec::new(),
    durum: String::new(),
    yukleniyor: false,
    kaydirma: 0,
    sutun: 80,
    surum: 0,
    gecmis: VecDeque::new(),
    su_an: None,
    istek: None,
});

static GOREV_VAR: AtomicBool = AtomicBool::new(false);

const BASLANGIC_ADRESI: &str = "konsey:baslangic";

const BASLANGIC: &str = "<h1>KonseyOS Tarayıcı</h1><p>Üstteki kutuya bir adres ya da arama sözcüğü yazıp Enter'a basın.</p>\
<p>Önce alttaki <b>Bağlan</b> simgesiyle Tor'a bağlanın.</p><p>Deneyin:</p><ul>\
<li><a href=\"https://check.torproject.org/\">check.torproject.org</a> (Tor kullanıyor muyum?)</li>\
<li><a href=\"https://example.com/\">example.com</a></li>\
<li><a href=\"https://www.torproject.org/\">torproject.org</a></li></ul>\
<p>Sayfalar metin olarak gösterilir: resim, stil ve JavaScript bilerek yoktur.</p>";

/// Pencere ilk açıldığında: ağ görevini başlatır ve başlangıç sayfasını hazırlar.
pub fn hazirla(sutun: usize) {
    let mut t = TARAYICI.lock();
    t.sutun = sutun.max(30);
    if t.satirlar.is_empty() {
        goster(&mut t, BASLANGIC, "", "/");
        t.baslik = "Başlangıç".to_string();
        t.su_an = Some(BASLANGIC_ADRESI.to_string());
        t.durum = "Hazır".to_string();
    }
    drop(t);
    if !GOREV_VAR.swap(true, Ordering::SeqCst) {
        gorev::baslat(ag_gorevi());
    }
}

/// HTML'i satırlara çevirip bağlantı yerlerini işaretlerden çıkarır.
fn goster(t: &mut Tarayici, metin: &str, host: &str, yol: &str) {
    let taban = (!host.is_empty()).then_some((host, yol));
    let s = html::metne_cevir_isaretli(metin, t.sutun, taban);
    t.baglantilar = s.baglantilar.iter().map(|b| html::yonlendirme_coz(b)).collect();
    t.baslik = s.baslik;
    t.satirlar = satirlari_ayir(&s.satirlar);
    t.kaydirma = 0;
}

/// İşaret karakterlerini satırlardan ayıklar; bağlantı birden çok satıra taşabilir.
fn satirlari_ayir(ham: &[String]) -> Vec<Satir> {
    let mut acik: Option<usize> = None;
    let mut v = Vec::with_capacity(ham.len());
    for s in ham {
        let mut metin = String::new();
        let mut baglar = Vec::new();
        let mut sutun = 0usize;
        let mut bas = 0usize;
        for c in s.chars() {
            match html::isaret_coz(c) {
                Some(Some(n)) => {
                    acik = Some(n);
                    bas = sutun;
                }
                Some(None) => {
                    if let Some(n) = acik.take() {
                        if sutun > bas {
                            baglar.push((bas, sutun, n));
                        }
                    }
                }
                None => {
                    metin.push(c);
                    sutun += 1;
                }
            }
        }
        if let Some(n) = acik {
            if sutun > bas {
                baglar.push((bas, sutun, n));
            }
        }
        let harfler: Vec<char> = metin.chars().collect();
        for b in baglar.iter_mut() {
            while b.0 < b.1 && harfler.get(b.0) == Some(&' ') {
                b.0 += 1;
            }
            while b.1 > b.0 && harfler.get(b.1 - 1) == Some(&' ') {
                b.1 -= 1;
            }
        }
        baglar.retain(|b| b.0 < b.1);
        v.push(Satir { metin, baglar });
    }
    v
}

/// Adres kutusundaki metin adres mi, arama mı?
fn hedef_yorumla(girdi: &str) -> String {
    let g = girdi.trim();
    if g.starts_with("ara:") || g.starts_with("https://") || g.starts_with("http://") {
        g.to_string()
    } else if g.contains('.') && !g.contains(' ') {
        format!("https://{}", g)
    } else {
        format!("ara:{}", g)
    }
}

fn iste(t: &mut Tarayici, hedef: String, gecmise: bool) {
    t.adres = hedef.strip_prefix("ara:").unwrap_or(&hedef).to_string();
    t.secili = true;
    if hedef == BASLANGIC_ADRESI {
        // yerel sayfa: ağa çıkılmaz
        goster(t, BASLANGIC, "", "/");
        t.baslik = "Başlangıç".to_string();
        t.adres = String::new();
        t.su_an = Some(hedef);
        t.istek = None;
        t.durum = "Hazır".to_string();
        t.yukleniyor = false;
        t.surum += 1;
        return;
    }
    t.istek = Some((hedef, gecmise));
    t.durum = "Sırada...".to_string();
    t.yukleniyor = true;
    t.surum += 1;
}

/// Enter: adres kutusundakini yükle.
pub fn git() {
    let mut t = TARAYICI.lock();
    if t.adres.trim().is_empty() {
        return;
    }
    let h = hedef_yorumla(&t.adres);
    iste(&mut t, h, true);
}

pub fn baglanti_ac(n: usize) {
    let mut t = TARAYICI.lock();
    let Some(url) = t.baglantilar.get(n).cloned() else { return };
    iste(&mut t, url, true);
}

pub fn geri() {
    let mut t = TARAYICI.lock();
    let Some(onceki) = t.gecmis.pop_back() else { return };
    t.su_an = None; // şimdiki sayfa geçmişe geri eklenmesin
    iste(&mut t, onceki, false);
}

pub fn yenile() {
    let mut t = TARAYICI.lock();
    let Some(h) = t.su_an.clone() else { return };
    iste(&mut t, h, false);
}

pub fn geri_var() -> bool {
    !TARAYICI.lock().gecmis.is_empty()
}

async fn ag_gorevi() {
    loop {
        gorev::uyku_ms(30).await;
        let Some((hedef, gecmise)) = TARAYICI.lock().istek.take() else { continue };
        getir(hedef, gecmise).await;
    }
}

fn bitir(durum: String) {
    let mut t = TARAYICI.lock();
    t.durum = durum;
    t.yukleniyor = false;
    t.surum += 1;
}

async fn getir(hedef: String, gecmise: bool) {
    let Some(o) = crate::kabuk::tor_onyukleme() else {
        bitir("Tor'a bağlı değil: önce alttaki Bağlan simgesine tıklayın.".to_string());
        return;
    };
    let _kilit = ag_kilidi().await;
    {
        let mut t = TARAYICI.lock();
        t.durum = "Tor üzerinden yükleniyor (yeni devre, ~10 sn)...".to_string();
        t.surum += 1;
    }
    let sonuc = match hedef.strip_prefix("ara:") {
        Some(terim) => {
            let govde = format!("q={}", html::url_kodla(terim)).into_bytes();
            tor_https::istek_yonlendirmeli(&o, "https://html.duckduckgo.com/html/", "POST", Some(govde)).await
        }
        None => tor_https::getir_yonlendirmeli(&o, &hedef).await,
    };
    let (y, son_url) = match sonuc {
        Ok(x) => x,
        Err(e) => {
            bitir(format!("Açılamadı: {}", e));
            return;
        }
    };
    let ct = y.baslik("content-type").unwrap_or("").to_ascii_lowercase();
    let metin = html::metin_coz(&y.govde, &ct);
    let html_mi = ct.contains("html") || (ct.is_empty() && metin.trim_start().starts_with('<'));
    if !(html_mi || ct.starts_with("text/") || ct.contains("json") || ct.contains("xml") || ct.is_empty()) {
        bitir(format!("Bu içerik türü gösterilemez: {} ({} bayt)", ct, y.govde.len()));
        return;
    }
    let (host, _, yol) = html::url_ayristir(&son_url).unwrap_or((String::new(), 443, String::from("/")));
    let kod = y.durum_kodu();
    let mut t = TARAYICI.lock();
    if html_mi {
        goster(&mut t, &metin, &host, &yol);
    } else {
        // düz metin: etiket yorumlanmaz, yalnızca satırlara bölünür
        let g = t.sutun.max(10);
        let mut v = Vec::new();
        for l in metin.lines() {
            let harfler: Vec<char> = l.trim_end_matches('\r').chars().filter(|c| html::isaret_coz(*c).is_none()).collect();
            if harfler.is_empty() {
                v.push(Satir { metin: String::new(), baglar: Vec::new() });
            }
            for p in harfler.chunks(g) {
                v.push(Satir { metin: p.iter().collect(), baglar: Vec::new() });
            }
        }
        t.satirlar = v;
        t.baglantilar = Vec::new();
        t.baslik = String::new();
        t.kaydirma = 0;
    }
    if gecmise {
        if let Some(eski) = t.su_an.take() {
            if t.gecmis.len() >= EN_COK_GECMIS {
                t.gecmis.pop_front();
            }
            t.gecmis.push_back(eski);
        }
    }
    // POST ile yapılan arama yeniden yüklenince yine arama olsun
    t.su_an = Some(if hedef.starts_with("ara:") && son_url.contains("duckduckgo.com/html") { hedef.clone() } else { son_url.clone() });
    if !hedef.starts_with("ara:") {
        t.adres = son_url.clone();
    }
    t.secili = true;
    t.durum = if kod == 200 { son_url } else { format!("HTTP {}: {}", kod, son_url) };
    t.yukleniyor = false;
    t.surum += 1;
}
