//! HTML -> düz metin (terminal sayfa görüntüleyici için), numaralı bağlantılar, URL çözümleme.
//! BİLİNÇLİ SINIRLAR: CSS, JavaScript, formlar, çerçeveler, tablo düzeni yok; yalnızca okunabilir metin ve bağlantılar.
//! Script/style içeriği atılır, görseller alt metniyle gösterilir. Bu, tarayıcı değil, güvenli bir metin görüntüleyicidir:
//! sayfadan kod çalıştırılmaz, alt kaynak (görsel/CSS/JS) yüklenmez (parmak izi ve sızıntı yüzeyini küçük tutar).
use crate::css::{renk_coz, OgeKimlik, Stil};
use alloc::string::String;
use alloc::vec::Vec;

/// Bir HTML formu. `alanlar`: (ad, varsayılan değer, kullanıcı doldurur mu). Gizli alanlar varsayılanla gönderilir.
pub struct Form {
    pub action: String,
    pub metot: String,
    pub alanlar: Vec<(String, String, bool)>,
}

pub struct Sayfa {
    pub baslik: String,
    pub satirlar: Vec<String>,
    pub baglantilar: Vec<String>,
    pub formlar: Vec<Form>,
    /// Yalnızca işaretli kipte: pencerede doldurulabilen kutular ve düğmeler.
    pub kontroller: Vec<Kontrol>,
    /// Yalnızca tarayıcıda resimler açıkken.
    pub resimler: Vec<ResimBilgi>,
    /// Sayfanın kendi zemin ve yazı rengi (yalnızca `body`/`html` kuralından).
    pub zemin: Option<u32>,
    pub yazi: Option<u32>,
    /// Satır içi renk işaretlerinin başvurduğu renkler.
    pub renkler: Vec<u32>,
}

pub struct ResimBilgi {
    pub url: String,
    pub alt: String,
    /// Resim bir bağlantının içindeyse o bağlantının sırası.
    pub bag: Option<usize>,
}

const RESIM_BAS: u32 = 0x10_0000;
pub const EN_COK_RESIM: usize = 8;

pub struct Kontrol {
    pub form: usize,
    /// Kutu ise formun `alanlar` sırası; `None` gönder düğmesi.
    pub alan: Option<usize>,
    pub gizli: bool,
}

fn varlik_coz(ad: &str) -> Option<char> {
    match ad {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        "copy" => Some('©'),
        "reg" => Some('®'),
        "hellip" => Some('.'),
        "mdash" | "ndash" => Some('-'),
        "lsquo" | "rsquo" => Some('\''),
        "ldquo" | "rdquo" => Some('"'),
        "laquo" => Some('«'),
        "raquo" => Some('»'),
        "bull" | "middot" => Some('*'),
        "rarr" => Some('→'),
        "larr" => Some('←'),
        "uarr" => Some('↑'),
        "darr" => Some('↓'),
        "times" => Some('×'),
        "deg" => Some('°'),
        "euro" => Some('€'),
        "pound" => Some('£'),
        "trade" => Some('™'),
        _ => {
            let sayi = ad.strip_prefix('#')?;
            let kod = if let Some(h) = sayi.strip_prefix('x').or_else(|| sayi.strip_prefix('X')) {
                u32::from_str_radix(h, 16).ok()?
            } else {
                sayi.parse().ok()?
            };
            char::from_u32(kod)
        }
    }
}

/// Değersiz de olabilen öznitelik var mı (`hidden`, `open`).
fn oznitelik_var(t: &str, ad: &str) -> bool {
    let mut tirnak = None;
    let mut sozcuk = String::new();
    let mut ilk = true;
    for c in t.chars().chain(core::iter::once(' ')) {
        match tirnak {
            Some(q) => {
                if c == q {
                    tirnak = None;
                }
            }
            None if c == '"' || c == '\'' => tirnak = Some(c),
            None if c.is_whitespace() || c == '=' || c == '/' => {
                if !sozcuk.is_empty() {
                    if !core::mem::take(&mut ilk) && sozcuk.eq_ignore_ascii_case(ad) {
                        return true;
                    }
                    sozcuk.clear();
                }
            }
            None => sozcuk.push(c),
        }
    }
    false
}

/// `&amp;` gibi varlıkları çözer.
pub fn varliklari_coz(s: &str) -> String {
    let mut cikti = String::with_capacity(s.len());
    let mut kalan = s;
    while let Some(i) = kalan.find('&') {
        cikti.push_str(&kalan[..i]);
        let sonra = &kalan[i + 1..];
        match sonra.find(';') {
            Some(j) if j <= 10 && varlik_coz(&sonra[..j]).is_some() => {
                cikti.push(varlik_coz(&sonra[..j]).unwrap());
                kalan = &sonra[j + 1..];
            }
            _ => {
                cikti.push('&');
                kalan = sonra;
            }
        }
    }
    cikti.push_str(kalan);
    cikti
}

fn etiket_adi(t: &str) -> (String, bool) {
    let t = t.trim_start();
    let kapanis = t.starts_with('/');
    let t = t.trim_start_matches('/');
    let ad: String = t.chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
    (ad, kapanis)
}

fn oznitelik(t: &str, ad: &str) -> Option<String> {
    let kucuk = t.to_ascii_lowercase();
    let mut ara = 0;
    while let Some(i) = kucuk[ara..].find(ad) {
        let bas = ara + i;
        let onceki_ok = bas == 0 || !kucuk.as_bytes()[bas - 1].is_ascii_alphanumeric();
        let sonra = t[bas + ad.len()..].trim_start();
        if onceki_ok && sonra.starts_with('=') {
            let deger = sonra[1..].trim_start();
            let (d, _) = match deger.chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let ic = &deger[1..];
                    let son = ic.find(q).unwrap_or(ic.len());
                    (ic[..son].to_string_(), ())
                }
                _ => (deger.split(|c: char| c.is_whitespace() || c == '>').next().unwrap_or("").to_string_(), ()),
            };
            return Some(varliklari_coz(&d));
        }
        ara = bas + ad.len();
    }
    None
}

trait ToStr {
    fn to_string_(&self) -> String;
}
impl ToStr for str {
    fn to_string_(&self) -> String {
        String::from(self)
    }
}

const BLOK: &[&str] = &[
    "p", "div", "br", "h1", "h2", "h3", "h4", "h5", "h6", "li", "ul", "ol", "tr", "table", "section", "article", "header",
    "footer", "nav", "blockquote", "hr", "form", "pre", "main", "aside", "dl", "dt", "dd", "figure", "figcaption",
];

/// HTML'i metne çevirir. `genislik`: satır kaydırma sütunu.
pub fn metne_cevir(html: &str, genislik: usize, taban: Option<(&str, &str)>) -> Sayfa {
    cevir(html, genislik, taban, false, false, &[])
}

/// Tarayıcı penceresi için: "[n]" yerine bağlantının başına ve sonuna görünmez işaret karakteri koyar.
pub fn metne_cevir_isaretli(html: &str, genislik: usize, taban: Option<(&str, &str)>, resimli: bool, dis: &[(String, String)]) -> Sayfa {
    cevir(html, genislik, taban, true, resimli, dis)
}

const ISARET_SON: char = '\u{E001}';
const BASLIK_BAS: char = '\u{E002}';
const BASLIK_SON: char = '\u{E003}';
const ORTA_BAS: char = '\u{E004}';
const ORTA_SON: char = '\u{E005}';
const KALIN_BAS: char = '\u{E006}';
const KALIN_SON: char = '\u{E007}';
const ISARET_BAS: u32 = 0xF0000;
/// İşaret kodları: < KUTU bağlantı, KUTU.. metin kutusu, DUGME.. gönder düğmesi.
pub const KOD_KUTU: usize = 0x8000;
pub const KOD_DUGME: usize = 0xC000;
const KUTU_GENISLIGI: usize = 30;

pub enum Isaret {
    Bas(usize),
    Son,
    BaslikBas,
    BaslikSon,
    OrtaBas,
    OrtaSon,
    KalinBas,
    KalinSon,
    Resim(usize),
    /// Bundan sonraki yazının rengi (`renkler` sırası); `None` sayfanın rengi.
    Renk(Option<usize>),
    /// Bundan sonraki blok zemini.
    Zemin(Option<usize>),
}

const RENK_YOK: char = '\u{E0FE}';
const ZEMIN_YOK: char = '\u{E0FF}';
const RENK_BAS: u32 = 0xE100;
const ZEMIN_BAS: u32 = 0xE200;

/// İşaret karakteri mi? Sıradan karakterlerde `None`.
pub fn isaret_coz(c: char) -> Option<Isaret> {
    match c {
        ISARET_SON => Some(Isaret::Son),
        BASLIK_BAS => Some(Isaret::BaslikBas),
        BASLIK_SON => Some(Isaret::BaslikSon),
        ORTA_BAS => Some(Isaret::OrtaBas),
        ORTA_SON => Some(Isaret::OrtaSon),
        KALIN_BAS => Some(Isaret::KalinBas),
        KALIN_SON => Some(Isaret::KalinSon),
        RENK_YOK => Some(Isaret::Renk(None)),
        ZEMIN_YOK => Some(Isaret::Zemin(None)),
        _ => {
            let v = c as u32;
            if (RENK_BAS..RENK_BAS + 256).contains(&v) {
                return Some(Isaret::Renk(Some((v - RENK_BAS) as usize)));
            }
            if (ZEMIN_BAS..ZEMIN_BAS + 256).contains(&v) {
                return Some(Isaret::Zemin(Some((v - ZEMIN_BAS) as usize)));
            }
            if (RESIM_BAS..RESIM_BAS + EN_COK_RESIM as u32).contains(&v) {
                return Some(Isaret::Resim((v - RESIM_BAS) as usize));
            }
            (ISARET_BAS..=ISARET_BAS + 0xFFFD).contains(&v).then(|| Isaret::Bas((v - ISARET_BAS) as usize))
        }
    }
}

fn isaret_bas(cikti: &mut String, kod: usize) {
    if let Some(c) = char::from_u32(ISARET_BAS + kod.min(0xFFFD) as u32) {
        cikti.push(c);
    }
}

/// Yerleşim satırları: `IZGARA_BAS`, her hücre için `HUCRE` + genişlik karakteri, `IZGARA_SON`.
pub const IZGARA_BAS: char = '\u{E300}';
pub const HUCRE: char = '\u{E301}';
pub const IZGARA_SON: char = '\u{E302}';
pub const SUTUN_ARASI: usize = 2;

fn yerlesim_isareti(c: char) -> bool {
    matches!(c, IZGARA_BAS | HUCRE | IZGARA_SON)
}

fn yerlesim_satiri(cikti: &mut String, c: char, ek: Option<u8>) {
    if !cikti.ends_with('\n') && !cikti.is_empty() {
        cikti.push('\n');
    }
    cikti.push(c);
    if let Some(k) = ek {
        cikti.push((b'0' + k.min(9)) as char);
    }
    cikti.push('\n');
}

enum Parca<'a> {
    Satir(&'a str),
    /// (CSS sütun sayısı ya da 0, hücreler)
    Izgara(u8, Vec<Vec<Parca<'a>>>),
}

fn agac<'a>(satirlar: &mut core::iter::Peekable<core::str::Split<'a, char>>, derinlik: usize) -> Vec<Vec<Parca<'a>>> {
    let mut hucreler: Vec<Vec<Parca<'a>>> = alloc::vec![Vec::new()];
    while let Some(s) = satirlar.next() {
        match s.chars().next() {
            Some(IZGARA_BAS) => {
                if derinlik < 6 {
                    let k = s.chars().nth(1).and_then(|c| c.to_digit(10)).unwrap_or(0) as u8;
                    let alt = agac(satirlar, derinlik + 1);
                    hucreler.last_mut().unwrap().push(Parca::Izgara(k, alt));
                }
            }
            Some(HUCRE) => hucreler.push(Vec::new()),
            Some(IZGARA_SON) if derinlik > 0 => break,
            Some(IZGARA_SON) => {}
            _ => hucreler.last_mut().unwrap().push(Parca::Satir(s)),
        }
    }
    hucreler
}

fn bos_mu(h: &[Parca]) -> bool {
    h.iter().all(|p| match p {
        Parca::Satir(s) => genislik_say(s.trim()) == 0 && !s.chars().any(|c| matches!(isaret_coz(c), Some(Isaret::Resim(_)))),
        Parca::Izgara(_, a) => a.iter().all(|h| bos_mu(h)),
    })
}

/// Sarılmadan en geniş satır.
fn dogal(h: &[Parca]) -> usize {
    h.iter()
        .map(|p| match p {
            Parca::Satir(s) => genislik_say(s.trim_end()),
            Parca::Izgara(_, a) => a.iter().filter(|h| !bos_mu(h)).map(|h| dogal(h) + SUTUN_ARASI).sum::<usize>().saturating_sub(SUTUN_ARASI),
        })
        .max()
        .unwrap_or(0)
}

struct Sarici {
    satirlar: Vec<String>,
    buyuk: bool,
}

impl Sarici {
    fn yaz(&mut self, p: &[Parca], g: usize) {
        for p in p {
            match p {
                Parca::Satir(mantiksal) => self.satir(mantiksal, g),
                Parca::Izgara(k, hucreler) => self.izgara(*k, hucreler, g),
            }
        }
    }

    fn satir(&mut self, mantiksal: &str, g: usize) {
        let m = mantiksal.trim_end();
        if m.trim().is_empty() {
            if self.satirlar.last().is_some_and(|s| !s.is_empty()) {
                self.satirlar.push(String::new());
            }
            return;
        }
        // büyük başlık iki kat geniş çizilir: yarı sütunda sarılır
        let basliklik = self.buyuk || m.contains(BASLIK_BAS);
        if let Some(c) = m.chars().rev().find(|&c| c == BASLIK_BAS || c == BASLIK_SON) {
            self.buyuk = c == BASLIK_BAS;
        }
        sar(m, if basliklik { (g / 2).max(10) } else { g.max(8) }, &mut self.satirlar);
    }

    fn izgara(&mut self, k: u8, hucreler: &[Vec<Parca>], g: usize) {
        let dolu: Vec<&Vec<Parca>> = hucreler.iter().filter(|h| !bos_mu(h)).collect();
        let n = dolu.len();
        let ara = SUTUN_ARASI;
        let dogallar: Vec<usize> = dolu.iter().map(|h| dogal(h).max(1)).collect();
        // her satır: (hücre sırası, genişlik)
        let mut duzen: Vec<Vec<(usize, usize)>> = Vec::new();
        if n >= 2 && k == 0 {
            if dogallar.iter().sum::<usize>() + ara * (n - 1) <= g {
                duzen.push((0..n).map(|i| (i, dogallar[i])).collect());
            } else if n <= 5 {
                // kısa hücreler doğal genişliğinde kalır, artan uzunlara bölünür
                let mut sira: Vec<usize> = (0..n).collect();
                sira.sort_by_key(|&i| dogallar[i]);
                let mut kalan = g.saturating_sub(ara * (n - 1));
                let mut gen = alloc::vec![0usize; n];
                for (s, &i) in sira.iter().enumerate() {
                    gen[i] = dogallar[i].min(kalan / (n - s));
                    kalan -= gen[i];
                }
                if (0..n).all(|i| gen[i] >= dogallar[i].min(20)) {
                    duzen.push((0..n).map(|i| (i, gen[i])).collect());
                }
            }
        }
        if duzen.is_empty() && n >= 2 {
            let istenen = if k == 0 { 3 } else { k as usize };
            let s = istenen.min((g + ara) / (24 + ara)).min(n);
            if s >= 2 {
                let w = (g - ara * (s - 1)) / s;
                duzen = (0..n).collect::<Vec<_>>().chunks(s).map(|c| c.iter().map(|&i| (i, w)).collect()).collect();
            }
        }
        if duzen.is_empty() {
            for h in dolu {
                if self.satirlar.last().is_some_and(|s| !s.is_empty()) && h.len() > 1 {
                    self.satirlar.push(String::new());
                }
                self.yaz(h, g);
            }
            return;
        }
        for (r, sira) in duzen.iter().enumerate() {
            if r > 0 {
                self.satirlar.push(String::new());
            }
            self.satirlar.push(String::from(IZGARA_BAS));
            for &(i, w) in sira {
                let mut h = String::from(HUCRE);
                h.push(char::from_u32(w as u32 + 32).unwrap_or(' '));
                self.satirlar.push(h);
                let eski = core::mem::take(&mut self.buyuk);
                self.yaz(dolu[i], w);
                self.buyuk = eski;
            }
            self.satirlar.push(String::from(IZGARA_SON));
        }
    }
}

struct Oge {
    duzen: bool,
    /// Betiğin tıklanabilir dediği öğe.
    tik: bool,
    k: OgeKimlik,
    gizli: bool,
    renk: Option<usize>,
    zemin: Option<usize>,
}

/// İçeriği ve kapanışı olmayan öğeler.
const BOS_OGE: [&str; 14] = ["br", "img", "input", "meta", "link", "hr", "source", "area", "base", "col", "embed", "wbr", "track", "param"];

/// Etiketin bittiği `>` konumu (tırnak içindekiler sayılmaz).
fn etiket_sonu(b: &[u8], bas: usize) -> usize {
    let mut j = bas;
    let mut tirnak: Option<u8> = None;
    while j < b.len() {
        match (tirnak, b[j]) {
            (None, b'>') => break,
            (None, q @ (b'"' | b'\'')) => tirnak = Some(q),
            (Some(q), c) if c == q => tirnak = None,
            _ => {}
        }
        j += 1;
    }
    j
}

/// Sayfanın klasik betikleri, belge sırasıyla: `Ok(adres)` dış dosya, `Err(kod)` sayfa içi.
/// Süzgeç js/dom.js `__kur` ile aynı olmalı.
pub fn betikler<'a>(html: &'a str, taban: Option<(&str, &str)>) -> Vec<Result<String, &'a str>> {
    let mut v = Vec::new();
    let b = html.as_bytes();
    let mut i = 0;
    while let Some(k) = html[i..].find('<') {
        i += k;
        if html[i..].starts_with("<!--") {
            i = html[i..].find("-->").map(|j| i + j + 3).unwrap_or(b.len());
            continue;
        }
        let j = etiket_sonu(b, i + 1);
        let etiket = &html[i + 1..j.min(b.len())];
        i = (j + 1).min(b.len());
        let (ad, kapanis) = etiket_adi(etiket);
        if kapanis || !matches!(ad.as_str(), "script" | "style") {
            continue;
        }
        let son = bul_kapanis(&b[i..], &ad).map(|k| i + k).unwrap_or(b.len());
        let tur = oznitelik(etiket, "type").unwrap_or_default().to_ascii_lowercase();
        if ad == "script" && matches!(tur.as_str(), "" | "text/javascript" | "application/javascript") {
            v.push(match oznitelik(etiket, "src").filter(|s| !s.trim().is_empty()) {
                Some(src) => Ok(taban.and_then(|(host, yol)| url_coz(host, yol, &varliklari_coz(src.trim()))).unwrap_or_default()),
                None => Err(&html[i..son]),
            });
        }
        i = son;
    }
    v
}

/// Belgedeki stil kaynakları, sırayla: `Ok(adres)` dış dosya, `Err(metin)` `<style>` içeriği.
fn stiller<'a>(html: &'a str, taban: Option<(&str, &str)>) -> Vec<Result<String, &'a str>> {
    let mut v = Vec::new();
    let b = html.as_bytes();
    let mut i = 0;
    while let Some(k) = html[i..].find('<') {
        i += k;
        if html[i..].starts_with("<!--") {
            i = html[i..].find("-->").map(|j| i + j + 3).unwrap_or(b.len());
            continue;
        }
        let j = etiket_sonu(b, i + 1);
        let etiket = &html[i + 1..j.min(b.len())];
        i = (j + 1).min(b.len());
        let (ad, kapanis) = etiket_adi(etiket);
        if kapanis {
            continue;
        }
        let yazdirma = || oznitelik(etiket, "media").is_some_and(|m| m.trim().eq_ignore_ascii_case("print"));
        match ad.as_str() {
            "script" | "style" => {
                let son = bul_kapanis(&b[i..], &ad).map(|k| i + k).unwrap_or(b.len());
                if ad == "style" && !yazdirma() {
                    v.push(Err(&html[i..son]));
                }
                i = son;
            }
            "link" => {
                let rel = oznitelik(etiket, "rel").unwrap_or_default().to_ascii_lowercase();
                if rel.split_whitespace().any(|r| r == "stylesheet") && !rel.contains("alternate") && !yazdirma() {
                    let href = oznitelik(etiket, "href").unwrap_or_default();
                    if let Some(u) = taban.and_then(|(host, yol)| url_coz(host, yol, &varliklari_coz(href.trim()))) {
                        v.push(Ok(u));
                    }
                }
            }
            _ => {}
        }
    }
    v
}

/// `</ad` konumu (büyük/küçük harf fark etmez).
fn bul_kapanis(b: &[u8], ad: &str) -> Option<usize> {
    let a = ad.as_bytes();
    (0..b.len().saturating_sub(a.len() + 1)).find(|&i| b[i] == b'<' && b[i + 1] == b'/' && b[i + 2..i + 2 + a.len()].eq_ignore_ascii_case(a))
}

/// Sayfanın istediği dış stil dosyalarının adresleri.
pub fn stil_adresleri(html: &str, taban: (&str, &str)) -> Vec<String> {
    stiller(html, Some(taban)).into_iter().filter_map(Result::ok).collect()
}

fn palet_sirasi(renkler: &mut Vec<u32>, renk: u32) -> Option<usize> {
    if let Some(i) = renkler.iter().position(|&r| r == renk) {
        return Some(i);
    }
    if renkler.len() >= 256 {
        return None;
    }
    renkler.push(renk);
    Some(renkler.len() - 1)
}

fn cevir(html: &str, genislik: usize, taban: Option<(&str, &str)>, isaretli: bool, resimli: bool, dis: &[(String, String)]) -> Sayfa {
    let mut stil = Stil::default();
    if isaretli {
        for k in stiller(html, taban) {
            match k {
                Ok(u) => {
                    if let Some(d) = dis.iter().find(|d| d.0 == u) {
                        stil.ekle(&d.1);
                    }
                }
                Err(m) => stil.ekle(m),
            }
        }
    }
    let mut yigin: Vec<Oge> = Vec::new();
    let mut tik_acik = false;
    let mut renkler: Vec<u32> = Vec::new();
    let (mut son_renk, mut son_zemin): (Option<usize>, Option<usize>) = (None, None);
    let mut cikti = String::new();
    let mut baslik = String::new();
    let mut baglantilar: Vec<String> = Vec::new();
    let mut atla: Option<String> = None; // script/style/noscript içindeyken kapanış etiketi
    let mut baslikta = false;
    let mut preda = false;
    let mut aktif_baglanti: Option<usize> = None;
    let mut bosluk_bekliyor = false;
    let mut a_kapandi = false; // son metinden sonra bir bağlantı kapandı
    let mut formlar: Vec<Form> = Vec::new();
    let mut kontroller: Vec<Kontrol> = Vec::new();
    let mut dugme_acik = false;
    let mut resimler: Vec<ResimBilgi> = Vec::new();
    let mut aktif_form: Option<Form> = None;
    // ortalanmış öğeler: (etiket, aynı adlı iç içe sayısı)
    let mut orta: Vec<(String, u32)> = Vec::new();
    let (mut zemin, mut yazi) = (None, None);
    // tablo içi, dışarıdaki ortalamayı devralmaz (<center><table> yalnızca tablonun yerini ortalar)
    let mut tablo_disi: Vec<Vec<(String, u32)>> = Vec::new();
    let b = html.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<' {
            // yorum
            if html[i..].starts_with("<!--") {
                i = html[i..].find("-->").map(|j| i + j + 3).unwrap_or(b.len());
                continue;
            }
            // etiket sonu (tırnaklara dikkat)
            let mut j = i + 1;
            let mut tirnak: Option<u8> = None;
            while j < b.len() {
                match (tirnak, b[j]) {
                    (None, b'>') => break,
                    (None, q @ (b'"' | b'\'')) => tirnak = Some(q),
                    (Some(q), c) if c == q => tirnak = None,
                    _ => {}
                }
                j += 1;
            }
            let etiket = &html[i + 1..j.min(b.len())];
            i = (j + 1).min(b.len());
            let (ad, kapanis) = etiket_adi(etiket);
            if let Some(a) = &atla {
                if kapanis && &ad == a {
                    atla = None;
                }
                continue;
            }
            // öğe yığını: stil hesabı ve gizli alt ağaçlar
            let mut css_orta = false;
            if isaretli && !ad.is_empty() && !ad.starts_with('!') {
                if kapanis {
                    if let Some(p) = yigin.iter().rposition(|o| o.k.ad == ad) {
                        let gizliydi = yigin[p].gizli;
                        for o in yigin.drain(p..).rev() {
                            if o.tik && core::mem::take(&mut tik_acik) {
                                if aktif_baglanti.take().is_some() {
                                    cikti.push(ISARET_SON);
                                }
                            }
                            if o.duzen {
                                yerlesim_satiri(&mut cikti, IZGARA_SON, None);
                                (son_renk, son_zemin, bosluk_bekliyor) = (None, None, false);
                            }
                        }
                        if gizliydi {
                            if ad == "form" {
                                formlar.extend(aktif_form.take());
                            }
                            continue;
                        }
                    }
                } else {
                    let ust_p = yigin.last().is_some_and(|o| o.k.ad == "p") && BLOK.contains(&ad.as_str()) && ad != "br";
                    let ayni = matches!(ad.as_str(), "li" | "tr" | "td" | "th" | "option" | "dt" | "dd") && yigin.last().is_some_and(|o| o.k.ad == ad);
                    if ust_p || ayni {
                        yigin.pop();
                    }
                    let kimlik = OgeKimlik {
                        ad: ad.clone(),
                        id: oznitelik(etiket, "id").unwrap_or_default(),
                        siniflar: oznitelik(etiket, "class").unwrap_or_default().split_whitespace().map(String::from).collect(),
                    };
                    let satir_ici = oznitelik(etiket, "style").unwrap_or_default();
                    let h = {
                        let ust: Vec<&OgeKimlik> = yigin.iter().map(|o| &o.k).collect();
                        stil.hesapla(&ust, &kimlik, &satir_ici)
                    };
                    let gizli = yigin.last().is_some_and(|o| o.gizli)
                        || h.gizli
                        || oznitelik_var(etiket, "hidden")
                        || (ad == "dialog" && !oznitelik_var(etiket, "open"));
                    css_orta = h.orta == Some(true);
                    let kok = ad == "html" || ad == "body";
                    if kok {
                        zemin = h.zemin.or(zemin);
                        yazi = h.renk.or(yazi);
                    }
                    let ust_renk = yigin.last().and_then(|o| o.renk);
                    let ust_zemin = yigin.last().and_then(|o| o.zemin);
                    // bağlantı rengi devralınmaz: yalnızca açıkça verilmişse
                    let renk = match h.renk.filter(|_| !kok) {
                        Some(r) => palet_sirasi(&mut renkler, r),
                        None if ad == "a" => None,
                        None => ust_renk,
                    };
                    let z = match h.zemin.filter(|_| !kok && BLOK.contains(&ad.as_str())) {
                        Some(r) => palet_sirasi(&mut renkler, r),
                        None => ust_zemin,
                    };
                    if !gizli && yigin.last().is_some_and(|o| o.duzen) && !matches!(ad.as_str(), "script" | "style" | "br" | "template") {
                        yerlesim_satiri(&mut cikti, HUCRE, None);
                        (son_renk, son_zemin, bosluk_bekliyor) = (None, None, false);
                    }
                    let acilir = !BOS_OGE.contains(&ad.as_str()) && !etiket.ends_with('/') && yigin.len() < 256;
                    // yan yana dizilim: CSS flex/grid ya da tablo satırı (resimler açıkken yok)
                    let k = if ad == "tr" { Some(0) } else { h.duzen.filter(|_| !kok) }.filter(|_| acilir && !gizli && !resimli);
                    if let Some(k) = k {
                        yerlesim_satiri(&mut cikti, IZGARA_BAS, Some(k));
                        (son_renk, son_zemin, bosluk_bekliyor) = (None, None, false);
                    }
                    let tik_no = oznitelik(etiket, "data-konsey-tik").filter(|_| !gizli && !tik_acik && aktif_baglanti.is_none());
                    let tik = tik_no.is_some() && acilir;
                    if let Some(n) = tik_no {
                        if bosluk_bekliyor && !cikti.ends_with('\n') && !cikti.is_empty() && !cikti.ends_with(' ') {
                            cikti.push(' ');
                            bosluk_bekliyor = false;
                        }
                        isaret_bas(&mut cikti, baglantilar.len().min(KOD_KUTU - 1));
                        baglantilar.push(alloc::format!("js-tik:{}", n));
                        if tik {
                            aktif_baglanti = Some(baglantilar.len() - 1);
                            tik_acik = true;
                        } else {
                            // <input type=button> gibi içi boş öğe: etiketi değeri
                            let d = oznitelik(etiket, "value").unwrap_or_else(|| String::from("Düğme"));
                            cikti.push_str(&d);
                            cikti.push(ISARET_SON);
                        }
                    }
                    if acilir {
                        yigin.push(Oge { duzen: k.is_some(), tik, k: kimlik, gizli, renk, zemin: z });
                    }
                    if gizli && !matches!(ad.as_str(), "script" | "style" | "noscript" | "template" | "select" | "title") {
                        // gizli de olsa form alanları gönderime katılır
                        if ad == "form" {
                            formlar.extend(aktif_form.take());
                        }
                        if ad == "input" {
                            if let (Some(f), Some(n)) = (aktif_form.as_mut(), oznitelik(etiket, "name")) {
                                let tur = oznitelik(etiket, "type").unwrap_or_default().to_ascii_lowercase();
                                if !matches!(tur.as_str(), "submit" | "button" | "image" | "reset" | "checkbox" | "radio" | "file") {
                                    f.alanlar.push((n, oznitelik(etiket, "value").unwrap_or_default(), false));
                                }
                            }
                        }
                        if ad != "form" {
                            continue;
                        }
                    }
                }
            }
            if isaretli && kapanis {
                if let Some(son) = orta.last_mut().filter(|o| o.0 == ad) {
                    son.1 -= 1;
                    if son.1 == 0 {
                        orta.pop();
                        if orta.is_empty() {
                            cikti.push(ORTA_SON);
                            cikti.push('\n');
                        }
                    }
                }
            } else if isaretli && (ad == "center" || BLOK.contains(&ad.as_str())) && !matches!(ad.as_str(), "br" | "hr") {
                let ortali = ad == "center"
                    || css_orta
                    || oznitelik(etiket, "align").is_some_and(|a| a.eq_ignore_ascii_case("center"))
                    || oznitelik(etiket, "style").is_some_and(|s| s.to_ascii_lowercase().replace(' ', "").contains("text-align:center"));
                match orta.last_mut().filter(|o| o.0 == ad) {
                    Some(son) => son.1 += 1,
                    None if ortali => {
                        if !cikti.ends_with('\n') && !cikti.is_empty() {
                            cikti.push('\n');
                        }
                        if orta.is_empty() {
                            cikti.push(ORTA_BAS);
                        }
                        orta.push((ad.clone(), 1));
                    }
                    None => {}
                }
            }
            if isaretli && ad == "table" {
                if !kapanis {
                    if !orta.is_empty() {
                        cikti.push(ORTA_SON);
                        cikti.push('\n');
                    }
                    tablo_disi.push(core::mem::take(&mut orta));
                } else if let Some(onceki) = tablo_disi.pop() {
                    if !orta.is_empty() {
                        cikti.push(ORTA_SON);
                    }
                    orta = onceki;
                    if !orta.is_empty() {
                        cikti.push('\n');
                        cikti.push(ORTA_BAS);
                    }
                }
            }
            if isaretli && ad == "body" && !kapanis {
                zemin = zemin.or_else(|| oznitelik(etiket, "bgcolor").and_then(|v| renk_coz(&v)));
                yazi = yazi.or_else(|| oznitelik(etiket, "text").and_then(|v| renk_coz(&v)));
            }
            match ad.as_str() {
                "script" | "style" | "noscript" | "template" | "select" if !kapanis => {
                    atla = Some(ad);
                    continue;
                }
                "title" => baslikta = !kapanis,
                "pre" => {
                    preda = !kapanis;
                    cikti.push('\n');
                }
                "a" => {
                    // yan yana bağlantılar (menüler, sayfa içi olanlar da) birbirine yapışmasın
                    if !kapanis && core::mem::take(&mut a_kapandi) {
                        bosluk_bekliyor = true;
                    }
                    if kapanis {
                        a_kapandi = true;
                        if let Some(n) = aktif_baglanti.take() {
                            if isaretli {
                                cikti.push(ISARET_SON);
                            } else {
                                cikti.push_str(&alloc::format!("[{}]", n + 1));
                            }
                        }
                    } else if let Some(h) = oznitelik(etiket, "href") {
                        let h = h.trim();
                        let gecerli = !h.is_empty()
                            && !h.starts_with('#')
                            && !h.to_ascii_lowercase().starts_with("javascript:")
                            && !h.to_ascii_lowercase().starts_with("mailto:")
                            && !h.to_ascii_lowercase().starts_with("tel:");
                        if gecerli {
                            let tam = match taban {
                                Some((host, yol)) => url_coz(host, yol, h),
                                None => Some(String::from(h)),
                            };
                            if let Some(t) = tam {
                                if isaretli {
                                    if aktif_baglanti.is_some() {
                                        cikti.push(ISARET_SON);
                                    }
                                    if bosluk_bekliyor && !cikti.ends_with('\n') && !cikti.is_empty() && !cikti.ends_with(' ') {
                                        cikti.push(' ');
                                        bosluk_bekliyor = false;
                                    }
                                    isaret_bas(&mut cikti, baglantilar.len().min(KOD_KUTU - 1));
                                }
                                baglantilar.push(t);
                                aktif_baglanti = Some(baglantilar.len() - 1);
                            }
                        }
                    }
                }
                // <video src=…> ya da <source src=…>: MP4 ise tıklanabilir "Video" bağlantısı olur
                "video" | "source" if !kapanis && isaretli && aktif_baglanti.is_none() => {
                    let kaynak = oznitelik(etiket, "src").unwrap_or_default();
                    let kaynak = kaynak.trim();
                    let mp4 = kaynak.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase().ends_with(".mp4")
                        || oznitelik(etiket, "type").map_or(false, |t| t.trim().eq_ignore_ascii_case("video/mp4"));
                    let tam = if mp4 && !kaynak.is_empty() { taban.and_then(|(host, yol)| url_coz(host, yol, kaynak)) } else { None };
                    if let Some(url) = tam {
                        if !baglantilar.contains(&url) {
                            if !cikti.ends_with('\n') {
                                cikti.push('\n');
                            }
                            isaret_bas(&mut cikti, baglantilar.len().min(KOD_KUTU - 1));
                            cikti.push_str("[Video oynat]");
                            cikti.push(ISARET_SON);
                            cikti.push('\n');
                            bosluk_bekliyor = false;
                            baglantilar.push(url);
                        }
                    }
                }
                "img" if !kapanis => {
                    let kaynak = oznitelik(etiket, "src").unwrap_or_default();
                    let kaynak = kaynak.trim();
                    // data: ve SVG gösterilemez; küçük izleme pikselleri indirilmez
                    let uygun = resimli
                        && !kaynak.is_empty()
                        && !kaynak.to_ascii_lowercase().starts_with("data:")
                        && !kaynak.to_ascii_lowercase().contains(".svg")
                        && oznitelik(etiket, "width").map_or(true, |w| w.trim() != "1" && w.trim() != "0");
                    let tam = if uygun && resimler.len() < EN_COK_RESIM { taban.and_then(|(host, yol)| url_coz(host, yol, kaynak)) } else { None };
                    if let Some(url) = tam {
                        if !cikti.ends_with('\n') {
                            cikti.push('\n');
                        }
                        if let Some(c) = char::from_u32(RESIM_BAS + resimler.len() as u32) {
                            cikti.push(c);
                        }
                        cikti.push('\n');
                        bosluk_bekliyor = false;
                        resimler.push(ResimBilgi { url, alt: oznitelik(etiket, "alt").unwrap_or_default(), bag: aktif_baglanti });
                    } else if let Some(alt) = oznitelik(etiket, "alt") {
                        let alt = alt.trim();
                        if !alt.is_empty() {
                            cikti.push_str(&alloc::format!(" [görsel: {}] ", alt));
                        }
                    }
                }
                "li" if !kapanis => {
                    if !cikti.ends_with('\n') {
                        cikti.push('\n');
                    }
                    cikti.push_str(" * ");
                    bosluk_bekliyor = false;
                }
                "br" => cikti.push('\n'),
                "form" => {
                    if !cikti.ends_with('\n') {
                        cikti.push('\n');
                    }
                    if kapanis {
                        if let Some(f) = aktif_form.take() {
                            formlar.push(f);
                        }
                    } else {
                        // önceki form kapatılmadıysa onu da kaydet
                        if let Some(f) = aktif_form.take() {
                            formlar.push(f);
                        }
                        let metot = oznitelik(etiket, "method").unwrap_or_default().to_ascii_lowercase();
                        let eylem = oznitelik(etiket, "action").unwrap_or_default();
                        let action = match taban {
                            Some((host, yol)) => url_coz(host, yol, if eylem.trim().is_empty() { yol } else { eylem.trim() })
                                .unwrap_or_else(|| alloc::format!("https://{}{}", host, yol)),
                            None => eylem,
                        };
                        aktif_form = Some(Form { action, metot: if metot == "post" { String::from("post") } else { String::from("get") }, alanlar: Vec::new() });
                        if !isaretli {
                            cikti.push_str(&alloc::format!("[FORM {}: gönder {} ...]\n", formlar.len() + 1, formlar.len() + 1));
                        }
                    }
                    bosluk_bekliyor = false;
                }
                "input" if !kapanis => {
                    if let Some(f) = aktif_form.as_mut() {
                        let tur = oznitelik(etiket, "type").unwrap_or_default().to_ascii_lowercase();
                        let ad = oznitelik(etiket, "name").unwrap_or_default();
                        let deger = oznitelik(etiket, "value").unwrap_or_default();
                        match tur.as_str() {
                            "hidden" => {
                                if !ad.is_empty() {
                                    f.alanlar.push((ad, deger, false));
                                }
                            }
                            "submit" | "button" | "image" | "reset" => {
                                if !deger.is_empty() {
                                    if !isaretli {
                                        cikti.push_str(&alloc::format!(" [düğme: {}] ", deger));
                                    } else if tur != "button" && tur != "reset" && kontroller.len() < 200 {
                                        cikti.push(' ');
                                        isaret_bas(&mut cikti, KOD_DUGME + kontroller.len());
                                        cikti.push_str(&alloc::format!("\u{a0}{}\u{a0}", if deger.trim().is_empty() { String::from("Gönder") } else { deger.trim().replace(' ', "\u{a0}") }));
                                        cikti.push(ISARET_SON);
                                        cikti.push(' ');
                                        kontroller.push(Kontrol { form: formlar.len(), alan: None, gizli: false });
                                    }
                                }
                            }
                            "checkbox" | "radio" | "file" => {}
                            _ => {
                                if !ad.is_empty() {
                                    if !isaretli {
                                        cikti.push_str(&alloc::format!(" [alan: {}] ", ad));
                                    } else if kontroller.len() < 200 {
                                        cikti.push(' ');
                                        isaret_bas(&mut cikti, KOD_KUTU + kontroller.len());
                                        cikti.extend(core::iter::repeat('\u{a0}').take(KUTU_GENISLIGI.min(genislik.saturating_sub(4))));
                                        cikti.push(ISARET_SON);
                                        cikti.push(' ');
                                        kontroller.push(Kontrol { form: formlar.len(), alan: Some(f.alanlar.len()), gizli: tur == "password" });
                                    }
                                    f.alanlar.push((ad, deger, true));
                                }
                            }
                        }
                    }
                }
                "button" if isaretli && !tik_acik => {
                    if kapanis {
                        if core::mem::take(&mut dugme_acik) {
                            cikti.push(ISARET_SON);
                        }
                    } else if aktif_form.is_some() && !dugme_acik && kontroller.len() < 200 {
                        let tur = oznitelik(etiket, "type").unwrap_or_default().to_ascii_lowercase();
                        if tur != "button" && tur != "reset" {
                            cikti.push(' ');
                            isaret_bas(&mut cikti, KOD_DUGME + kontroller.len());
                            kontroller.push(Kontrol { form: formlar.len(), alan: None, gizli: false });
                            dugme_acik = true;
                        }
                    }
                }
                x if BLOK.contains(&x) => {
                    // başlık sonu işareti satır sonundan ÖNCE, başı SONRA konur (boş satır üretmesin)
                    if isaretli && kapanis && matches!(x, "h1" | "h2" | "h3") {
                        cikti.push(if x == "h3" { KALIN_SON } else { BASLIK_SON });
                    }
                    let cift = matches!(x, "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "table" | "blockquote");
                    if !cikti.ends_with('\n') {
                        cikti.push('\n');
                    }
                    if cift && !cikti.ends_with("\n\n") {
                        cikti.push('\n');
                    }
                    if x == "hr" {
                        cikti.push_str("--------------------\n");
                    }
                    if isaretli && !kapanis && matches!(x, "h1" | "h2" | "h3") {
                        cikti.push(if x == "h3" { KALIN_BAS } else { BASLIK_BAS });
                    }
                    bosluk_bekliyor = false;
                }
                _ => {}
            }
            continue;
        }
        // metin: bir sonraki '<'e kadar
        let j = html[i..].find('<').map(|k| i + k).unwrap_or(b.len());
        let parca = &html[i..j];
        i = j;
        if atla.is_some() || (!baslikta && yigin.last().is_some_and(|o| o.gizli)) {
            continue;
        }
        let mut parca = varliklari_coz(parca);
        if isaretli {
            // sayfa metni kendi işaretlerini sokamasın
            parca.retain(|c| isaret_coz(c).is_none() && !yerlesim_isareti(c));
        }
        if baslikta {
            baslik.push_str(parca.trim());
            baslik.push(' ');
            continue;
        }
        for c in parca.chars() {
            a_kapandi = false;
            if preda {
                cikti.push(c);
            } else if c.is_whitespace() {
                bosluk_bekliyor = true;
            } else {
                if bosluk_bekliyor && !cikti.ends_with('\n') && !cikti.is_empty() && !cikti.ends_with(' ') {
                    cikti.push(' ');
                }
                bosluk_bekliyor = false;
                if isaretli {
                    let (r, z) = yigin.last().map_or((None, None), |o| (o.renk, o.zemin));
                    if r != son_renk {
                        son_renk = r;
                        cikti.push(r.and_then(|n| char::from_u32(RENK_BAS + n as u32)).unwrap_or(RENK_YOK));
                    }
                    if z != son_zemin {
                        son_zemin = z;
                        cikti.push(z.and_then(|n| char::from_u32(ZEMIN_BAS + n as u32)).unwrap_or(ZEMIN_YOK));
                    }
                }
                cikti.push(c);
            }
        }
    }
    // satır kaydırma ve yerleşim
    for _ in yigin.iter().filter(|o| o.duzen) {
        yerlesim_satiri(&mut cikti, IZGARA_SON, None);
    }
    let mut parcalar = cikti.split('\n').peekable();
    let kok = agac(&mut parcalar, 0);
    let mut sarici = Sarici { satirlar: Vec::new(), buyuk: false };
    for h in &kok {
        sarici.yaz(h, genislik.max(20));
    }
    let mut satirlar = sarici.satirlar;
    while satirlar.last().map_or(false, |s| s.is_empty()) {
        satirlar.pop();
    }
    if let Some(f) = aktif_form.take() {
        formlar.push(f);
    }
    Sayfa { baslik: String::from(baslik.trim()), satirlar, baglantilar, formlar, kontroller, resimler, zemin, yazi, renkler }
}

/// Bir mantıksal satırı sözcük sınırlarında `g` sütuna sarar.
fn genislik_say(s: &str) -> usize {
    s.chars().filter(|c| isaret_coz(*c).is_none()).count()
}

fn sar(m: &str, g: usize, cikti: &mut Vec<String>) {
    let girinti: String = m.chars().take_while(|c| *c == ' ').collect();
    let mut satir = String::new();
    let mut uzunluk = 0usize;
    for sozcuk in m.split(' ').filter(|s| !s.is_empty()) {
        let mut s = sozcuk;
        let sl = genislik_say(s);
        if uzunluk > 0 && uzunluk + 1 + sl > g {
            cikti.push(core::mem::take(&mut satir));
            uzunluk = 0;
        }
        if uzunluk == 0 && satir.is_empty() {
            satir.push_str(&girinti);
            uzunluk = girinti.chars().count();
        }
        // çok uzun sözcük: parçala
        while genislik_say(s) > g.saturating_sub(uzunluk).max(1) && uzunluk + genislik_say(s) > g {
            let al = g.saturating_sub(uzunluk).max(1);
            let kes: usize = s.char_indices().nth(al).map(|(i, _)| i).unwrap_or(s.len());
            satir.push_str(&s[..kes]);
            cikti.push(core::mem::take(&mut satir));
            uzunluk = 0;
            s = &s[kes..];
        }
        if uzunluk > girinti.chars().count() {
            satir.push(' ');
            uzunluk += 1;
        }
        satir.push_str(s);
        uzunluk += genislik_say(s);
    }
    if !satir.is_empty() {
        cikti.push(satir);
    }
}

// ---------------------------------------------------------------- URL

/// "https://ana/bilgisayar:port/yol?x#parça" -> (ana bilgisayar, port, yol). Şema yoksa https varsayılır.
/// `http://` ve diğer şemalar yalnızca https'e YÜKSELTİLİR (düz HTTP desteklenmez).
pub fn url_ayristir(girdi: &str) -> Option<(String, u16, String)> {
    let g = girdi.trim();
    let g = if let Some(r) = g.strip_prefix("https://") {
        r
    } else if let Some(r) = g.strip_prefix("http://") {
        r
    } else if g.contains("://") {
        return None;
    } else {
        g
    };
    let g = g.split('#').next().unwrap_or("");
    let (yetki, yol) = match g.find('/') {
        Some(i) => (&g[..i], &g[i..]),
        None => match g.find('?') {
            Some(i) => (&g[..i], &g[i..]),
            None => (g, "/"),
        },
    };
    let yol = if yol.starts_with('?') { alloc::format!("/{}", yol) } else { String::from(yol) };
    let (host, port) = match yetki.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() => (h, p.parse().ok()?),
        _ => (yetki, 443u16),
    };
    if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
        return None;
    }
    Some((host.to_ascii_lowercase(), port, yol))
}

/// Göreli bir bağlantıyı tam URL'ye çevirir. Geçersiz/etkin olmayan şemalar için None.
pub fn url_coz(host: &str, taban_yol: &str, href: &str) -> Option<String> {
    let h = href.trim();
    let kucuk = h.to_ascii_lowercase();
    if h.is_empty() || h.starts_with('#') || kucuk.starts_with("javascript:") || kucuk.starts_with("mailto:") || kucuk.starts_with("tel:") || kucuk.starts_with("data:") {
        return None;
    }
    if kucuk.starts_with("https://") || kucuk.starts_with("http://") {
        return Some(String::from(h));
    }
    if let Some(r) = h.strip_prefix("//") {
        return Some(alloc::format!("https://{}", r));
    }
    let yol_temiz = taban_yol.split(['?', '#']).next().unwrap_or("/");
    let h = h.split('#').next().unwrap_or("");
    let birlesik = if h.starts_with('/') {
        String::from(h)
    } else if h.starts_with('?') {
        alloc::format!("{}{}", yol_temiz, h)
    } else {
        let dizin = &yol_temiz[..yol_temiz.rfind('/').map(|i| i + 1).unwrap_or(0)];
        alloc::format!("{}{}", dizin, h)
    };
    // . ve .. parçalarını çöz
    let (yol, sorgu) = match birlesik.split_once('?') {
        Some((y, s)) => (y, Some(s)),
        None => (birlesik.as_str(), None),
    };
    let mut parcalar: Vec<&str> = Vec::new();
    for p in yol.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parcalar.pop();
            }
            x => parcalar.push(x),
        }
    }
    let mut son = String::from("/");
    son.push_str(&parcalar.join("/"));
    if yol.ends_with('/') && !son.ends_with('/') {
        son.push('/');
    }
    if let Some(s) = sorgu {
        son.push('?');
        son.push_str(s);
    }
    Some(alloc::format!("https://{}{}", host, son))
}

/// Yanıt gövdesini metne çevirir: UTF-8 (hatalıysa kayıplı) veya ISO-8859-9/Windows-1254 (Türkçe) ve Latin-1.
pub fn metin_coz(bayt: &[u8], icerik_turu: &str) -> String {
    let t = icerik_turu.to_ascii_lowercase();
    if t.contains("8859-9") || t.contains("1254") || t.contains("latin5") {
        return bayt
            .iter()
            .map(|&b| match b {
                0xD0 => 'Ğ',
                0xDD => 'İ',
                0xDE => 'Ş',
                0xF0 => 'ğ',
                0xFD => 'ı',
                0xFE => 'ş',
                x => x as char,
            })
            .collect();
    }
    if t.contains("8859-1") || t.contains("latin1") {
        return bayt.iter().map(|&b| b as char).collect();
    }
    String::from_utf8_lossy(bayt).into_owned()
}

/// Yüzde kodlaması (application/x-www-form-urlencoded): harf/rakam/-_.~ aynen, boşluk '+', gerisi %XX (UTF-8 baytları).
pub fn url_kodla(s: &str) -> String {
    let mut c = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => c.push(b as char),
            b' ' => c.push('+'),
            _ => c.push_str(&alloc::format!("%{:02X}", b)),
        }
    }
    c
}

/// Yüzde kodunu çözer ('+' boşluk olur). Geçersiz diziler aynen bırakılır.
pub fn url_kod_coz(s: &str) -> String {
    let b = s.as_bytes();
    let mut cikti: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => cikti.push(b' '),
            b'%' if i + 2 < b.len() => {
                match (char::from(b[i + 1]).to_digit(16), char::from(b[i + 2]).to_digit(16)) {
                    (Some(h), Some(l)) => {
                        cikti.push((h * 16 + l) as u8);
                        i += 2;
                    }
                    _ => cikti.push(b'%'),
                }
            }
            x => cikti.push(x),
        }
        i += 1;
    }
    String::from_utf8_lossy(&cikti).into_owned()
}

/// Arama motoru yönlendirmesi (duckduckgo.com/l/?uddg=<hedef>) gerçek hedefe çevrilir; diğer adresler aynen döner.
pub fn yonlendirme_coz(url: &str) -> String {
    if url.contains("duckduckgo.com/l/") {
        if let Some(i) = url.find("uddg=") {
            let r = &url[i + 5..];
            let ham = r.split('&').next().unwrap_or("");
            let hedef = url_kod_coz(ham);
            if hedef.starts_with("http") {
                return hedef;
            }
        }
    }
    String::from(url)
}

/// Açılış sınaması.
pub fn sinama() -> bool {
    let varlik = varliklari_coz("a &amp; b &lt;c&gt; &#65;&#x42; &bilinmeyen; &") == "a & b <c> AB &bilinmeyen; &";
    let sayfa = metne_cevir(
        "<html><head><title>Başlık</title><style>p{color:red}</style></head><body><h1>Merhaba</h1><p>İlk   paragraf <a href=\"/yol\">bağlantı</a> burada.</p><script>alert(1)</script><ul><li>bir</li><li>iki</li></ul></body></html>",
        40,
        Some(("ornek.org", "/a/b.html")),
    );
    let metin = sayfa.satirlar.join("\n");
    let html_tamam = sayfa.baslik == "Başlık"
        && metin.contains("Merhaba")
        && metin.contains("İlk paragraf bağlantı[1] burada.")
        && metin.contains(" * bir")
        && !metin.contains("alert")
        && !metin.contains("color")
        && sayfa.baglantilar.len() == 1
        && sayfa.baglantilar[0] == "https://ornek.org/yol";
    let url = url_ayristir("http://Ornek.ORG:8443/a/b?x=1#f") == Some((String::from("ornek.org"), 8443, String::from("/a/b?x=1")))
        && url_ayristir("ornek.org") == Some((String::from("ornek.org"), 443, String::from("/")))
        && url_ayristir("ftp://x.org").is_none()
        && url_coz("o.org", "/a/b/c.html", "../d.html").as_deref() == Some("https://o.org/a/d.html")
        && url_coz("o.org", "/a/b/c.html", "x.html").as_deref() == Some("https://o.org/a/b/x.html")
        && url_coz("o.org", "/a/b/c.html", "/k").as_deref() == Some("https://o.org/k")
        && url_coz("o.org", "/a", "//baska.org/z").as_deref() == Some("https://baska.org/z")
        && url_coz("o.org", "/a", "javascript:void(0)").is_none();
    let mut sarilmis = Vec::new();
    sar("bir iki üç dört beş", 9, &mut sarilmis);
    let sarma = sarilmis.len() == 3 && sarilmis[0] == "bir iki" && sarilmis[1] == "üç dört";
    let form_sayfa = metne_cevir(
        "<form action=\"/ara\" method=POST><input type=hidden name=a value=\"1 2\"><input name=q><input type=submit value=Git></form>",
        40,
        Some(("ornek.org", "/x")),
    );
    let form_tamam = form_sayfa.formlar.len() == 1
        && form_sayfa.formlar[0].action == "https://ornek.org/ara"
        && form_sayfa.formlar[0].metot == "post"
        && form_sayfa.formlar[0].alanlar.len() == 2
        && !form_sayfa.formlar[0].alanlar[0].2
        && form_sayfa.formlar[0].alanlar[1].2;
    let kodlama = url_kodla("çay & şeker=a b") == "%C3%A7ay+%26+%C5%9Feker%3Da+b"
        && url_kod_coz("%C3%A7ay+%26+%C5%9Feker%3Da+b") == "çay & şeker=a b"
        && yonlendirme_coz("https://duckduckgo.com/l/?uddg=https%3A%2F%2Fornek.org%2Fa%3Fb%3D1&rut=x") == "https://ornek.org/a?b=1";
    varlik && html_tamam && url && sarma && form_tamam && kodlama
}
