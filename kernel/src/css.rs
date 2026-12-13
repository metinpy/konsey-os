//! Küçük CSS motoru: görünürlük, yazı ve zemin rengi, ortalama.
//! SINIRLAR: kutu düzeni (flex, grid, float, boyutlar) yok; seçicilerde yalnızca etiket, sınıf, kimlik ve alt öğe.
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

const EN_COK_KURAL: usize = 8000;
/// `@media` sorguları bu genişliğe göre değerlendirilir.
const EKRAN_GENISLIGI: u32 = 1200;

/// Bir öğenin seçici eşlemede kullanılan kimliği.
pub struct OgeKimlik {
    pub ad: String,
    pub id: String,
    pub siniflar: Vec<String>,
}

#[derive(Default, Clone)]
struct Bilesik {
    ad: Option<String>,
    id: Option<String>,
    siniflar: Vec<String>,
    kok: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Ozellik {
    Gorunum,
    Gorunurluk,
    Renk,
    Zemin,
    Hizalama,
    FlexYonu,
    Sutunlar,
}

struct Kural {
    /// En sağdaki (öğenin kendisi) sonda.
    zincir: Vec<Bilesik>,
    ozgulluk: u32,
    bildirimler: Vec<(Ozellik, String, bool)>,
}

#[derive(Default)]
pub struct Stil {
    kurallar: Vec<Kural>,
    // en sağdaki bileşiğin anahtarına göre kural sıraları: "#id", ".sınıf", "etiket", "*"
    dizin: BTreeMap<String, Vec<usize>>,
    degiskenler: BTreeMap<String, String>,
}

/// Bir öğeye uyan bildirimlerin sonucu.
#[derive(Default)]
pub struct Hesap {
    pub gizli: bool,
    pub renk: Option<u32>,
    pub zemin: Option<u32>,
    pub orta: Option<bool>,
    /// Çocukları yan yana dizilir: `Some(0)` esnek satır, `Some(n)` n sütunlu ızgara.
    pub duzen: Option<u8>,
}

fn bilesik_ayristir(s: &str) -> Option<Bilesik> {
    let mut b = Bilesik::default();
    let mut kalan = s;
    while !kalan.is_empty() {
        let ilk = kalan.chars().next()?;
        if ilk == '*' {
            kalan = &kalan[1..];
            continue;
        }
        let bas = if matches!(ilk, '.' | '#' | ':') { 1 } else { 0 };
        let uzunluk = kalan[bas..].find(['.', '#', ':', '[']).map(|i| i + bas).unwrap_or(kalan.len());
        let ad = &kalan[bas..uzunluk];
        match ilk {
            '.' if !ad.is_empty() => b.siniflar.push(ad.replace('\\', "")),
            '#' if !ad.is_empty() => b.id = Some(ad.replace('\\', "")),
            ':' => match ad {
                "root" => b.kok = true,
                "link" | "visited" => {}
                _ => return None,
            },
            '[' => return None,
            _ if bas == 0 && !ad.is_empty() => b.ad = Some(ad.to_ascii_lowercase()),
            _ => return None,
        }
        kalan = &kalan[uzunluk..];
    }
    Some(b)
}

fn yorumsuz(css: &str) -> String {
    let mut c = String::with_capacity(css.len());
    let mut kalan = css;
    while let Some(i) = kalan.find("/*") {
        c.push_str(&kalan[..i]);
        c.push(' ');
        kalan = match kalan[i + 2..].find("*/") {
            Some(j) => &kalan[i + 2 + j + 2..],
            None => "",
        };
    }
    c.push_str(kalan);
    c
}

/// `@media` koşulu bu ekrana uyuyor mu? Virgül "ya da" demektir.
fn medya_uyar(sorgu: &str) -> bool {
    let q = sorgu.to_ascii_lowercase().replace(' ', "");
    q.split(',').any(|q| {
        if q.contains("print") || q.contains("prefers-color-scheme:dark") || q.contains("speech") || q.starts_with("not") {
            return false;
        }
        let deger = |ad: &str| -> Option<u32> {
            let i = q.find(ad)? + ad.len();
            let s = &q[i..];
            let son = s.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(s.len());
            let n: f32 = s[..son].parse().ok()?;
            Some(if s[son..].starts_with("em") || s[son..].starts_with("rem") { (n * 16.0) as u32 } else { n as u32 })
        };
        deger("min-width:").map_or(true, |n| n <= EKRAN_GENISLIGI) && deger("max-width:").map_or(true, |n| n >= EKRAN_GENISLIGI)
    })
}

/// `{` sonrasından eşleşen `}` konumunu bulur (tırnak içleri sayılmaz).
fn blok_sonu(s: &str) -> usize {
    let mut derinlik = 1usize;
    let mut tirnak: Option<u8> = None;
    for (i, &c) in s.as_bytes().iter().enumerate() {
        match (tirnak, c) {
            (None, b'"' | b'\'') => tirnak = Some(c),
            (Some(q), c) if c == q => tirnak = None,
            (None, b'{') => derinlik += 1,
            (None, b'}') => {
                derinlik -= 1;
                if derinlik == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    s.len()
}

impl Stil {
    pub fn ekle(&mut self, css: &str) {
        let temiz = yorumsuz(css);
        self.blok(&temiz, 0);
    }

    fn blok(&mut self, css: &str, derinlik: usize) {
        let mut kalan = css;
        while let Some(i) = kalan.find('{') {
            // `@import ...;` gibi bloksuz satırlar seçiciye karışmasın
            let secici = kalan[..i].rsplit(';').next().unwrap_or("").trim();
            let govde_bas = &kalan[i + 1..];
            let son = blok_sonu(govde_bas);
            let govde = &govde_bas[..son];
            kalan = govde_bas.get(son + 1..).unwrap_or("");
            if let Some(at) = secici.strip_prefix('@') {
                let uygun = match at.strip_prefix("media") {
                    Some(q) => medya_uyar(q),
                    None => at.starts_with("supports") || at.starts_with("layer"),
                };
                if uygun && derinlik < 4 {
                    self.blok(govde, derinlik + 1);
                }
                continue;
            }
            self.kural(secici, govde);
        }
    }

    fn kural(&mut self, seciciler: &str, govde: &str) {
        let mut bildirimler = Vec::new();
        let mut degisken = Vec::new();
        let (mut kirpik, mut mutlak, mut kucuk) = (false, false, false);
        for (ad, deger) in govde.split(';').filter_map(|p| p.split_once(':')) {
            let ad = ad.trim();
            let mut deger = deger.trim();
            let onemli = deger.ends_with("!important");
            if onemli {
                deger = deger[..deger.len() - 10].trim_end();
            }
            if ad.starts_with("--") {
                degisken.push((ad.to_string(), deger.to_string()));
                continue;
            }
            let ad = ad.to_ascii_lowercase();
            let o = match ad.as_str() {
                "display" => Ozellik::Gorunum,
                "visibility" => Ozellik::Gorunurluk,
                "color" => Ozellik::Renk,
                "background" | "background-color" => Ozellik::Zemin,
                "text-align" => Ozellik::Hizalama,
                "flex-direction" => Ozellik::FlexYonu,
                "grid-template-columns" => Ozellik::Sutunlar,
                "clip" | "clip-path" => {
                    kirpik |= deger.starts_with("rect(0") || deger.starts_with("inset(50%");
                    continue;
                }
                "position" => {
                    mutlak |= deger == "absolute";
                    continue;
                }
                "width" => {
                    kucuk |= deger == "1px";
                    continue;
                }
                _ => continue,
            };
            bildirimler.push((o, deger.to_string(), onemli));
        }
        // ekran okuyuculara özel gizli metin kalıbı
        if mutlak && (kirpik || kucuk) {
            bildirimler.push((Ozellik::Gorunum, String::from("none"), false));
        }
        for secici in seciciler.split(',') {
            let mut zincir = Vec::new();
            let mut gecerli = true;
            for parca in secici.split(|c: char| c.is_whitespace() || c == '>').filter(|p| !p.is_empty()) {
                match bilesik_ayristir(parca) {
                    Some(b) => zincir.push(b),
                    None => gecerli = false,
                }
            }
            if !gecerli || zincir.is_empty() || secici.contains(['+', '~', '(']) {
                continue;
            }
            // değişkenler yalnızca kök kurallarından (genel) alınır
            if zincir.len() == 1 {
                let b = &zincir[0];
                if b.siniflar.is_empty() && b.id.is_none() && (b.kok || matches!(b.ad.as_deref(), Some("html" | "body") | None)) {
                    for (a, d) in &degisken {
                        self.degiskenler.insert(a.clone(), d.clone());
                    }
                }
            }
            if bildirimler.is_empty() || self.kurallar.len() >= EN_COK_KURAL {
                continue;
            }
            let ozgulluk = zincir
                .iter()
                .map(|b| {
                    b.id.is_some() as u32 * 10_000 + (b.siniflar.len() as u32 + b.kok as u32) * 100 + b.ad.is_some() as u32
                })
                .sum();
            let son = zincir.last().unwrap();
            let anahtar = if let Some(id) = &son.id {
                alloc::format!("#{}", id)
            } else if let Some(s) = son.siniflar.first() {
                alloc::format!(".{}", s)
            } else if let Some(a) = &son.ad {
                a.clone()
            } else if son.kok {
                String::from("html")
            } else {
                String::from("*")
            };
            self.dizin.entry(anahtar).or_default().push(self.kurallar.len());
            self.kurallar.push(Kural { zincir, ozgulluk, bildirimler: bildirimler.clone() });
        }
    }

    pub fn degiskenleri_coz(&self, deger: &str) -> String {
        let mut s = deger.to_string();
        for _ in 0..8 {
            let Some(i) = s.find("var(") else { break };
            let mut derinlik = 0usize;
            let mut son = None;
            for (k, c) in s[i + 3..].char_indices() {
                match c {
                    '(' => derinlik += 1,
                    ')' => {
                        derinlik -= 1;
                        if derinlik == 0 {
                            son = Some(i + 3 + k);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let Some(son) = son else { break };
            let ic = &s[i + 4..son];
            let (ad, yedek) = ic.split_once(',').unwrap_or((ic, ""));
            let yeni = self.degiskenler.get(ad.trim()).map(String::as_str).unwrap_or(yedek.trim()).to_string();
            s.replace_range(i..=son, &yeni);
            if s.len() > 2000 {
                break;
            }
        }
        s
    }

    /// `ust`: kökten üst öğeye doğru atalar; `satir_ici`: `style` özniteliği.
    pub fn hesapla(&self, ust: &[&OgeKimlik], o: &OgeKimlik, satir_ici: &str) -> Hesap {
        let mut uyan: Vec<(bool, u32, usize)> = Vec::new();
        let mut anahtarlar: Vec<String> = Vec::new();
        anahtarlar.push(String::from("*"));
        anahtarlar.push(o.ad.clone());
        if !o.id.is_empty() {
            anahtarlar.push(alloc::format!("#{}", o.id));
        }
        for s in &o.siniflar {
            anahtarlar.push(alloc::format!(".{}", s));
        }
        for a in &anahtarlar {
            for &n in self.dizin.get(a).map(Vec::as_slice).unwrap_or(&[]) {
                if zincir_uyar(&self.kurallar[n].zincir, ust, o) {
                    uyan.push((false, self.kurallar[n].ozgulluk, n));
                }
            }
        }
        uyan.sort_unstable();
        uyan.dedup();
        let mut gorunum: Option<(bool, String)> = None;
        let mut gorunurluk: Option<(bool, String)> = None;
        let mut renk: Option<(bool, String)> = None;
        let mut zemin: Option<(bool, String)> = None;
        let mut hizalama: Option<(bool, String)> = None;
        let mut yon: Option<(bool, String)> = None;
        let mut sutunlar: Option<(bool, String)> = None;
        let mut uygula = |ozellik: Ozellik, deger: &str, onemli: bool| {
            let hedef = match ozellik {
                Ozellik::Gorunum => &mut gorunum,
                Ozellik::Gorunurluk => &mut gorunurluk,
                Ozellik::Renk => &mut renk,
                Ozellik::Zemin => &mut zemin,
                Ozellik::Hizalama => &mut hizalama,
                Ozellik::FlexYonu => &mut yon,
                Ozellik::Sutunlar => &mut sutunlar,
            };
            if onemli || !hedef.as_ref().is_some_and(|h| h.0) {
                *hedef = Some((onemli, deger.to_string()));
            }
        };
        for &(_, _, n) in &uyan {
            for (oz, d, onemli) in &self.kurallar[n].bildirimler {
                uygula(*oz, d, *onemli);
            }
        }
        if !satir_ici.is_empty() {
            for (ad, deger) in satir_ici.split(';').filter_map(|p| p.split_once(':')) {
                let oz = match ad.trim().to_ascii_lowercase().as_str() {
                    "display" => Ozellik::Gorunum,
                    "visibility" => Ozellik::Gorunurluk,
                    "color" => Ozellik::Renk,
                    "background" | "background-color" => Ozellik::Zemin,
                    "text-align" => Ozellik::Hizalama,
                    "flex-direction" => Ozellik::FlexYonu,
                    "grid-template-columns" => Ozellik::Sutunlar,
                    _ => continue,
                };
                let deger = deger.trim();
                uygula(oz, deger.trim_end_matches("!important").trim_end(), deger.ends_with("!important"));
            }
        }
        let coz = |v: &Option<(bool, String)>| v.as_ref().map(|v| self.degiskenleri_coz(&v.1).to_ascii_lowercase());
        let duzen = match coz(&gorunum).as_deref() {
            Some("flex" | "inline-flex") if !coz(&yon).is_some_and(|y| y.starts_with("column")) => Some(0),
            Some("grid" | "inline-grid") => coz(&sutunlar).map(|s| sutun_say(&s)).filter(|&n| n != 1),
            _ => None,
        };
        Hesap {
            duzen,
            gizli: coz(&gorunum).is_some_and(|v| v == "none") || coz(&gorunurluk).is_some_and(|v| v == "hidden"),
            renk: coz(&renk).and_then(|v| renk_coz(&v)),
            zemin: coz(&zemin).and_then(|v| zemin_coz(&v)),
            orta: coz(&hizalama).map(|v| v == "center"),
        }
    }
}

/// `grid-template-columns` sütun sayısı; `auto-fit` gibi belirsizse 0.
fn sutun_say(s: &str) -> u8 {
    if let Some(ic) = s.trim().strip_prefix("repeat(") {
        return ic.split(',').next().and_then(|n| n.trim().parse().ok()).unwrap_or(0);
    }
    let mut derinlik = 0;
    let (mut n, mut icinde) = (0u8, false);
    for c in s.chars() {
        match c {
            '(' => derinlik += 1,
            ')' => derinlik -= 1,
            c if c.is_whitespace() && derinlik == 0 => icinde = false,
            _ => {
                if !icinde {
                    n = n.saturating_add(1);
                    icinde = true;
                }
            }
        }
    }
    n
}

fn bilesik_uyar(b: &Bilesik, o: &OgeKimlik) -> bool {
    b.ad.as_ref().map_or(true, |a| *a == o.ad)
        && b.id.as_ref().map_or(true, |i| *i == o.id)
        && b.siniflar.iter().all(|s| o.siniflar.contains(s))
        && (!b.kok || o.ad == "html")
}

fn zincir_uyar(zincir: &[Bilesik], ust: &[&OgeKimlik], o: &OgeKimlik) -> bool {
    let Some((son, once)) = zincir.split_last() else { return false };
    if !bilesik_uyar(son, o) {
        return false;
    }
    let mut k = ust.len();
    'dis: for b in once.iter().rev() {
        while k > 0 {
            k -= 1;
            if bilesik_uyar(b, ust[k]) {
                continue 'dis;
            }
        }
        return false;
    }
    true
}

/// `background` kısaltmasından ilk rengi seçer (degradelerde ilk durak).
fn zemin_coz(v: &str) -> Option<u32> {
    if let Some(r) = renk_coz(v) {
        return Some(r);
    }
    if v.contains("url(") {
        return None;
    }
    let ic = match v.find("gradient(") {
        Some(i) => &v[i + 9..],
        None => v,
    };
    let mut derinlik = 0;
    let mut bas = 0;
    for (i, c) in ic.char_indices().chain(core::iter::once((ic.len(), ' '))) {
        match c {
            '(' => derinlik += 1,
            ')' if derinlik > 0 => derinlik -= 1,
            ' ' | ',' | ')' if derinlik == 0 => {
                if let Some(r) = renk_coz(&ic[bas..i]) {
                    return Some(r);
                }
                bas = i + 1;
            }
            _ => {}
        }
    }
    None
}

/// CSS rengi: #rgb(a), #rrggbb(aa), rgb()/rgba(), hsl()/hsla(), sık kullanılan adlar. Saydam renk `None`.
pub fn renk_coz(v: &str) -> Option<u32> {
    let v = v.trim().trim_end_matches("!important").trim().to_ascii_lowercase();
    if let Some(h) = v.strip_prefix('#') {
        if !h.chars().all(|c| c.is_ascii_hexdigit()) || h.len() > 8 {
            return None;
        }
        let n = u32::from_str_radix(h, 16).ok()?;
        let uc = |n: u32| Some(((n >> 8 & 15) * 17) << 16 | ((n >> 4 & 15) * 17) << 8 | (n & 15) * 17);
        return match h.len() {
            3 => uc(n),
            4 if n & 15 >= 4 => uc(n >> 4),
            6 => Some(n),
            8 if n & 255 >= 64 => Some(n >> 8),
            _ => None,
        };
    }
    if let Some(ic) = v.strip_prefix("rgba(").or_else(|| v.strip_prefix("rgb(")).and_then(|s| s.strip_suffix(')')) {
        let p: Vec<f32> = ic
            .split([',', ' ', '/'])
            .filter(|s| !s.is_empty())
            .filter_map(|s| match s.strip_suffix('%') {
                Some(y) => y.parse::<f32>().ok().map(|y| y / 100.0),
                None => s.parse::<f32>().ok(),
            })
            .collect();
        if p.len() < 3 || p.get(3).is_some_and(|&a| a < 0.25) {
            return None;
        }
        let k = |x: f32| x.clamp(0.0, 255.0) as u32;
        return Some(k(p[0]) << 16 | k(p[1]) << 8 | k(p[2]));
    }
    if let Some(ic) = v.strip_prefix("hsla(").or_else(|| v.strip_prefix("hsl(")).and_then(|s| s.strip_suffix(')')) {
        let p: Vec<f32> = ic
            .split([',', ' ', '/'])
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.trim_end_matches('%').trim_end_matches("deg").parse().ok())
            .collect();
        if p.len() < 3 || p.get(3).is_some_and(|&a| a < 0.25) {
            return None;
        }
        let (h, s, l) = (p[0] % 360.0, (p[1] / 100.0).clamp(0.0, 1.0), (p[2] / 100.0).clamp(0.0, 1.0));
        let c = (1.0 - (2.0 * l - 1.0).max(1.0 - 2.0 * l)) * s;
        let h6 = h / 60.0;
        let x = c * (1.0 - ((h6 % 2.0) - 1.0).max(1.0 - (h6 % 2.0)));
        let (r, g, b) = match h6 as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        let k = |y: f32| ((y + m) * 255.0 + 0.5).clamp(0.0, 255.0) as u32;
        return Some(k(r) << 16 | k(g) << 8 | k(b));
    }
    Some(match v.as_str() {
        "white" => 0xffffff,
        "black" => 0x000000,
        "gray" | "grey" => 0x808080,
        "silver" => 0xc0c0c0,
        "navy" => 0x000080,
        "red" => 0xff0000,
        "green" => 0x008000,
        "blue" => 0x0000ff,
        "yellow" => 0xffff00,
        "orange" => 0xffa500,
        "purple" => 0x800080,
        "whitesmoke" => 0xf5f5f5,
        "lightgray" | "lightgrey" => 0xd3d3d3,
        "darkgray" | "darkgrey" => 0xa9a9a9,
        "maroon" => 0x800000,
        "teal" => 0x008080,
        "lime" => 0x00ff00,
        _ => return None,
    })
}
