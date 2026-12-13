//! Tarayıcı penceresinin motoru: adres → Tor üzerinden HTTPS → metne çevirme → tıklanabilir bağlantılı satırlar.
//! Çizim `masaustu.rs`'dedir; burada yalnızca durum ve ağ görevi vardır.
//! Gizlilik: sayfa ve stil dosyaları indirilir; resimler ve betikler varsayılan olarak İNDİRİLMEZ (Resim / JS düğmeleri).
//! Betikler ayrı, ağa erişemeyen bir kullanıcı modu sürecinde çalışır. Trafik
//! yalnızca Tor'dan geçer (`tor_https`), geçmiş yalnızca RAM'dedir.
//! Sınır: formlar pencerede doldurulamaz (kabukta `form`/`gonder`); arama DuckDuckGo'nun JavaScript'siz sürümüyledir.
use crate::{gorev, html, resim, ses, tor_https, video};
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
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
    /// h1/h2: iki kat büyük çizilir, altındaki satır ona ayrılır.
    pub buyuk: bool,
    pub orta: bool,
    /// Bu satırdan başlayan resim kutusu (`resimler` sırası).
    pub resim: Option<usize>,
    /// (başlangıç sütunu, bitiş (hariç), renk): sayfa rengi dışındaki yazılar.
    pub renkler: Vec<(usize, usize, u32)>,
    /// Satırın blok zemini.
    pub zemin: Option<u32>,
    /// Yan yana sütunlardan gelen satırda: (başlangıç, bitiş) kalın ve zeminli parçalar.
    pub kalinlar: Vec<(usize, usize)>,
    pub zeminler: Vec<(usize, usize, u32)>,
}

/// Resim kutusunun kapladığı satır sayısı.
pub const RESIM_SATIRI: usize = resim::KUTU_Y / 20;
/// Sayfanın rengi belirtilmemişse (Chrome'un varsayılanı gibi).
pub const ZEMIN: u32 = 0xffffff;
pub const YAZI: u32 = 0x202124;
pub const EN_COK_SEKME: usize = 6;

/// Etkin olmayan sekmenin saklanan durumu; etkin sekmeninki `Tarayici`nin alanlarındadır.
#[derive(Default)]
pub struct Sekme {
    adres: String,
    secili: bool,
    pub baslik: String,
    satirlar: Vec<Satir>,
    baglantilar: Vec<String>,
    formlar: Vec<html::Form>,
    degerler: Vec<Vec<String>>,
    kontroller: Vec<html::Kontrol>,
    resimler: Vec<SayfaResmi>,
    durum: String,
    kaydirma: usize,
    zemin: u32,
    yazi_rengi: u32,
    /// Sekmeden ayrılırken video açıktı: dönünce yeniden yüklenir.
    videolu: bool,
    gecmis: VecDeque<String>,
    ileri: Vec<String>,
    su_an: Option<String>,
}

static SAYFA_SAYACI: AtomicU32 = AtomicU32::new(1);
/// Sekme değişince artar: süren yükleme yarıda bırakılır (yanlış sekmeye yazmasın).
static IPTAL: AtomicU32 = AtomicU32::new(0);

fn yeni_sayfa_no() -> u32 {
    SAYFA_SAYACI.fetch_add(1, Ordering::SeqCst)
}

pub struct SayfaResmi {
    url: String,
    pub alt: String,
    pub bag: Option<usize>,
    pub veri: Option<resim::Resim>,
    pub basarisiz: bool,
}

pub struct Tarayici {
    /// Bütün sekmeler; `etkin` sıradaki yer tutucudur.
    pub sekmeler: Vec<Sekme>,
    pub etkin: usize,
    ileri: Vec<String>,
    pub zemin: u32,
    pub yazi_rengi: u32,
    videolu: bool,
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
    /// Sayfa betikleri çalıştırılsın mı (varsayılan kapalı).
    pub js_acik: bool,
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
    /// Oynayan videonun son karesi (hedef boyutta) ve sığdırılacağı alan (masaüstü belirler).
    pub video: Option<resim::Resim>,
    pub video_alani: (usize, usize),
    pub video_duraklat: bool,
    /// Bitmiş videoyu başa sarma isteği.
    video_bastan: bool,
    /// İstenen sarma hedefi (ms), son gösterilen an ve toplam süre.
    video_atla: Option<u64>,
    pub video_konum: u64,
    pub video_sure: u64,
    /// Video tuşları (boşluk, oklar, M, F) etkin mi: adres kutusuna tıklanınca kapanır.
    pub video_kisayol: bool,
    pub video_tam: bool,
    gecmis: VecDeque<String>,
    su_an: Option<String>,
    istek: Option<(String, bool, Option<Vec<u8>>)>, // (hedef, geçmişe eklensin mi, POST gövdesi)
}

const EN_COK_GECMIS: usize = 50;

impl Tarayici {
    pub fn sayfa_no(&self) -> u32 {
        self.sayfa_no
    }
}

pub static TARAYICI: Mutex<Tarayici> = Mutex::new(Tarayici {
    sekmeler: Vec::new(),
    etkin: 0,
    ileri: Vec::new(),
    zemin: ZEMIN,
    yazi_rengi: YAZI,
    videolu: false,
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
    js_acik: false,
    resimler: Vec::new(),
    sayfa_no: 0,
    durum: String::new(),
    yukleniyor: false,
    kaydirma: 0,
    sutun: 80,
    surum: 0,
    video: None,
    video_alani: (640, 360),
    video_duraklat: false,
    video_bastan: false,
    video_atla: None,
    video_konum: 0,
    video_sure: 0,
    video_kisayol: false,
    video_tam: false,
    gecmis: VecDeque::new(),
    su_an: None,
    istek: None,
});

static GOREV_VAR: AtomicBool = AtomicBool::new(false);

const BASLANGIC_ADRESI: &str = "konsey:baslangic";

/// Ana sayfa masaüstünde özel çizilir: (ad, adres).
pub const KISAYOLLAR: [(&str, &str); 4] = [
    ("Tor denetimi", "https://check.torproject.org/"),
    ("torproject.org", "https://www.torproject.org/"),
    ("example.com", "https://example.com/"),
    ("Örnek video", "konsey:video"),
];

impl Tarayici {
    pub fn ana_sayfada(&self) -> bool {
        self.su_an.as_deref() == Some(BASLANGIC_ADRESI)
    }

    pub fn ileri_var(&self) -> bool {
        !self.ileri.is_empty()
    }

    fn takas(&mut self, s: &mut Sekme) {
        use core::mem::swap;
        swap(&mut self.adres, &mut s.adres);
        swap(&mut self.secili, &mut s.secili);
        swap(&mut self.baslik, &mut s.baslik);
        swap(&mut self.satirlar, &mut s.satirlar);
        swap(&mut self.baglantilar, &mut s.baglantilar);
        swap(&mut self.formlar, &mut s.formlar);
        swap(&mut self.degerler, &mut s.degerler);
        swap(&mut self.kontroller, &mut s.kontroller);
        swap(&mut self.resimler, &mut s.resimler);
        swap(&mut self.durum, &mut s.durum);
        swap(&mut self.kaydirma, &mut s.kaydirma);
        swap(&mut self.zemin, &mut s.zemin);
        swap(&mut self.yazi_rengi, &mut s.yazi_rengi);
        swap(&mut self.videolu, &mut s.videolu);
        swap(&mut self.gecmis, &mut s.gecmis);
        swap(&mut self.ileri, &mut s.ileri);
        swap(&mut self.su_an, &mut s.su_an);
    }
}

/// Ana sayfayı etkin sekmeye koyar (ağa çıkılmaz).
fn ana_sayfa_koy(t: &mut Tarayici) {
    goster(t, "", "", "/", &[]);
    t.baslik = "Yeni sekme".to_string();
    t.adres = String::new();
    t.secili = true;
    t.su_an = Some(BASLANGIC_ADRESI.to_string());
    t.istek = None;
    t.durum = "Hazır".to_string();
    t.yukleniyor = false;
    t.videolu = false;
    t.surum += 1;
}

/// Etkin sekmeden ayrılmadan önce: süren yükleme ve video bırakılır.
fn sekmeden_ayril(t: &mut Tarayici) {
    IPTAL.fetch_add(1, Ordering::SeqCst);
    if t.yukleniyor {
        t.yukleniyor = false;
        t.durum = "Durduruldu".to_string();
    }
    t.istek = None;
    t.videolu = t.video.is_some();
    t.video = None;
    t.video_tam = false;
}

fn sekmeyi_sakla(t: &mut Tarayici) {
    let n = t.etkin;
    let mut s = core::mem::take(&mut t.sekmeler[n]);
    t.takas(&mut s);
    t.sekmeler[n] = s;
}

fn sekmeyi_getir(t: &mut Tarayici, n: usize) {
    t.etkin = n;
    sekmeyi_sakla(t); // takas iki yönlüdür: yer tutucu ile alanlar yer değiştirir
    t.odak = None;
    t.sayfa_no = yeni_sayfa_no();
    t.surum += 1;
    if core::mem::take(&mut t.videolu) {
        if let Some(u) = t.su_an.clone() {
            iste(t, u, false);
        }
    }
}

pub fn sekme_sec(n: usize) {
    let mut t = TARAYICI.lock();
    if n == t.etkin || n >= t.sekmeler.len() {
        return;
    }
    sekmeden_ayril(&mut t);
    sekmeyi_sakla(&mut t);
    sekmeyi_getir(&mut t, n);
}

pub fn sekme_ac() {
    let mut t = TARAYICI.lock();
    if t.sekmeler.len() >= EN_COK_SEKME {
        return;
    }
    sekmeden_ayril(&mut t);
    sekmeyi_sakla(&mut t);
    t.sekmeler.push(Sekme::default());
    t.etkin = t.sekmeler.len() - 1;
    t.gecmis.clear();
    t.ileri.clear();
    ana_sayfa_koy(&mut t);
}

pub fn sekme_kapat(n: usize) {
    let mut t = TARAYICI.lock();
    if n >= t.sekmeler.len() {
        return;
    }
    if t.sekmeler.len() == 1 {
        sekmeden_ayril(&mut t);
        t.gecmis.clear();
        t.ileri.clear();
        ana_sayfa_koy(&mut t);
    } else if n == t.etkin {
        sekmeden_ayril(&mut t);
        t.sekmeler.remove(n);
        let yeni = n.min(t.sekmeler.len() - 1);
        sekmeyi_getir(&mut t, yeni);
    } else {
        t.sekmeler.remove(n);
        if n < t.etkin {
            t.etkin -= 1;
        }
        t.surum += 1;
    }
}

pub fn ana_sayfa() {
    let mut t = TARAYICI.lock();
    if t.ana_sayfada() {
        return;
    }
    IPTAL.fetch_add(1, Ordering::SeqCst);
    t.ileri.clear();
    iste(&mut t, BASLANGIC_ADRESI.to_string(), true);
}

pub fn kisayol_ac(n: usize) {
    let mut t = TARAYICI.lock();
    let Some(&(_, url)) = KISAYOLLAR.get(n) else { return };
    t.ileri.clear();
    iste(&mut t, url.to_string(), true);
}

/// Pencere ilk açıldığında: ağ görevini başlatır ve başlangıç sayfasını hazırlar.
pub fn hazirla(sutun: usize) {
    let mut t = TARAYICI.lock();
    t.sutun = sutun.max(30);
    if t.sekmeler.is_empty() {
        t.sekmeler.push(Sekme::default());
        ana_sayfa_koy(&mut t);
    }
    drop(t);
    if !GOREV_VAR.swap(true, Ordering::SeqCst) {
        gorev::baslat(ag_gorevi());
    }
}

/// HTML'i satırlara çevirip bağlantı yerlerini işaretlerden çıkarır.
fn goster(t: &mut Tarayici, metin: &str, host: &str, yol: &str, stiller: &[(String, String)]) {
    let taban = (!host.is_empty()).then_some((host, yol));
    let s = html::metne_cevir_isaretli(metin, t.sutun, taban, t.resimler_acik, stiller);
    t.baglantilar = s.baglantilar.iter().map(|b| html::yonlendirme_coz(b)).collect();
    t.baslik = s.baslik;
    t.satirlar = yerlestir(&s.satirlar, &mut 0, &s.renkler);
    t.degerler = s.formlar.iter().map(|f| f.alanlar.iter().map(|a| a.1.clone()).collect()).collect();
    t.formlar = s.formlar;
    t.kontroller = s.kontroller;
    t.zemin = s.zemin.unwrap_or(ZEMIN);
    t.yazi_rengi = s.yazi.unwrap_or(YAZI);
    // okunmayacak bileşim (koyu zemine koyu yazı gibi): yazı rengi zemine göre seçilir
    if parlaklik(t.zemin).abs_diff(parlaklik(t.yazi_rengi)) < 90 {
        t.yazi_rengi = if parlaklik(t.zemin) < 128 { 0xe8eaed } else { YAZI };
    }
    t.resimler = s.resimler.into_iter().map(|r| SayfaResmi { url: r.url, alt: r.alt, bag: r.bag, veri: None, basarisiz: false }).collect();
    t.sayfa_no = yeni_sayfa_no();
    t.odak = None;
    t.kaydirma = 0;
    t.video = None;
}

pub fn parlaklik(c: u32) -> u32 {
    ((c >> 16 & 255) * 3 + (c >> 8 & 255) * 6 + (c & 255)) / 10
}

/// Yerleşim satırlarını çözer: hücreler ayrı ayrı işlenip yan yana birleştirilir.
fn yerlestir(ham: &[String], i: &mut usize, palet: &[u32]) -> Vec<Satir> {
    let mut v = Vec::new();
    let mut duz = *i;
    while *i < ham.len() {
        match ham[*i].chars().next() {
            Some(html::IZGARA_BAS) => {
                v.extend(satirlari_ayir(&ham[duz..*i], palet));
                *i += 1;
                let mut hucreler: Vec<(usize, Vec<Satir>)> = Vec::new();
                while *i < ham.len() && ham[*i].starts_with(html::HUCRE) {
                    let g = ham[*i].chars().nth(1).map_or(0, |c| (c as usize).saturating_sub(32));
                    *i += 1;
                    hucreler.push((g, yerlestir(ham, i, palet)));
                }
                if ham.get(*i).is_some_and(|s| s.starts_with(html::IZGARA_SON)) {
                    *i += 1;
                }
                v.extend(birlestir(hucreler));
                duz = *i;
            }
            Some(html::HUCRE | html::IZGARA_SON) => break,
            _ => *i += 1,
        }
    }
    v.extend(satirlari_ayir(&ham[duz..*i], palet));
    v
}

fn birlestir(hucreler: Vec<(usize, Vec<Satir>)>) -> Vec<Satir> {
    let mut v: Vec<Satir> = Vec::new();
    let mut x = 0;
    for (g, satirlar) in hucreler {
        let ilk = satirlar.iter().position(|s| !s.metin.is_empty()).unwrap_or(satirlar.len());
        let son = satirlar.iter().rposition(|s| !s.metin.is_empty()).map_or(ilk, |n| n + 1);
        for (r, s) in satirlar.into_iter().skip(ilk).take(son - ilk).enumerate() {
            while v.len() <= r {
                v.push(bos_satir());
            }
            let hedef = &mut v[r];
            let boy = s.metin.chars().count();
            let kay = x + if s.orta { g.saturating_sub(boy) / 2 } else { 0 };
            let var = hedef.metin.chars().count();
            hedef.metin.extend(core::iter::repeat(' ').take(kay.saturating_sub(var)));
            hedef.metin.push_str(&s.metin);
            hedef.baglar.extend(s.baglar.iter().map(|b| (b.0 + kay, b.1 + kay, b.2)));
            hedef.renkler.extend(s.renkler.iter().map(|b| (b.0 + kay, b.1 + kay, b.2)));
            if (s.baslik || s.buyuk) && boy > 0 {
                hedef.kalinlar.push((kay, kay + boy));
            }
            hedef.kalinlar.extend(s.kalinlar.iter().map(|b| (b.0 + kay, b.1 + kay)));
            if let Some(z) = s.zemin {
                hedef.zeminler.push((x, x + g, z));
            }
            hedef.zeminler.extend(s.zeminler.iter().map(|b| (b.0 + kay, b.1 + kay, b.2)));
        }
        x += g + html::SUTUN_ARASI;
    }
    v
}

/// İşaret karakterlerini satırlardan ayıklar; bağlantı birden çok satıra taşabilir.
fn satirlari_ayir(ham: &[String], palet: &[u32]) -> Vec<Satir> {
    let mut renk: Option<u32> = None;
    let mut blok_zemini: Option<u32> = None;
    let mut acik: Option<usize> = None;
    let mut baslikta = false;
    let mut kalinda = false;
    let mut ortada = false;
    let mut v = Vec::with_capacity(ham.len());
    for s in ham {
        let mut metin = String::new();
        let mut baglar = Vec::new();
        let mut sutun = 0usize;
        let mut bas = 0usize;
        let mut baslik = baslikta || kalinda;
        let mut buyuk = baslikta;
        let mut orta = ortada;
        let mut isaretli_satir = false;
        let mut resim_no = None;
        let mut renkler: Vec<(usize, usize, u32)> = Vec::new();
        let mut satir_zemini = None;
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
                    buyuk = true;
                }
                Some(html::Isaret::BaslikSon) => {
                    baslikta = false;
                    isaretli_satir = true;
                }
                Some(html::Isaret::KalinBas) => {
                    kalinda = true;
                    baslik = true;
                }
                Some(html::Isaret::KalinSon) => {
                    kalinda = false;
                    isaretli_satir = true;
                }
                Some(html::Isaret::OrtaBas) => {
                    ortada = true;
                    orta = true;
                    isaretli_satir = true;
                }
                Some(html::Isaret::OrtaSon) => {
                    ortada = false;
                    isaretli_satir = true;
                }
                Some(html::Isaret::Resim(n)) => resim_no = Some(n),
                Some(html::Isaret::Renk(n)) => renk = n.and_then(|n| palet.get(n).copied()),
                Some(html::Isaret::Zemin(n)) => blok_zemini = n.and_then(|n| palet.get(n).copied()),
                None => {
                    if sutun == 0 || satir_zemini.is_none() {
                        satir_zemini = blok_zemini;
                    }
                    if let Some(r) = renk {
                        match renkler.last_mut() {
                            Some(son) if son.1 == sutun && son.2 == r => son.1 += 1,
                            _ => renkler.push((sutun, sutun + 1, r)),
                        }
                    }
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
        // yalnızca işaretten oluşan satır yer kaplamasın
        if isaretli_satir && metin.is_empty() && resim_no.is_none() {
            continue;
        }
        let buyuk = buyuk && !metin.is_empty();
        v.push(Satir { metin, baglar, baslik, buyuk, orta, resim: resim_no, renkler, zemin: satir_zemini, kalinlar: Vec::new(), zeminler: Vec::new() });
        if buyuk {
            v.push(Satir { zemin: satir_zemini, ..bos_satir() });
        }
        if resim_no.is_some() {
            v.extend((1..RESIM_SATIRI).map(|_| bos_satir()));
        }
    }
    // aynı zeminli iki satırın arasındaki boşluk da boyanır
    let mut ust: Option<u32> = None;
    let mut i = 0;
    while i < v.len() {
        if v[i].metin.is_empty() && v[i].zemin.is_none() {
            let son = (i..v.len()).find(|&k| !v[k].metin.is_empty()).unwrap_or(v.len());
            if ust.is_some() && v.get(son).and_then(|s| s.zemin) == ust {
                v[i..son].iter_mut().for_each(|s| s.zemin = ust);
            }
            i = son;
            ust = None;
            continue;
        }
        ust = v[i].zemin;
        i += 1;
    }
    v
}

fn bos_satir() -> Satir {
    Satir { metin: String::new(), baglar: Vec::new(), baslik: false, buyuk: false, orta: false, resim: None, renkler: Vec::new(), zemin: None, kalinlar: Vec::new(), zeminler: Vec::new() }
}

/// Adres kutusundaki metin adres mi, arama mı?
fn hedef_yorumla(girdi: &str) -> String {
    let g = girdi.trim();
    if g.starts_with("konsey:") || g.starts_with("ara:") || g.starts_with("https://") || g.starts_with("http://") {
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
        if gecmise {
            gecmise_isle(t, hedef, true);
        }
        ana_sayfa_koy(t);
        return;
    }
    // yeni sayfa gelene kadar eski video ekranda kalmasın
    t.video = None;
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
    t.ileri.clear();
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
    t.ileri.clear();
    iste(&mut t, h, true);
}

/// JavaScript ile açılan sayfanın yeniden çalıştırılabilmesi için saklananlar.
#[derive(Clone)]
struct JsOturumu {
    sayfa_no: u32,
    metin: String,
    url: String,
    host: String,
    yol: String,
    kodlar: Vec<String>,
    stiller: Vec<(String, String)>,
    /// (adres, yanıt); alınamayan için `None`.
    yanitlar: Vec<(String, Option<String>)>,
    tiklar: Vec<String>,
}

static JS_OTURUMU: Mutex<Option<JsOturumu>> = Mutex::new(None);
static TIK: Mutex<Option<String>> = Mutex::new(None);

pub fn baglanti_ac(n: usize) {
    let tik = TARAYICI.lock().baglantilar.get(n).and_then(|b| b.strip_prefix("js-tik:").map(String::from));
    if let Some(no) = tik {
        *TIK.lock() = Some(no);
        return;
    }
    let mut t = TARAYICI.lock();
    let Some(url) = t.baglantilar.get(n).cloned() else { return };
    t.ileri.clear();
    iste(&mut t, url, true);
}

pub fn geri() {
    let mut t = TARAYICI.lock();
    let Some(onceki) = t.gecmis.pop_back() else { return };
    if let Some(s) = t.su_an.take() {
        t.ileri.push(s); // şimdiki sayfa geçmişe değil "ileri"ye gider
    }
    iste(&mut t, onceki, false);
}

pub fn ileri() {
    let mut t = TARAYICI.lock();
    let Some(sonraki) = t.ileri.pop() else { return };
    iste(&mut t, sonraki, true);
}

pub fn yenile() {
    let mut t = TARAYICI.lock();
    let Some(h) = t.su_an.clone() else { return };
    iste(&mut t, h, false);
}

pub fn geri_var() -> bool {
    !TARAYICI.lock().gecmis.is_empty()
}

pub fn js_ac_kapat() {
    let acik = {
        let mut t = TARAYICI.lock();
        t.js_acik = !t.js_acik;
        t.surum += 1;
        t.js_acik
    };
    crate::seri_yazdirln!("[tarayici] JavaScript {}", if acik { "açık" } else { "kapalı" });
    yenile();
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
    let zemin = TARAYICI.lock().zemin;
    let cozulen = cozulen.and_then(|v| resim::coz(&v, zemin));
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

// ------------------------------------------------------------------------------------------------ video

const ORNEK_ADRESI: &str = "konsey:video";
/// Aynı örnek, ağdan iniyormuş gibi parça parça verilir (inerken oynatmayı ağsız denemek için).
const ORNEK_AKIS_ADRESI: &str = "konsey:video-akis";
static ORNEK_VIDEO: &[u8] = include_bytes!("../varlik/ornek.mp4");
/// İndirilen video en çok bu kadar olabilir (tamamı RAM'de tutulur).
const EN_COK_VIDEO: usize = 48 * 1024 * 1024;

/// İndirme görevi ile oynatıcının paylaştığı tampon. `no` değişirse eski indirme bırakılır.
struct Akis {
    veri: Vec<u8>,
    toplam: Option<usize>,
    bitti: bool,
    hata: Option<String>,
    no: u32,
}

static AKIS: Mutex<Akis> = Mutex::new(Akis { veri: Vec::new(), toplam: None, bitti: false, hata: None, no: 0 });

/// Önceki videoyu (ve sürüyorsa indirmesini) bırakır; yeni akışın numarasını döndürür.
fn akis_sifirla() -> u32 {
    let mut a = AKIS.lock();
    a.veri = Vec::new();
    a.toplam = None;
    a.bitti = false;
    a.hata = None;
    a.no = a.no.wrapping_add(1);
    a.no
}

/// İndirilen parçayı tampona ekler; `false`: indirme kesilsin.
fn akis_ekle(no: u32, parca: &[u8], toplam: Option<usize>) -> bool {
    let mut a = AKIS.lock();
    if a.no != no {
        return false;
    }
    a.toplam = toplam;
    let gereken = toplam.unwrap_or(0).max(a.veri.len() + parca.len());
    let fazla = gereken.saturating_sub(a.veri.len());
    if gereken > EN_COK_VIDEO || a.veri.try_reserve(fazla).is_err() {
        a.hata = Some(format!("video çok büyük (en çok {} MB)", EN_COK_VIDEO / (1024 * 1024)));
        return false;
    }
    a.veri.extend_from_slice(parca);
    true
}

fn akis_bitir(no: u32, hata: Option<String>) {
    let mut a = AKIS.lock();
    if a.no == no {
        a.bitti = true;
        if a.hata.is_none() {
            a.hata = hata;
        }
    }
}

/// Video adresini Tor üzerinden indirir; yeni bir sayfaya geçilirse (ya da pencere başka videoya dönerse) bırakır.
async fn indir(o: alloc::sync::Arc<crate::tor_dizin::Onyukleme>, url: String, no: u32) {
    let _kilit = ag_kilidi().await;
    let sonuc = {
        let mut f = core::pin::pin!(tor_https::akis_getir(&o, &url, |p, t| akis_ekle(no, p, t)));
        core::future::poll_fn(|cx| {
            if AKIS.lock().no != no {
                return core::task::Poll::Ready(Ok(())); // vazgeçildi: bağlantı bırakılır
            }
            core::future::Future::poll(f.as_mut(), cx)
        })
        .await
    };
    akis_bitir(no, sonuc.err());
}

async fn ornek_akit(no: u32) {
    for p in ORNEK_VIDEO.chunks(ORNEK_VIDEO.len() / 80 + 1) {
        gorev::uyku_ms(100).await;
        if !akis_ekle(no, p, Some(ORNEK_VIDEO.len())) {
            return;
        }
    }
    akis_bitir(no, None);
}

/// Ses düzeyi gibi yalnızca görünümü değiştiren durumlarda yeniden çizim ister.
pub fn video_yeniden_ciz() {
    TARAYICI.lock().surum += 1;
}

/// Tarayıcı penceresi öndeyken oynatılır; değilse video durur (görünmeyen kare çözülmez).
static GORUNUR: AtomicBool = AtomicBool::new(false);

pub fn gorunur_ayarla(g: bool) {
    GORUNUR.store(g, Ordering::Relaxed);
}

/// Boşluk tuşu / görüntüye tıklama: durdur, sürdür ya da bitmiş videoyu başa sar. Video yoksa `false`.
pub fn video_dugme() -> bool {
    let mut t = TARAYICI.lock();
    if t.video.is_none() {
        return false;
    }
    t.video_duraklat = !t.video_duraklat;
    t.video_bastan = true;
    t.surum += 1;
    true
}

/// Videoyu bulunduğu yerden `fark_ms` kadar ileri/geri sarar.
pub fn video_sar(fark_ms: i64) {
    let mut t = TARAYICI.lock();
    let simdiki = t.video_atla.unwrap_or(t.video_konum);
    let hedef = simdiki.saturating_add_signed(fark_ms).min(t.video_sure.saturating_sub(200));
    t.video_atla = Some(hedef);
}

/// Videonun `binde`/1000 noktasına sarar (ilerleme çubuğuna tıklama).
pub fn video_oran(binde: u64) {
    let mut t = TARAYICI.lock();
    let hedef = (t.video_sure * binde.min(1000) / 1000).min(t.video_sure.saturating_sub(200));
    t.video_atla = Some(hedef);
}

struct Oynatma {
    /// Dosya başlığı (moov) henüz gelmediyse None.
    oy: Option<video::Oynatici>,
    no: u32,
    ad: String,
    sayfa_no: u32,
    /// Saat: `simdi_ms - baslangic` = videodaki konum.
    baslangic: u64,
    konum: u64,
    durdu: bool,
    bitti: bool,
    sirada: Option<(u64, video::YuvFrame)>,
    kare: u32,
    ilk_an: u64,
    /// İndirme beklerken son durum yazısının anı.
    son_bilgi: u64,
    /// Sesli oynatmada saat ses kartıdır: konumun 0 olduğu andaki çalınan kare sayısı.
    ses_bas: Option<u64>,
    /// Çözülmüş ama henüz ses halkasına sığmamış örnekler.
    pcm: Vec<i16>,
    ses_caliyor: bool,
    /// Ses izi video bitmeden tükendi: saat duvar saatine döner.
    ses_tukendi: bool,
    /// Ses halkası boşaldı: yarım saniyelik veri birikene kadar halkaya yazılmaz (kesik kesik çalmasın).
    tamponluyor: bool,
    atlanan: u32,
    /// Sarma sonrası: bu andan önceki kareler gösterilmez.
    atlama: Option<u64>,
    /// Ses saatinin başladığı video anı (ms).
    taban: u64,
}

impl Drop for Oynatma {
    fn drop(&mut self) {
        ses::sifirla();
    }
}

/// Ses halkasında tutulmaya çalışılan süre (kare): yarım saniye.
const SES_ONDE: u64 = 24_000;
/// İndirme yetişemeyip halka boşaldıysa, sürdürmeden önce biriktirilen süre (kare): dört saniye. Kısa kısa
/// kesilmek yerine seyrek ve daha uzun beklenir.
const SES_YENIDEN: usize = 192_000;

fn sure_yaz(ms: u64) -> String {
    format!("{:02}:{:02}", ms / 60_000, ms / 1000 % 60)
}

/// Boş video sayfasını açar; kareler `AKIS`tan geldikçe oynatılır.
fn video_sayfasi(no: u32, ad: &str) -> Oynatma {
    let mut t = TARAYICI.lock();
    goster(&mut t, "", "", "/", &[]);
    t.baslik = "Video".to_string();
    t.video = Some(resim::Resim { g: 0, y: 0, rgb: Vec::new() });
    t.video_duraklat = false;
    t.video_bastan = false;
    t.video_atla = None;
    t.video_konum = 0;
    t.video_sure = 0;
    t.video_kisayol = true;
    t.video_tam = false;
    t.durum = format!("İndiriliyor: {}", ad);
    t.yukleniyor = false;
    t.surum += 1;
    Oynatma { oy: None, no, ad: ad.to_string(), sayfa_no: t.sayfa_no, baslangic: 0, konum: 0, durdu: true, bitti: false, sirada: None, kare: 0, ilk_an: 0, son_bilgi: 0, ses_bas: None, pcm: Vec::new(), ses_caliyor: false, ses_tukendi: false, tamponluyor: false, atlanan: 0, atlama: None, taban: 0 }
}

impl Oynatma {
    fn durum_yaz(&self, t: &mut Tarayici, ne: &str) {
        let toplam = self.oy.as_ref().map_or(0, |o| o.video.sure_ms);
        t.video_konum = self.konum;
        t.video_sure = toplam;
        let toplam = if toplam == 0 { String::from("--:--") } else { sure_yaz(toplam) };
        let tus = if t.video_duraklat || self.bitti { "oynat" } else { "durdur" };
        t.durum = format!("{}  {} / {}   (Boşluk: {})", ne, sure_yaz(self.konum), toplam, tus);
        t.surum += 1;
    }

    /// Veri beklenirken (yarım saniyede bir) ne kadar indiğini yazar.
    fn bekleme_yaz(&mut self, boy: usize, toplam: Option<usize>) {
        self.durdu = true;
        // görüntü beklenirken de ses halkası beslenir; ses verisi azalırsa o da durur
        if self.sesli() && !self.ses_tukendi && self.kare > 0 {
            self.ses_yonet();
        }
        let simdi = gorev::simdi_ms();
        if simdi < self.son_bilgi + 500 {
            return;
        }
        self.son_bilgi = simdi;
        let ne = match toplam.filter(|&t| t > 0) {
            Some(t) => format!("İndiriliyor %{} ({} KB)", boy * 100 / t, boy / 1024),
            None => format!("İndiriliyor ({} KB)", boy / 1024),
        };
        self.durum_yaz(&mut TARAYICI.lock(), &ne);
    }

    fn sesli(&self) -> bool {
        ses::var() && self.oy.as_ref().map_or(false, |o| o.video.sesli())
    }

    /// Duraklatma: halkada bekleyen ses geri alınır, sürdürünce kaldığı yerden çalar.
    fn ses_durdur(&mut self) {
        if self.ses_caliyor {
            let mut geri = ses::geri_al();
            geri.append(&mut self.pcm);
            self.pcm = geri;
            self.ses_caliyor = false;
        }
    }

    /// Ses halkasını yaklaşık yarım saniye dolu tutar.
    fn ses_besle(&mut self) {
        let hepsi_indi = AKIS.lock().bitti;
        if ses::bekleyen_kare() == 0 && !hepsi_indi {
            self.tamponluyor = true;
        }
        if self.tamponluyor {
            // ilk açılışta yarım saniye yeter; çalarken boşaldıysa daha fazla biriktirilir
            let esik = 2 * if self.kare == 0 { SES_ONDE as usize } else { SES_YENIDEN };
            let a = AKIS.lock();
            let Some(o) = self.oy.as_mut() else { return };
            while a.no == self.no && self.pcm.len() < esik && o.ses_sonraki(&a.veri, &mut self.pcm) {}
            if self.pcm.len() < esik && !a.bitti {
                let (boy, toplam, oran) = (a.veri.len(), a.toplam, self.pcm.len() * 100 / esik);
                drop(a);
                if self.kare > 0 && gorev::simdi_ms() >= self.son_bilgi + 500 {
                    self.son_bilgi = gorev::simdi_ms();
                    let inen = toplam.filter(|&t| t > 0).map_or_else(|| format!("{} KB", boy / 1024), |t| format!("indi %{}", boy * 100 / t));
                    self.durum_yaz(&mut TARAYICI.lock(), &format!("Ara belleğe alınıyor %{} ({})", oran, inen));
                }
                return;
            }
            self.tamponluyor = false;
        }
        let mut tur = 0;
        while ses::bekleyen_kare() < SES_ONDE && tur < 40 {
            tur += 1;
            if self.pcm.is_empty() {
                let a = AKIS.lock();
                if a.no != self.no || !self.oy.as_mut().map_or(false, |o| o.ses_sonraki(&a.veri, &mut self.pcm)) {
                    if a.bitti && ses::bekleyen_kare() == 0 {
                        self.ses_tukendi = true;
                        self.durdu = true;
                    }
                    break;
                }
                continue;
            }
            let n = ses::yaz(&self.pcm);
            if n == 0 {
                break;
            }
            self.pcm.drain(..2 * n);
        }
    }

    /// Halkayı besler ve çalmıyorsa başlatır. Veri gecikirse akış DURDURULMAZ (dur-kalk sesi bozar): halka
    /// sessizlik çalar, saat ise yalnızca gerçek ses çalındıkça ilerlediğinden görüntü de bekler.
    fn ses_yonet(&mut self) {
        self.ses_besle();
        if !self.ses_caliyor && !self.ses_tukendi && ses::bekleyen_kare() > 0 {
            ses::calistir(true);
            self.ses_caliyor = true;
        }
    }

    /// Sıradaki kareyi tampondan çözer. `Ok(false)`: veri bekleniyor.
    fn hazirla_kare(&mut self) -> Result<bool, String> {
        let a = AKIS.lock();
        if a.no != self.no {
            return Err(String::from("indirme bırakıldı"));
        }
        if let Some(e) = &a.hata {
            return Err(e.clone());
        }
        if self.oy.is_none() {
            match video::Video::ac(&a.veri, a.bitti) {
                Ok(v) => {
                    // büyük kareler için çözücü çok bellek ister
                    if v.g > 1280 && crate::bellek::yigin_boyu() < 160 * 1024 * 1024 {
                        return Err(String::from("bu video için bellek yetmiyor (en çok 1280x720)"));
                    }
                    crate::seri_yazdirln!("[tarayici] video {}x{} {} kare {} ms ({} / {} bayt indi)", v.g, v.y, v.kare_sayisi(), v.sure_ms, a.veri.len(), a.toplam.unwrap_or(0));
                    TARAYICI.lock().baslik = format!("Video {}x{}", v.g, v.y);
                    self.oy = Some(video::Oynatici::yeni(v));
                }
                Err(video::Acma::Eksik) => {
                    let (boy, toplam) = (a.veri.len(), a.toplam);
                    drop(a);
                    self.bekleme_yaz(boy, toplam);
                    return Ok(false);
                }
                Err(video::Acma::Hata(e)) => return Err(e.to_string()),
            }
        }
        let Some(oy) = self.oy.as_mut() else { return Ok(false) };
        match oy.sonraki(&a.veri, a.bitti)? {
            video::Sonraki::Kare(p, k) => {
                self.sirada = Some((p, k));
                Ok(true)
            }
            video::Sonraki::Bekle => {
                let (boy, toplam) = (a.veri.len(), a.toplam);
                drop(a);
                self.bekleme_yaz(boy, toplam);
                Ok(false)
            }
            video::Sonraki::Bitti => {
                drop(a);
                self.bitti = true;
                crate::seri_yazdirln!("[tarayici] video bitti: {} kare, {} ms", self.kare, gorev::simdi_ms().saturating_sub(self.ilk_an));
                self.durum_yaz(&mut TARAYICI.lock(), "Bitti");
                Ok(false)
            }
        }
    }

    /// Sarma isteğini uygular: ses halkası boşaltılır, saat hedeften yeniden başlar.
    fn atla(&mut self, hedef: u64) {
        let Some(o) = self.oy.as_mut() else { return };
        let an = {
            let a = AKIS.lock();
            if a.no != self.no {
                return;
            }
            o.atla(&a.veri, hedef)
        };
        self.saati_sifirla();
        self.sirada = None;
        self.bitti = false;
        self.konum = an;
        self.taban = an;
        self.atlama = Some(an);
        // kare çizilmeden gelen ikinci sarma da yeni andan saysın
        TARAYICI.lock().video_konum = an;
    }

    fn saati_sifirla(&mut self) {
        ses::sifirla();
        self.durdu = true;
        self.kare = 0;
        self.ses_bas = None;
        self.ses_caliyor = false;
        self.ses_tukendi = false;
        self.tamponluyor = false;
        self.atlanan = 0;
        self.pcm.clear();
    }

    /// Zamanı geldiyse bir kare gösterir. `Err`: oynatma sürdürülemiyor.
    fn adim(&mut self) -> Result<(), String> {
        let (duraklat, dugme, alan) = {
            let mut t = TARAYICI.lock();
            let d = core::mem::replace(&mut t.video_bastan, false);
            (t.video_duraklat, d, t.video_alani)
        };
        // çalınan bölge her turda silinsin (duraklatılmışken de)
        let _ = ses::bekleyen_kare();
        let istek = if self.oy.is_some() { TARAYICI.lock().video_atla.take() } else { None };
        if let Some(h) = istek {
            self.atla(h);
        }
        if self.bitti {
            // görüntü bittiyse sesin kalanı da çalınır
            if self.ses_caliyor && !self.ses_tukendi {
                self.ses_besle();
            }
            // hepsi çalındıysa akış durur
            if self.ses_caliyor && self.pcm.is_empty() && ses::bekleyen_kare() == 0 {
                ses::calistir(false);
                self.ses_caliyor = false;
            }
            if !dugme {
                return Ok(());
            }
            TARAYICI.lock().video_duraklat = false;
            if let Some(o) = self.oy.as_mut() {
                o.bastan();
            }
            self.bitti = false;
            self.konum = 0;
            self.taban = 0;
            self.atlama = None;
            self.saati_sifirla();
            return Ok(());
        }
        if !GORUNUR.load(Ordering::Relaxed) || (duraklat && self.kare > 0) {
            self.ses_durdur();
            if !self.durdu || dugme {
                self.durdu = true;
                self.durum_yaz(&mut TARAYICI.lock(), "Duraklatıldı");
            }
            return Ok(());
        }
        if self.sirada.is_none() && !self.hazirla_kare()? {
            return Ok(());
        }
        // sarmadan sonra anahtar kareyle hedef arasındaki kareler çözülür ama gösterilmez
        if let Some(h) = self.atlama {
            for _ in 0..8 {
                if !self.sirada.as_ref().is_some_and(|s| s.0 < h) {
                    break;
                }
                if let (Some((_, k)), Some(o)) = (self.sirada.take(), self.oy.as_mut()) {
                    o.geri_ver(k);
                }
                if !self.hazirla_kare()? {
                    return Ok(());
                }
            }
            if self.sirada.as_ref().is_some_and(|s| s.0 < h) {
                return Ok(());
            }
            self.atlama = None;
        }
        let Some((pts, _)) = self.sirada else { return Ok(()) };
        let simdi = gorev::simdi_ms();
        if self.sesli() && !self.ses_tukendi {
            // saat ses kartıdır: görüntü sese uyar
            let bas = *self.ses_bas.get_or_insert_with(ses::calinan_kare);
            self.ses_yonet();
            self.durdu = false;
            let konum = self.taban + ses::calinan_kare().saturating_sub(bas) * 1000 / video::SES_HZ as u64;
            if konum < pts {
                return Ok(());
            }
            // çok geride kalındıysa kare çözülür ama çizilmez (sesle arayı kapatmak için)
            if konum > pts + 120 && self.atlanan < 8 {
                self.atlanan += 1;
                if let (Some((_, k)), Some(o)) = (self.sirada.take(), self.oy.as_mut()) {
                    o.geri_ver(k);
                }
                return Ok(());
            }
            self.atlanan = 0;
        } else {
            // duraklamadan/beklemeden dönüşte ya da makine yetişemiyorsa saat ileri alınır (kare atlanmaz)
            if self.durdu || simdi > self.baslangic + pts + 100 {
                self.baslangic = simdi.saturating_sub(pts);
                self.durdu = false;
            }
            if simdi < self.baslangic + pts {
                return Ok(());
            }
        }
        let Some((pts, kare)) = self.sirada.take() else { return Ok(()) };
        // en boy oranı korunarak pencere alanını dolduracak kadar büyütülür (küçültülür)
        let (ag, ay) = (alan.0.clamp(16, 1920), alan.1.clamp(16, 1088));
        let (kg, ky) = (kare.width.max(1), kare.height.max(1));
        let (hg, hy) = if ag * ky <= ay * kg { (ag, ag * ky / kg) } else { (ay * kg / ky, ay) };
        let (hg, hy) = (hg.max(1), hy.max(1));
        let mut rgb = {
            let mut t = TARAYICI.lock();
            t.video.as_mut().map(|r| core::mem::take(&mut r.rgb)).unwrap_or_default()
        };
        video::rgb_yap(&kare, hg, hy, &mut rgb);
        if let Some(o) = self.oy.as_mut() {
            o.geri_ver(kare);
        }
        self.konum = pts;
        if self.kare == 0 {
            self.ilk_an = simdi;
        }
        self.kare += 1;
        let mut t = TARAYICI.lock();
        t.video = Some(resim::Resim { g: hg, y: hy, rgb });
        self.durum_yaz(&mut t, "Oynuyor");
        Ok(())
    }
}

/// Tor Browser'daki "Yeni Kimlik" gibi: çerezler, saklı devreler, gezinti geçmişi, açık sayfa, form
/// değerleri, resimler ve inen video bırakılır; süren istekler yarıda kesilir. Giriş rölesi bilerek değişmez.
pub fn yeni_kimlik() {
    tor_https::cerezleri_sil();
    *JS_OTURUMU.lock() = None;
    *TIK.lock() = None;
    akis_sifirla();
    let mut t = TARAYICI.lock();
    IPTAL.fetch_add(1, Ordering::SeqCst);
    t.sekmeler.clear();
    t.sekmeler.push(Sekme::default());
    t.etkin = 0;
    t.gecmis.clear();
    t.ileri.clear();
    t.su_an = None;
    t.istek = None;
    t.videolu = false;
    goster(&mut t, "<title>Yeni kimlik</title><h1>Yeni kimlik</h1><p>Çerezler, saklı Tor devreleri, gezinti geçmişi ve açık sayfa silindi. Sonraki istekler yeni devrelerden gider.</p><p>Giriş rölesi bilerek aynı kalır; siteye kendiniz giriş yaparsanız yine tanınırsınız.</p>", "", "/", &[]);
    t.adres = String::new();
    t.secili = true;
    t.odak = None;
    t.durum = "Yeni kimlik hazır".to_string();
    t.yukleniyor = false;
    t.surum += 1;
    crate::seri_yazdirln!("[tarayici] yeni kimlik");
}

/// Sekme değişirse yüklemeyi yarıda bırakır.
async fn iptalli<F: core::future::Future>(is: F) -> Option<F::Output> {
    let no = IPTAL.load(Ordering::SeqCst);
    let mut is = core::pin::pin!(is);
    core::future::poll_fn(|cx| {
        if IPTAL.load(Ordering::SeqCst) != no {
            return core::task::Poll::Ready(None);
        }
        is.as_mut().poll(cx).map(Some)
    })
    .await
}

async fn ag_gorevi() {
    let mut oynatma: Option<Oynatma> = None;
    loop {
        gorev::uyku_ms(if oynatma.is_some() { 10 } else { 30 }).await;
        let istek = TARAYICI.lock().istek.take();
        if let Some((hedef, gecmise, govde)) = istek {
            oynatma = None;
            akis_sifirla();
            oynatma = crate::tor_akis::kimlikle(iptalli(getir(hedef, gecmise, govde))).await.flatten().flatten();
            continue;
        }
        let tik = TIK.lock().take();
        if let Some(no) = tik {
            crate::tor_akis::kimlikle(iptalli(tikla(no))).await;
            continue;
        }
        let sayfa = TARAYICI.lock().sayfa_no;
        if oynatma.as_ref().map_or(false, |o| o.sayfa_no != sayfa) {
            oynatma = None;
            akis_sifirla();
        }
        match oynatma.as_mut() {
            Some(o) => {
                if let Err(e) = o.adim() {
                    oynatma = None;
                    akis_sifirla();
                    bitir(format!("Video oynatılamadı: {}", e));
                }
            }
            None => {
                crate::tor_akis::kimlikle(sonraki_resim()).await;
            }
        }
    }
}

/// Sayfa adresini geçmişe ekler ve şimdiki adres yapar.
fn gecmise_isle(t: &mut Tarayici, yeni: String, gecmise: bool) {
    if gecmise {
        if let Some(eski) = t.su_an.take() {
            if t.gecmis.len() >= EN_COK_GECMIS {
                t.gecmis.pop_front();
            }
            t.gecmis.push_back(eski);
        }
    }
    t.su_an = Some(yeni);
}

fn bitir(durum: String) {
    let mut t = TARAYICI.lock();
    t.durum = durum;
    t.yukleniyor = false;
    t.surum += 1;
}

const DOM_JS: &str = include_str!("../../js/dom.js");
const EN_COK_DIS_BETIK: usize = 8;
const EN_COK_BETIK_BAYT: usize = 2 << 20;
const BETIK_SURESI_MS: u64 = 40_000;
/// Yalnızca ölçüm/reklam yapan adresler hiç indirilmez.
const IZLEYICILER: [&str; 8] =
    ["googletagmanager.", "google-analytics.", "doubleclick.", "connect.facebook.", "hotjar.", "clarity.ms", "cloudflareinsights.", "performance.radar.cloudflare."];

const EN_COK_ISTEK: usize = 8;
const ISTEK_TURU: usize = 3;

/// Betikler yalnızca sayfanın kendi sitesinden (son iki etiket aynı) veri isteyebilir.
fn ayni_site(a: &str, b: &str) -> bool {
    let kok = |h: &str| {
        let mut p: Vec<&str> = h.rsplit('.').take(2).collect();
        p.reverse();
        p.join(".")
    };
    kok(a) == kok(b)
}

/// Sayfanın betiklerini toplar.
async fn betikleri_topla(o: &crate::tor_dizin::Onyukleme, metin: &str, taban: (&str, &str)) -> Vec<String> {
    let liste = html::betikler(metin, Some(taban));
    if liste.is_empty() {
        return Vec::new();
    }
    {
        let mut t = TARAYICI.lock();
        t.durum = "Sayfa betikleri yükleniyor...".to_string();
        t.surum += 1;
    }
    let basla = gorev::simdi_ms();
    let mut kodlar: Vec<String> = Vec::new();
    let (mut dis, mut toplam) = (0, 0);
    for b in liste.into_iter().take(80) {
        let kod = match b {
            Err(k) => k.to_string(),
            Ok(url) => {
                let kalan = BETIK_SURESI_MS.saturating_sub(gorev::simdi_ms().saturating_sub(basla));
                let mut kod = String::new();
                if !url.is_empty() && dis < EN_COK_DIS_BETIK && kalan > 0 && !IZLEYICILER.iter().any(|i| url.contains(i)) {
                    dis += 1;
                    if let Some(Some(v)) = gorev::zaman_asimi(kalan, tor_https::resim_getir(o, &url, 800 * 1024)).await {
                        crate::seri_yazdirln!("[tarayici] betik {} ({} bayt)", url, v.len());
                        kod = html::metin_coz(&v, "text/javascript");
                    }
                }
                kod
            }
        };
        toplam += kod.len();
        kodlar.push(if toplam > EN_COK_BETIK_BAYT { String::new() } else { kod });
    }
    kodlar
}

/// Motorun çıktısı: baştaki `\u{1}istek adres` / `\u{1}git adres` satırları ve HTML.
struct MotorSonucu {
    html: String,
    istekler: Vec<String>,
    git: Option<String>,
}

async fn motoru_calistir(j: &JsOturumu) -> Result<MotorSonucu, &'static str> {
    {
        let mut t = TARAYICI.lock();
        t.durum = "Sayfa betikleri çalıştırılıyor...".to_string();
        t.surum += 1;
    }
    gorev::uyku_ms(60).await; // durum yazısı çizilsin
    let mut girdi = Vec::new();
    let ekle = |v: &mut Vec<u8>, s: &str| {
        v.extend_from_slice(&(s.len() as u32).to_le_bytes());
        v.extend_from_slice(s.as_bytes());
        v.push(0);
    };
    ekle(&mut girdi, DOM_JS);
    ekle(&mut girdi, &j.metin);
    ekle(&mut girdi, &j.url);
    girdi.extend_from_slice(&(j.kodlar.len() as u32).to_le_bytes());
    for k in &j.kodlar {
        ekle(&mut girdi, k);
    }
    girdi.extend_from_slice(&(j.yanitlar.len() as u32).to_le_bytes());
    for (u, y) in &j.yanitlar {
        ekle(&mut girdi, u);
        // baştaki karakter: 1 alındı, 0 alınamadı
        ekle(&mut girdi, &match y {
            Some(y) => format!("1{}", y),
            None => String::from("0"),
        });
    }
    girdi.extend_from_slice(&(j.tiklar.len() as u32).to_le_bytes());
    for t in &j.tiklar {
        ekle(&mut girdi, t);
    }
    // saat betiklere dakikaya yuvarlanmış verilir
    let unix_ms = crate::zaman::simdi_unix() / 60 * 60_000;
    let once = gorev::simdi_ms();
    let v = crate::kullanici::motor_calistir(&girdi, unix_ms)?;
    crate::seri_yazdirln!("[tarayici] betikler {} ms, {} bayt", gorev::simdi_ms() - once, v.len());
    let v = String::from_utf8_lossy(&v);
    let mut r = MotorSonucu { html: String::new(), istekler: Vec::new(), git: None };
    let mut kalan: &str = &v;
    while let Some(s) = kalan.strip_prefix('\u{1}') {
        let (satir, sonrasi) = s.split_once('\n').unwrap_or((s, ""));
        if let Some(u) = satir.strip_prefix("istek ") {
            r.istekler.push(u.to_string());
        } else if let Some(u) = satir.strip_prefix("git ") {
            r.git = Some(u.to_string());
        }
        kalan = sonrasi;
    }
    r.html = kalan.to_string();
    Ok(r)
}

/// Motoru çalıştırır; betiklerin istediği veriyi (aynı siteden, yalnızca GET) alıp yeniden çalıştırır.
async fn betikleri_isle(o: &crate::tor_dizin::Onyukleme, j: &mut JsOturumu) -> Result<MotorSonucu, &'static str> {
    let mut tur = 0;
    loop {
        let r = motoru_calistir(j).await?;
        let yeni: Vec<String> = r.istekler.iter().filter(|u| !j.yanitlar.iter().any(|y| &y.0 == *u)).cloned().collect();
        if yeni.is_empty() || tur == ISTEK_TURU || j.yanitlar.len() >= EN_COK_ISTEK {
            return Ok(r);
        }
        tur += 1;
        {
            let mut t = TARAYICI.lock();
            t.durum = "Sayfanın verileri yükleniyor...".to_string();
            t.surum += 1;
        }
        for u in yeni {
            if j.yanitlar.len() >= EN_COK_ISTEK {
                break;
            }
            let izinli = html::url_ayristir(&u).is_some_and(|(h, _, _)| u.starts_with("https://") && ayni_site(&h, &j.host));
            let mut yanit = None;
            if izinli {
                if let Some(Some(v)) = gorev::zaman_asimi(30_000, tor_https::resim_getir(o, &u, 600 * 1024)).await {
                    crate::seri_yazdirln!("[tarayici] veri {} ({} bayt)", u, v.len());
                    yanit = Some(String::from_utf8_lossy(&v).into_owned());
                }
            } else {
                crate::seri_yazdirln!("[tarayici] veri isteği reddedildi (başka site): {}", u);
            }
            j.yanitlar.push((u, yanit));
        }
    }
}

/// Betiğin istediği yönlendirme: yalnızca https.
fn betik_yonlendirdi(u: String) {
    if u.starts_with("https://") {
        TARAYICI.lock().istek = Some((u, true, None));
    }
}

/// Tıklanan öğe için sayfanın betikleri baştan, tıklamalar tekrarlanarak çalıştırılır.
async fn tikla(no: String) {
    let Some(mut j) = JS_OTURUMU.lock().clone() else { return };
    if TARAYICI.lock().sayfa_no != j.sayfa_no {
        bitir("Bu sekmedeki sayfa değişti: tıklamak için yenileyin.".to_string());
        return;
    }
    let Some(o) = crate::kabuk::tor_onyukleme() else { return };
    let _kilit = ag_kilidi().await;
    j.tiklar.push(no);
    match betikleri_isle(&o, &mut j).await {
        Ok(r) => {
            if let Some(u) = r.git {
                betik_yonlendirdi(u);
                return;
            }
            let mut t = TARAYICI.lock();
            let kaydirma = t.kaydirma;
            goster(&mut t, &r.html, &j.host, &j.yol, &j.stiller);
            t.kaydirma = kaydirma.min(t.satirlar.len().saturating_sub(1));
            t.durum = j.url.clone();
            t.surum += 1;
            j.sayfa_no = t.sayfa_no;
            *JS_OTURUMU.lock() = Some(j);
        }
        Err(e) => bitir(format!("JavaScript: {}.", e)),
    }
}

const EN_COK_STIL: usize = 5;
const STIL_SURESI_MS: u64 = 40_000;

/// Sayfanın dış stil dosyalarını (Tor üzerinden) indirir; alınamayan atlanır.
async fn stilleri_getir(o: &crate::tor_dizin::Onyukleme, metin: &str, taban: (&str, &str)) -> Vec<(String, String)> {
    let mut v = Vec::new();
    let adresler = html::stil_adresleri(metin, taban);
    if adresler.is_empty() {
        return v;
    }
    {
        let mut t = TARAYICI.lock();
        t.durum = "Sayfa stili yükleniyor...".to_string();
        t.surum += 1;
    }
    let basla = gorev::simdi_ms();
    for url in adresler.into_iter().take(EN_COK_STIL) {
        let kalan = STIL_SURESI_MS.saturating_sub(gorev::simdi_ms().saturating_sub(basla));
        if kalan == 0 {
            break;
        }
        match gorev::zaman_asimi(kalan, tor_https::resim_getir(o, &url, 600 * 1024)).await {
            Some(Some(b)) => {
                crate::seri_yazdirln!("[tarayici] stil {} ({} bayt)", url, b.len());
                v.push((url, html::metin_coz(&b, "text/css")));
            }
            _ => crate::seri_yazdirln!("[tarayici] stil alınamadı: {}", url),
        }
    }
    v
}

async fn getir(hedef: String, gecmise: bool, govde: Option<Vec<u8>>) -> Option<Oynatma> {
    if hedef == ORNEK_ADRESI || hedef == ORNEK_AKIS_ADRESI {
        // yerel örnek: ağa çıkılmaz
        let no = akis_sifirla();
        if hedef == ORNEK_ADRESI {
            akis_ekle(no, ORNEK_VIDEO, None);
            akis_bitir(no, None);
        } else {
            gorev::baslat(ornek_akit(no));
        }
        let o = video_sayfasi(no, "Örnek video");
        gecmise_isle(&mut TARAYICI.lock(), hedef, gecmise);
        return Some(o);
    }
    let Some(o) = crate::kabuk::tor_onyukleme() else {
        bitir("Tor'a bağlı değil: önce alttaki Bağlan simgesine tıklayın.".to_string());
        return None;
    };
    let yol_mp4 = hedef.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase().ends_with(".mp4");
    if govde.is_none() && !hedef.starts_with("ara:") && yol_mp4 {
        let no = akis_sifirla();
        gorev::baslat(indir(o.clone(), hedef.clone(), no));
        let oynatma = video_sayfasi(no, &hedef);
        let mut t = TARAYICI.lock();
        t.adres = hedef.clone();
        t.secili = true;
        gecmise_isle(&mut t, hedef, gecmise);
        return Some(oynatma);
    }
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
            return None;
        }
    };
    let ct = y.baslik("content-type").unwrap_or("").to_ascii_lowercase();
    if ct.starts_with("video/") || video::mp4_mu(&y.govde) {
        // uzantısız video adresi: sayfa sınırı (2 MB) içinde indiyse oynatılır
        let no = akis_sifirla();
        akis_ekle(no, &y.govde, None);
        akis_bitir(no, None);
        let oynatma = video_sayfasi(no, &son_url);
        let mut t = TARAYICI.lock();
        t.adres = son_url.clone();
        t.secili = true;
        gecmise_isle(&mut t, son_url, gecmise);
        return Some(oynatma);
    }
    let metin = html::metin_coz(&y.govde, &ct);
    let html_mi = ct.contains("html") || (ct.is_empty() && metin.trim_start().starts_with('<'));
    if !(html_mi || ct.starts_with("text/") || ct.contains("json") || ct.contains("xml") || ct.is_empty()) {
        bitir(format!("Bu içerik türü gösterilemez: {} ({} bayt)", ct, y.govde.len()));
        return None;
    }
    let (host, _, yol) = html::url_ayristir(&son_url).unwrap_or((String::new(), 443, String::from("/")));
    let kod = y.durum_kodu();
    let stiller = if html_mi && !host.is_empty() { stilleri_getir(&o, &metin, (&host, &yol)).await } else { Vec::new() };
    let mut metin = metin;
    let mut js_notu = String::new();
    let mut oturum: Option<JsOturumu> = None;
    let mut yonlendir: Option<String> = None;
    if html_mi && !host.is_empty() && TARAYICI.lock().js_acik {
        let kodlar = betikleri_topla(&o, &metin, (&host, &yol)).await;
        if !kodlar.is_empty() {
            let mut j = JsOturumu {
                sayfa_no: 0,
                metin: metin.clone(),
                url: son_url.clone(),
                host: host.clone(),
                yol: yol.clone(),
                kodlar,
                stiller: stiller.clone(),
                yanitlar: Vec::new(),
                tiklar: Vec::new(),
            };
            match betikleri_isle(&o, &mut j).await {
                Ok(r) => {
                    metin = r.html;
                    yonlendir = r.git;
                    oturum = Some(j);
                }
                Err(e) => {
                    crate::seri_yazdirln!("[tarayici] betik hatası: {}", e);
                    js_notu = format!("JavaScript: {}. ", e);
                }
            }
        }
    }
    let mut t = TARAYICI.lock();
    if html_mi {
        goster(&mut t, &metin, &host, &yol, &stiller);
        if let Some(mut j) = oturum {
            j.sayfa_no = t.sayfa_no;
            *JS_OTURUMU.lock() = Some(j);
        }
    } else {
        // düz metin: etiket yorumlanmaz, yalnızca satırlara bölünür
        let g = t.sutun.max(10);
        let mut v = Vec::new();
        for l in metin.lines() {
            let harfler: Vec<char> = l.trim_end_matches('\r').chars().filter(|c| html::isaret_coz(*c).is_none()).collect();
            if harfler.is_empty() {
                v.push(bos_satir());
            }
            for p in harfler.chunks(g) {
                v.push(Satir { metin: p.iter().collect(), ..bos_satir() });
            }
        }
        t.satirlar = v;
        t.baglantilar = Vec::new();
        t.formlar = Vec::new();
        t.kontroller = Vec::new();
        t.resimler = Vec::new();
        t.sayfa_no = yeni_sayfa_no();
        t.zemin = ZEMIN;
        t.yazi_rengi = YAZI;
        t.video = None;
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
    if let Some(u) = yonlendir.filter(|u| u.starts_with("https://") && *u != son_url) {
        t.istek = Some((u, true, None));
    }
    t.durum = format!("{}{}{}  ({}.{} sn)", js_notu, kod_notu, son_url, sure / 1000, sure % 1000 / 100);
    t.yukleniyor = false;
    t.surum += 1;
    None
}
