//! Tarayıcı penceresinin motoru: adres → Tor üzerinden HTTPS → metne çevirme → tıklanabilir bağlantılı satırlar.
//! Çizim `masaustu.rs`'dedir; burada yalnızca durum ve ağ görevi vardır.
//! Gizlilik: yalnızca istenen sayfanın kendisi indirilir (resim, stil, betik İNDİRİLMEZ, JavaScript çalışmaz); trafik
//! yalnızca Tor'dan geçer (`tor_https`), geçmiş yalnızca RAM'dedir.
//! Sınır: formlar pencerede doldurulamaz (kabukta `form`/`gonder`); arama DuckDuckGo'nun JavaScript'siz sürümüyledir.
use crate::{gorev, html, resim, tor_https};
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
    /// h1–h3 satırı.
    pub baslik: bool,
    /// Bu satırdan başlayan resim kutusu (`resimler` sırası).
    pub resim: Option<usize>,
}

/// Resim kutusunun kapladığı satır sayısı.
pub const RESIM_SATIRI: usize = resim::KUTU_Y / 20;
/// Sayfa zemini (saydam resimler bununla karışır).
pub const ZEMIN: u32 = 0x14221d;

pub struct SayfaResmi {
    url: String,
    pub alt: String,
    pub bag: Option<usize>,
    pub veri: Option<resim::Resim>,
    pub basarisiz: bool,
}

pub struct Tarayici {
    /// Adres kutusundaki metin.
    pub adres: String,
    /// İlk yazılan harf kutudaki adresin yerine mi geçsin (kutu "seçili").
    pub secili: bool,
    pub baslik: String,
    pub satirlar: Vec<Satir>,
    baglantilar: Vec<String>,
    formlar: Vec<html::Form>,
    /// Kutulara yazılan değerler (form, alan).
    pub degerler: Vec<Vec<String>>,
    pub kontroller: Vec<html::Kontrol>,
    /// Klavyenin yazdığı kutu (`kontroller` sırası); None ise adres kutusu.
    pub odak: Option<usize>,
    /// Resimler indirilsin mi (varsayılan kapalı: her resim ayrı bir istektir).
    pub resimler_acik: bool,
    pub resimler: Vec<SayfaResmi>,
    sayfa_no: u32,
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
    istek: Option<(String, bool, Option<Vec<u8>>)>, // (hedef, geçmişe eklensin mi, POST gövdesi)
}

const EN_COK_GECMIS: usize = 50;

pub static TARAYICI: Mutex<Tarayici> = Mutex::new(Tarayici {
    adres: String::new(),
    secili: true,
    baslik: String::new(),
    satirlar: Vec::new(),
    baglantilar: Vec::new(),
    formlar: Vec::new(),
    degerler: Vec::new(),
    kontroller: Vec::new(),
    odak: None,
    resimler_acik: false,
    resimler: Vec::new(),
    sayfa_no: 0,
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
    let s = html::metne_cevir_isaretli(metin, t.sutun, taban, t.resimler_acik);
    t.baglantilar = s.baglantilar.iter().map(|b| html::yonlendirme_coz(b)).collect();
    t.baslik = s.baslik;
    t.satirlar = satirlari_ayir(&s.satirlar);
    t.degerler = s.formlar.iter().map(|f| f.alanlar.iter().map(|a| a.1.clone()).collect()).collect();
    t.formlar = s.formlar;
    t.kontroller = s.kontroller;
    t.resimler = s.resimler.into_iter().map(|r| SayfaResmi { url: r.url, alt: r.alt, bag: r.bag, veri: None, basarisiz: false }).collect();
    t.sayfa_no += 1;
    t.odak = None;
    t.kaydirma = 0;
}

/// İşaret karakterlerini satırlardan ayıklar; bağlantı birden çok satıra taşabilir.
fn satirlari_ayir(ham: &[String]) -> Vec<Satir> {
    let mut acik: Option<usize> = None;
    let mut baslikta = false;
    let mut v = Vec::with_capacity(ham.len());
    for s in ham {
        let mut metin = String::new();
        let mut baglar = Vec::new();
        let mut sutun = 0usize;
        let mut bas = 0usize;
        let mut baslik = baslikta;
        let mut resim_no = None;
        for c in s.chars() {
            match html::isaret_coz(c) {
                Some(html::Isaret::Bas(n)) => {
                    acik = Some(n);
                    bas = sutun;
                }
                Some(html::Isaret::Son) => {
                    if let Some(n) = acik.take() {
                        if sutun > bas {
                            baglar.push((bas, sutun, n));
                        }
                    }
                }
                Some(html::Isaret::BaslikBas) => {
                    baslikta = true;
                    baslik = true;
                }
                Some(html::Isaret::BaslikSon) => baslikta = false,
                Some(html::Isaret::Resim(n)) => resim_no = Some(n),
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
        for b in baglar.iter_mut().filter(|b| b.2 < html::KOD_KUTU) {
            while b.0 < b.1 && harfler.get(b.0) == Some(&' ') {
                b.0 += 1;
            }
            while b.1 > b.0 && harfler.get(b.1 - 1) == Some(&' ') {
                b.1 -= 1;
            }
        }
        baglar.retain(|b| b.0 < b.1);
        v.push(Satir { metin, baglar, baslik, resim: resim_no });
        if resim_no.is_some() {
            v.extend((1..RESIM_SATIRI).map(|_| Satir { metin: String::new(), baglar: Vec::new(), baslik: false, resim: None }));
        }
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
    t.istek = Some((hedef, gecmise, None));
    t.durum = "Sırada...".to_string();
    t.yukleniyor = true;
    t.surum += 1;
}

/// Formu doldurulan değerlerle gönderir (GET ya da POST).
pub fn form_gonder(form: usize) {
    let mut t = TARAYICI.lock();
    let Some(f) = t.formlar.get(form) else { return };
    let mut govde = String::new();
    for (i, (ad, _, _)) in f.alanlar.iter().enumerate() {
        let deger = t.degerler.get(form).and_then(|d| d.get(i)).map(String::as_str).unwrap_or("");
        if !govde.is_empty() {
            govde.push('&');
        }
        govde.push_str(&format!("{}={}", html::url_kodla(ad), html::url_kodla(deger)));
    }
    let (action, post) = (f.action.clone(), f.metot == "post");
    if post {
        iste(&mut t, action, true);
        if let Some(istek) = t.istek.as_mut() {
            istek.2 = Some(govde.into_bytes());
        }
    } else {
        let temel = action.split(['?', '#']).next().unwrap_or("").to_string();
        iste(&mut t, format!("{}?{}", temel, govde), true);
    }
}

/// Enter: odaktaki kutunun formunu gönder, yoksa adres kutusundakini yükle.
pub fn git() {
    let form = {
        let t = TARAYICI.lock();
        t.odak.and_then(|k| t.kontroller.get(k)).map(|k| k.form)
    };
    if let Some(f) = form {
        form_gonder(f);
        return;
    }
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

pub fn resim_ac_kapat() {
    let acik = {
        let mut t = TARAYICI.lock();
        t.resimler_acik = !t.resimler_acik;
        t.surum += 1;
        t.resimler_acik
    };
    crate::seri_yazdirln!("[tarayici] resimler {}", if acik { "açık" } else { "kapalı" });
    yenile();
}

/// Sıradaki resmi indirip çözer. `false`: indirilecek resim yok.
async fn sonraki_resim() -> bool {
    let (i, url, no) = {
        let t = TARAYICI.lock();
        if !t.resimler_acik || t.istek.is_some() {
            return false;
        }
        match t.resimler.iter().position(|r| r.veri.is_none() && !r.basarisiz) {
            Some(i) => (i, t.resimler[i].url.clone(), t.sayfa_no),
            None => return false,
        }
    };
    let Some(o) = crate::kabuk::tor_onyukleme() else { return false };
    let cozulen = {
        let _kilit = ag_kilidi().await;
        tor_https::resim_getir(&o, &url, resim::EN_COK_BAYT).await
    };
    let cozulen = cozulen.and_then(|v| resim::coz(&v, ZEMIN));
    let mut t = TARAYICI.lock();
    if t.sayfa_no == no {
        if let Some(r) = t.resimler.get_mut(i) {
            crate::seri_yazdirln!("[tarayici] resim {} {}", i + 1, if cozulen.is_some() { "tamam" } else { "gösterilemedi" });
            r.basarisiz = cozulen.is_none();
            // boş satır kalmasın: kutuyu resmin yüksekliğine daralt
            let gereken = cozulen.as_ref().map_or(1, |v| v.y.div_ceil(20).max(1));
            r.veri = cozulen;
            if let Some(bas) = t.satirlar.iter().position(|s| s.resim == Some(i)) {
                let son = (bas + RESIM_SATIRI).min(t.satirlar.len());
                if bas + gereken < son {
                    t.satirlar.drain(bas + gereken..son);
                }
            }
            t.surum += 1;
        }
    }
    true
}

async fn ag_gorevi() {
    loop {
        gorev::uyku_ms(30).await;
        let Some((hedef, gecmise, govde)) = TARAYICI.lock().istek.take() else {
            sonraki_resim().await;
            continue;
        };
        getir(hedef, gecmise, govde).await;
    }
}

fn bitir(durum: String) {
    let mut t = TARAYICI.lock();
    t.durum = durum;
    t.yukleniyor = false;
    t.surum += 1;
}

async fn getir(hedef: String, gecmise: bool, govde: Option<Vec<u8>>) {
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
    let basla = gorev::simdi_ms();
    let sonuc = match hedef.strip_prefix("ara:") {
        Some(terim) => {
            let govde = format!("q={}", html::url_kodla(terim)).into_bytes();
            tor_https::istek_yonlendirmeli(&o, "https://html.duckduckgo.com/html/", "POST", Some(govde)).await
        }
        None => match govde {
            Some(g) => tor_https::istek_yonlendirmeli(&o, &hedef, "POST", Some(g)).await,
            None => tor_https::getir_yonlendirmeli(&o, &hedef).await,
        },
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
                v.push(Satir { metin: String::new(), baglar: Vec::new(), baslik: false, resim: None });
            }
            for p in harfler.chunks(g) {
                v.push(Satir { metin: p.iter().collect(), baglar: Vec::new(), baslik: false, resim: None });
            }
        }
        t.satirlar = v;
        t.baglantilar = Vec::new();
        t.formlar = Vec::new();
        t.kontroller = Vec::new();
        t.resimler = Vec::new();
        t.sayfa_no += 1;
        t.degerler = Vec::new();
        t.odak = None;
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
    let sure = gorev::simdi_ms().saturating_sub(basla);
    crate::seri_yazdirln!("[tarayici] {} {} ms", son_url, sure);
    let kod_notu = if kod == 200 { String::new() } else { format!("HTTP {}: ", kod) };
    t.durum = format!("{}{}  ({}.{} sn)", kod_notu, son_url, sure / 1000, sure % 1000 / 100);
    t.yukleniyor = false;
    t.surum += 1;
}
