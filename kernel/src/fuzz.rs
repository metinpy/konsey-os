//! Dayanıklılık sınaması (fuzz): ağdan/siteden gelen güvenilmeyen veriyi işleyen ayrıştırıcılar, açılışta rastgele ve
//! bozulmuş girdilerle zorlanır. Panik, taşma, sonsuz döngü ya da bellek taşması = hata (panik işleyicisi ekranda/seri portta
//! görünür). Tohum SABİTTİR: aynı girdiler her açılışta aynıdır (tekrarlanabilir); farklı girdiler için `TOHUM` değiştirilir.
//! Sınır: bu, coverage-guided (kapsama güdümlü) bir fuzzer DEĞİLDİR; sığ ve hızlıdır. Yalnızca bariz çökmeleri yakalar.
use crate::{html, tls_tor, tor, tor_sertifika, tor_uzlasi};
use alloc::string::String;
use alloc::vec::Vec;

const TOHUM: u64 = 0x4b4f_4e53_4559_0001;
const TUR: usize = 1500;

struct Xs(u64);

impl Xs {
    fn sonraki(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn aralik(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.sonraki() % n as u64) as usize
        }
    }
    fn bayt(&mut self) -> u8 {
        (self.sonraki() >> 24) as u8
    }
}

/// Tohum girdiyi 1-4 bozma işlemiyle değiştirir; arada tamamen rastgele girdiler de üretir.
fn boz(r: &mut Xs, tohum: &[u8]) -> Vec<u8> {
    if r.aralik(8) == 0 {
        let n = r.aralik(400);
        return (0..n).map(|_| r.bayt()).collect();
    }
    let mut v: Vec<u8> = tohum.to_vec();
    for _ in 0..1 + r.aralik(4) {
        match r.aralik(7) {
            0 if !v.is_empty() => {
                let i = r.aralik(v.len());
                v[i] = r.bayt();
            }
            1 => {
                let i = r.aralik(v.len() + 1);
                v.insert(i, r.bayt());
            }
            2 if !v.is_empty() => {
                let i = r.aralik(v.len());
                let n = 1 + r.aralik(16).min(v.len() - i - 1 + 1);
                let son = (i + n).min(v.len());
                v.drain(i..son);
            }
            3 if !v.is_empty() => {
                let i = r.aralik(v.len());
                v.truncate(i);
            }
            4 if !v.is_empty() => {
                let i = r.aralik(v.len());
                let n = (1 + r.aralik(32)).min(v.len() - i);
                let parca: Vec<u8> = v[i..i + n].to_vec();
                let j = r.aralik(v.len() + 1);
                for (k, b) in parca.into_iter().enumerate() {
                    v.insert(j + k, b);
                }
            }
            5 if !v.is_empty() => {
                // uzunluk alanlarını bozmak için küçük/büyük değerler
                let i = r.aralik(v.len());
                v[i] = [0u8, 1, 0x7f, 0x80, 0xfe, 0xff][r.aralik(6)];
            }
            _ => {
                let n = r.aralik(24);
                for _ in 0..n {
                    let b = r.bayt();
                    v.push(b);
                }
            }
        }
        if v.len() > 4096 {
            v.truncate(4096);
        }
    }
    v
}

fn metin(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

const HTML_TOHUMLAR: [&str; 4] = [
    "<html><head><title>T&uuml;rk&ccedil;e &#305; &#x131; &amp;&lt;</title></head><body><h1>Ba\u{15f}l\u{131}k</h1><p>Merhaba <a href=\"/a?b=1&amp;c=2\">ba\u{11f}lant\u{131}</a> <b>kal\u{131}n</b></p><ul><li>bir<li>iki</ul><pre>  x\n  y</pre><script>var x='<p>';</script><style>p{}</style></body></html>",
    "<form action=\"/ara\" method=\"post\"><input type=text name=q value=\"a b\"><input type=hidden name=h value=1><select name=s><option value=1>x</select><textarea name=t>ab</textarea><input type=submit value=Git></form><table><tr><td>1<td>2<tr><td>3</table>",
    "<!-- yorum <a href=x> --><a href=\"http://\u{c3}\u{a7}.example/\u{25cf}\">x</a><img src=a.png alt=\"resim\"><br/><hr><p>&notanentity; &#99999999; &#xZZ; &amp",
    "<a href='javascript:alert(1)'>j</a><a href=\"//ornek.com/yol/../x/./y\">r</a><a href=\"?q=1\">s</a><a href=\"#f\">f</a><base href=\"https://ornek.org/d/\"><meta charset=iso-8859-9>",
];

const URL_TOHUMLAR: [&str; 6] = [
    "https://www.example.com/a/b?c=d#e",
    "http://user:pw@[2001:db8::1]:8080/yol",
    "example.com:443/x",
    "https://\u{0131}\u{015f}.example/%41%zz%",
    "//host/a/../../b",
    "check.torproject.org/api/ip",
];

const UZLASI_TOHUMU: &str = "network-status-version 3 microdesc\nvote-status consensus\nconsensus-method 33\nvalid-after 2026-12-12 00:00:00\nfresh-until 2026-12-12 01:00:00\nvalid-until 2026-12-12 03:00:00\nvoting-delay 300 300\nknown-flags Authority Exit Fast Guard HSDir Running Stable V2Dir Valid\ndir-source test 0123456789ABCDEF0123456789ABCDEF01234567 1.2.3.4 1.2.3.4 80 443\nr rolea AAAAAAAAAAAAAAAAAAAAAAAAAAA ZZZZZZZZZZZZZZZZZZZZZZZZZZZ 2026-12-12 00:00:00 1.2.3.4 9001 0\nm 0123456789012345678901234567890123456789012\ns Exit Fast Guard Running Stable V2Dir Valid\nw Bandwidth=1000\np accept 80,443\nr roleb BBBBBBBBBBBBBBBBBBBBBBBBBBB YYYYYYYYYYYYYYYYYYYYYYYYYYY 2026-12-12 00:00:00 5.6.7.8 443 80\ns Fast Running Valid\nw Bandwidth=5\ndirectory-footer\nbandwidth-weights Wbd=0 Wbe=0 Wbg=4000\ndirectory-signature 0123456789ABCDEF0123456789ABCDEF01234567 0123456789ABCDEF0123456789ABCDEF01234567\n-----BEGIN SIGNATURE-----\nAAAA\n-----END SIGNATURE-----\n";

const MIKRO_TOHUMU: &str = "onion-key\n-----BEGIN RSA PUBLIC KEY-----\nMIGJAoGBAL\n-----END RSA PUBLIC KEY-----\nntor-onion-key AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\nfamily $0123456789ABCDEF0123456789ABCDEF01234567\np accept 80,443,8000-9000\nid ed25519 AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n";

const HTTP_TOHUMU: &[u8] = b"HTTP/1.0 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 5\r\n\r\nhello";

fn certs_tohumu() -> Vec<u8> {
    // CERTS hücresi gövdesi: sayı, sonra (tür, uzunluk16, veri)*
    let mut v = alloc::vec![3u8];
    for (tur, n) in [(1u8, 12usize), (2, 20), (4, 40)] {
        v.push(tur);
        v.extend_from_slice(&(n as u16).to_be_bytes());
        v.extend((0..n).map(|i| i as u8));
    }
    v
}

fn sunucu_hello_tohumu() -> Vec<u8> {
    // ServerHello gövdesi: sürüm, rastgele, oturum kimliği(0), şifre takımı, sıkıştırma, uzantılar
    let mut v = alloc::vec![0x03u8, 0x03];
    v.extend_from_slice(&[7u8; 32]);
    v.push(0);
    v.extend_from_slice(&[0x13, 0x02, 0x00]);
    let mut uz = Vec::new();
    uz.extend_from_slice(&[0x00, 0x2b, 0x00, 0x02, 0x03, 0x04]); // supported_versions: TLS 1.3
    uz.extend_from_slice(&[0x00, 0x33, 0x00, 0x24, 0x00, 0x1d, 0x00, 0x20]); // key_share x25519
    uz.extend_from_slice(&[9u8; 32]);
    v.extend_from_slice(&(uz.len() as u16).to_be_bytes());
    v.extend_from_slice(&uz);
    v
}

/// VERSIONS (değişken), sabit boylu hücre ve CERTS: `devre_boyutu` = 4.
fn hucre_tohumu() -> Vec<u8> {
    let mut v = alloc::vec![0u8, 0, 0, 0, 129, 0, 6, 1, 2, 3, 4, 5, 6];
    v.extend_from_slice(&[0, 0, 0, 1, 3]);
    v.extend_from_slice(&[0u8; 509]);
    v.extend_from_slice(&[0, 0, 0, 7, 130, 0, 0]);
    v
}

/// Bir TLS kaydı içinde EncryptedExtensions, Certificate ve CertificateVerify mesajları.
fn tls_tohumu() -> Vec<u8> {
    let hs: &[u8] = &[8, 0, 0, 2, 0, 0, 11, 0, 0, 12, 0, 0, 0, 8, 0, 0, 3, 1, 2, 3, 0, 0, 15, 0, 0, 8, 8, 4, 0, 4, 9, 9, 9, 9];
    let mut v = alloc::vec![0x17u8, 3, 3, 0, hs.len() as u8];
    v.extend_from_slice(hs);
    v
}

/// Hücre akışını sonuna kadar ayırır; her adım tamponu küçültmek zorundadır.
fn hucreleri_coz(g: &[u8], devre_boyutu: usize) -> usize {
    let mut t = g.to_vec();
    let mut n = 0;
    while let Ok(Some(_)) = tor::hucre_ayristir(&mut t, devre_boyutu) {
        n += 1;
    }
    n
}

/// TLS kayıtları → el sıkışma mesajları → Certificate / CertificateVerify gövdeleri.
fn tls_coz(g: &[u8]) -> usize {
    let mut t = g.to_vec();
    let mut hs = Vec::new();
    while let Ok(Some((_, govde))) = tls_tor::kayit_ayristir(&mut t) {
        hs.extend_from_slice(&govde);
    }
    let mut n = 0;
    while let Some(m) = tls_tor::hs_mesajlari_al(&mut hs) {
        let _ = core::hint::black_box(tls_tor::sertifika_mesaji_coz(&m[4..]).map(|b| b.len()));
        let _ = core::hint::black_box(tls_tor::imza_mesaji_coz(&m[4..]).map(|b| b.1.len()));
        n += 1;
    }
    n
}

/// Her hedefte `TUR` girdi dener; hepsi panik olmadan dönerse true.
pub fn sinama() -> bool {
    let mut r = Xs(TOHUM);
    let mut say = 0usize;
    macro_rules! dene {
        ($tohumlar:expr, $f:expr) => {{
            for _ in 0..TUR {
                let t: &[u8] = $tohumlar[r.aralik($tohumlar.len())].as_ref();
                let girdi = boz(&mut r, t);
                #[allow(clippy::redundant_closure_call)]
                core::hint::black_box(($f)(&girdi));
                say += 1;
            }
        }};
    }
    let html_t: Vec<&[u8]> = HTML_TOHUMLAR.iter().map(|s| s.as_bytes()).collect();
    let url_t: Vec<&[u8]> = URL_TOHUMLAR.iter().map(|s| s.as_bytes()).collect();

    dene!(html_t, |g: &Vec<u8>| html::metne_cevir(&metin(g), 80, None));
    dene!(html_t, |g: &Vec<u8>| html::metne_cevir(&metin(g), 30, Some(("ornek.org", "/d/e/"))));
    dene!(html_t, |g: &Vec<u8>| html::varliklari_coz(&metin(g)));
    dene!(html_t, |g: &Vec<u8>| html::metne_cevir_isaretli(&metin(g), 40, Some(("ornek.org", "/d/")), true, &[]));
    const PNG: &[u8] = include_bytes!("../varlik/deneme.png");
    const JPG: &[u8] = include_bytes!("../varlik/deneme.jpg");
    // tohumlar gerçekten çözülmeli, sonra bozulmuşları denenir
    if crate::resim::coz(PNG, 0).is_none() || crate::resim::coz(JPG, 0).is_none() {
        return false;
    }
    let png_t: Vec<&[u8]> = alloc::vec![PNG];
    let jpg_t: Vec<&[u8]> = alloc::vec![JPG];
    dene!(png_t, |g: &Vec<u8>| crate::resim::coz(g, 0).map(|r| r.g));
    dene!(jpg_t, |g: &Vec<u8>| crate::resim::coz(g, 0).map(|r| r.g));
    dene!(html_t, |g: &Vec<u8>| html::metin_coz(g, "text/html; charset=iso-8859-9"));
    dene!(html_t, |g: &Vec<u8>| html::metin_coz(g, "text/html; charset=\"utf-8"));
    dene!(url_t, |g: &Vec<u8>| html::url_ayristir(&metin(g)));
    dene!(url_t, |g: &Vec<u8>| html::url_coz("ornek.org", "/a/b/c", &metin(g)));
    dene!(url_t, |g: &Vec<u8>| html::url_coz("ornek.org", "", &metin(g)));
    dene!(url_t, |g: &Vec<u8>| html::url_kod_coz(&metin(g)));
    dene!(url_t, |g: &Vec<u8>| html::url_kodla(&metin(g)));
    dene!(url_t, |g: &Vec<u8>| html::yonlendirme_coz(&metin(g)));

    let uz_t: Vec<&[u8]> = alloc::vec![UZLASI_TOHUMU.as_bytes()];
    let mikro_t: Vec<&[u8]> = alloc::vec![MIKRO_TOHUMU.as_bytes()];
    let http_t: Vec<&[u8]> = alloc::vec![HTTP_TOHUMU];
    dene!(uz_t, |g: &Vec<u8>| tor_uzlasi::uzlasi_dogrula(&metin(g), &[], 1_800_000_000));
    dene!(uz_t, |g: &Vec<u8>| tor_uzlasi::sertifika_dogrula(&metin(g), 1_800_000_000));
    dene!(uz_t, |g: &Vec<u8>| tor_uzlasi::b64_coz(&metin(g)));
    dene!(uz_t, |g: &Vec<u8>| tor_uzlasi::hex_coz20(&metin(g)));
    dene!(mikro_t, |g: &Vec<u8>| tor_uzlasi::mikro_politika(&metin(g)));
    dene!(mikro_t, |g: &Vec<u8>| tor_uzlasi::mikro_ayristir(&metin(g)));
    dene!(http_t, |g: &Vec<u8>| tor_uzlasi::http_govde(g).map(|b| b.len()));

    let certs_t: Vec<Vec<u8>> = alloc::vec![certs_tohumu()];
    let sh_t: Vec<Vec<u8>> = alloc::vec![sunucu_hello_tohumu()];
    dene!(certs_t, |g: &Vec<u8>| tor_sertifika::certs_ayristir(g));
    dene!(sh_t, |g: &Vec<u8>| tls_tor::sunucu_hello_coz(g));

    let hucre_t: Vec<Vec<u8>> = alloc::vec![hucre_tohumu()];
    let tls_t: Vec<Vec<u8>> = alloc::vec![tls_tohumu()];
    dene!(hucre_t, |g: &Vec<u8>| hucreleri_coz(g, 4));
    dene!(hucre_t, |g: &Vec<u8>| hucreleri_coz(g, 2));
    dene!(tls_t, |g: &Vec<u8>| tls_coz(g));
    // Ayrıştırıcılar geçerli tohumları gerçekten çözmeli (yoksa fuzz boşa döner).
    if hucreleri_coz(&hucre_tohumu(), 4) != 3 || tls_coz(&tls_tohumu()) != 3 {
        return false;
    }

    crate::yazdirln!("      fuzz: {} girdi, panik/taşma yok", say);
    true
}
