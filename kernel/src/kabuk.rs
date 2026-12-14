//! Kabuk: satır düzenleme (ok tuşları, geçmiş, Tab tamamlama), komutlar ve tam ekran sayfa görüntüleyici.
//! Web komutları YALNIZCA Tor üzerinden çalışır (`tor_https`); kabuk hiçbir doğrudan ağ erişimi yapmaz.
//! Renkler: beyaz (\x01) başlık/komut, yeşil (\x02) normal, sarı (\x03) uyarı, kırmızı (\x04) hata.
use crate::html;
use crate::klavye::Tus;
use crate::tor_dizin::{self, Onyukleme};
use crate::tor_https;
use crate::{cikis, ekran, gorev, kesme, pci, tcpip, zaman};
use crate::{yazdir, yazdirln};
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use spin::Mutex;

static TOR: Mutex<Option<Arc<Onyukleme>>> = Mutex::new(None);

const KOMUTLAR: &[&str] = &[
    "yardim", "temizle", "surum", "bellek", "zaman", "ag", "pci", "acilis", "baglan", "tor", "ip", "getir", "ac",
    "baglantilar", "ara", "form", "gonder", "cerezler", "yenikimlik", "sinama", "filtre", "yenidenbaslat", "kapat",
];

/// Komut adı ve açıklaması (`yardim` komutu ve Yardım penceresi aynı listeyi kullanır).
pub const YARDIM: [(&str, &str); 23] = [
            ("yardim", "bu liste"),
            ("temizle", "ekranı siler"),
            ("surum", "sürüm ve özellikler"),
            ("bellek", "çekirdek yığını kullanımı"),
            ("zaman", "donanım saati ve güvenilir saat"),
            ("ag", "ağ adresi, MAC, çıkış filtresi sayaçları"),
            ("pci", "PCI aygıtları"),
            ("acilis", "açılış denetimi günlüğü (kripto sınamaları vb.)"),
            ("baglan", "Tor'a bağlan: dizin otoritelerini ve imzalı uzlaşıyı doğrula (~1 dk)"),
            ("tor", "Tor durumu"),
            ("ip", "Tor üzerinden görünen IP adresiniz (ve gerçekten Tor mu)"),
            ("getir <adres>", "https sayfasını Tor üzerinden getir, metin olarak göster"),
            ("ac <n>", "son sayfadaki n numaralı bağlantıyı aç"),
            ("baglantilar", "son sayfanın bağlantıları"),
            ("ara <metin>", "DuckDuckGo ile (JavaScript'siz) Tor üzerinden ara"),
            ("form", "son sayfadaki formları listele"),
            ("gonder <n> <metin>", "formu doldur ve gönder (GET/POST); ad=değer;ad2=değer2 de olur"),
            ("cerezler [sil]", "RAM'deki oturum çerezleri (yeniden başlatınca silinir)"),
            ("yenikimlik", "çerez, devre ve tarayıcı geçmişini bırak"),
            ("sinama", "HTTPS sertifika doğrulama sınamaları (~3 dk)"),
            ("filtre", "çıkış filtresi sızıntı sınaması"),
            ("yenidenbaslat", "gizli verileri sil, yeniden başlat"),
            ("kapat", "gizli verileri sil, ACPI ile kapat"),
];

/// Tarayıcı penceresi için doğrulanmış Tor açılışı (bağlı değilse None).
pub fn tor_onyukleme() -> Option<Arc<Onyukleme>> {
    TOR.lock().clone()
}

fn ekran_islem<R>(f: impl FnOnce(&mut ekran::Ekran) -> R) -> Option<R> {
    x86_64::instructions::interrupts::without_interrupts(|| ekran::EKRAN.lock().as_mut().map(f))
}

fn boyut() -> (usize, usize) {
    ekran_islem(|e| (e.sutun_sayisi(), e.satir_sayisi())).unwrap_or((80, 25))
}

async fn tus_bekle() -> Tus {
    loop {
        if let Some(t) = kesme::tus_oku() {
            return t;
        }
        gorev::sira_ver().await;
    }
}

/// Tor açılışı sürüyor mu? (masaüstü paneli gösterir)
static BAGLANIYOR: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

struct BaglaniyorBekci;
impl Drop for BaglaniyorBekci {
    fn drop(&mut self) {
        BAGLANIYOR.store(false, core::sync::atomic::Ordering::Relaxed);
    }
}

pub fn tor_bagli() -> bool {
    TOR.lock().is_some()
}

pub fn tor_baglaniyor() -> bool {
    BAGLANIYOR.load(core::sync::atomic::Ordering::Relaxed)
}

fn hata(m: &str) {
    yazdirln!("\x04hata: {}\x02", m);
}

fn uyari(m: &str) {
    yazdirln!("\x03{}\x02", m);
}

struct SonSayfa {
    baglantilar: Vec<String>,
    formlar: Vec<html::Form>,
}

pub struct Kabuk {
    gecmis: Vec<String>,
    son: Option<SonSayfa>,
    ag_acik: bool,
}

pub async fn calistir(ag_acik: bool) {
    let (s, _) = boyut();
    yazdirln!("\x01KonseyOS\x02 {} - Tor üzerinden anonim, Türkçe, Rust ile sıfırdan yazılmış araştırma çekirdeği", env!("CARGO_PKG_VERSION"));
    yazdirln!("{}", "=".repeat(s.min(100)));
    uyari("Araştırma amaçlıdır: denetlenmedi, gerçek donanımda henüz yeterince sınanmadı. Gerçek anonimlik ihtiyacı için KULLANMAYIN.");
    yazdirln!("Başlamak için \x01baglan\x02 (Tor'a bağlan), sonra \x01getir check.torproject.org/api/ip\x02. Komutlar: \x01yardim\x02");
    yazdirln!("Alttaki düğmeleri fareyle kullanabilir ya da komut yazabilirsiniz. Pencereyi başlığından sürükleyerek taşıyın.");
    if !ag_acik {
        uyari("Ağ AÇILMADI (kripto sınamaları ya da güvenilir rastgelelik sağlanamadı). 'acilis' komutuyla ayrıntıya bakın.");
    }
    yazdirln!();
    let mut k = Kabuk { gecmis: Vec::new(), son: None, ag_acik };
    loop {
        let satir = k.satir_oku().await;
        let satir = satir.trim();
        if satir.is_empty() {
            continue;
        }
        if k.gecmis.last().map(|s| s.as_str()) != Some(satir) {
            k.gecmis.push(String::from(satir));
            if k.gecmis.len() > 100 {
                k.gecmis.remove(0);
            }
        }
        k.komut(satir).await;
    }
}

impl Kabuk {
    // ---------------------------------------------------------------- satır düzenleme

    fn satir_ciz(bc: usize, br: usize, tampon: &[char], konum: usize, onceki: usize) {
        ekran_islem(|e| e.imlec_git(bc, br));
        let s: String = tampon.iter().collect();
        let silinecek = onceki.saturating_sub(tampon.len());
        yazdir!("{}{}", s, " ".repeat(silinecek));
        ekran_islem(|e| e.imlec_git(bc + konum, br));
    }

    async fn satir_oku(&mut self) -> String {
        yazdir!("\x01konsey\x02> ");
        let (bc, br) = ekran_islem(|e| e.imlec_konum()).unwrap_or((0, 0));
        let (sutun, satir_sayisi) = boyut();
        let sinir = sutun.saturating_sub(bc + 2).max(8);
        let mut tampon: Vec<char> = Vec::new();
        let mut konum = 0usize;
        let mut gecmis_idx = self.gecmis.len();
        let mut taslak: Vec<char> = Vec::new();
        loop {
            let t = tus_bekle().await;
            let onceki = tampon.len();
            match t {
                Tus::SayfaYukari => {
                    ekran_islem(|e| e.kaydir(satir_sayisi as isize - 2));
                    continue;
                }
                Tus::SayfaAsagi => {
                    ekran_islem(|e| e.kaydir(-(satir_sayisi as isize - 2)));
                    continue;
                }
                _ => {
                    // başka her tuş: canlı görünüme dön
                    ekran_islem(|e| e.kaydir(-1_000_000));
                }
            }
            match t {
                Tus::Enter => {
                    yazdir!("\n");
                    return tampon.iter().collect();
                }
                Tus::Harf(c) => {
                    if tampon.len() < sinir {
                        tampon.insert(konum, c);
                        konum += 1;
                    }
                }
                Tus::Geri => {
                    if konum > 0 {
                        konum -= 1;
                        tampon.remove(konum);
                    }
                }
                Tus::Sil => {
                    if konum < tampon.len() {
                        tampon.remove(konum);
                    }
                }
                Tus::Sol => konum = konum.saturating_sub(1),
                Tus::Sag => konum = (konum + 1).min(tampon.len()),
                Tus::Basa => konum = 0,
                Tus::Sona => konum = tampon.len(),
                Tus::Esc => {
                    tampon.clear();
                    konum = 0;
                }
                Tus::Yukari => {
                    if gecmis_idx > 0 {
                        if gecmis_idx == self.gecmis.len() {
                            taslak = tampon.clone();
                        }
                        gecmis_idx -= 1;
                        tampon = self.gecmis[gecmis_idx].chars().take(sinir).collect();
                        konum = tampon.len();
                    }
                }
                Tus::Asagi => {
                    if gecmis_idx < self.gecmis.len() {
                        gecmis_idx += 1;
                        tampon = if gecmis_idx == self.gecmis.len() {
                            taslak.clone()
                        } else {
                            self.gecmis[gecmis_idx].chars().take(sinir).collect()
                        };
                        konum = tampon.len();
                    }
                }
                Tus::Tab => {
                    let onek: String = tampon.iter().collect();
                    if !onek.contains(' ') {
                        let eslesen: Vec<&&str> = KOMUTLAR.iter().filter(|k| k.starts_with(onek.as_str())).collect();
                        if eslesen.len() == 1 {
                            tampon = eslesen[0].chars().collect();
                            tampon.push(' ');
                            konum = tampon.len();
                        } else if eslesen.len() > 1 {
                            yazdir!("\n");
                            for k in eslesen {
                                yazdir!("{}  ", k);
                            }
                            yazdir!("\n\x01konsey\x02> ");
                            let yeni = ekran_islem(|e| e.imlec_konum()).unwrap_or((bc, br));
                            // istem yeni satıra taştı: konumları güncelle
                            return self.yeniden_baslat_satir(yeni, tampon.iter().collect()).await;
                        }
                    }
                }
                _ => {}
            }
            Self::satir_ciz(bc, br, &tampon, konum, onceki);
        }
    }

    /// Tab listesi sonrası istemi yeni konumda sürdürmek için basit yeniden başlatma.
    async fn yeniden_baslat_satir(&mut self, _yeni: (usize, usize), onek: String) -> String {
        // basit ve güvenli: önceki girdiyi geri yazdır ve normal okumaya devam et
        yazdir!("{}", onek);
        let (bc, br) = ekran_islem(|e| e.imlec_konum()).unwrap_or((0, 0));
        let mut tampon: Vec<char> = onek.chars().collect();
        let mut konum = tampon.len();
        let (sutun, _) = boyut();
        let sinir = sutun.saturating_sub(bc + 2).max(8);
        let _ = (bc, br);
        let bc0 = bc - tampon.len().min(bc);
        loop {
            let t = tus_bekle().await;
            let onceki = tampon.len();
            match t {
                Tus::Enter => {
                    yazdir!("\n");
                    return tampon.iter().collect();
                }
                Tus::Harf(c) if tampon.len() < sinir => {
                    tampon.insert(konum, c);
                    konum += 1;
                }
                Tus::Geri if konum > 0 => {
                    konum -= 1;
                    tampon.remove(konum);
                }
                Tus::Esc => {
                    tampon.clear();
                    konum = 0;
                }
                _ => continue,
            }
            Self::satir_ciz(bc0, br, &tampon, konum, onceki);
        }
    }

    // ---------------------------------------------------------------- komutlar

    async fn komut(&mut self, satir: &str) {
        let (ad, arg) = match satir.split_once(char::is_whitespace) {
            Some((a, r)) => (a, r.trim()),
            None => (satir, ""),
        };
        match ad {
            "yardim" | "yardım" | "?" => Self::yardim(),
            "temizle" => yazdir!("\x0c"),
            "surum" | "sürüm" => Self::surum(),
            "bellek" => Self::bellek(),
            "zaman" => Self::zaman(),
            "ag" | "ağ" => Self::ag(),
            "pci" => Self::pci(),
            "acilis" | "açılış" => Self::acilis(),
            "baglan" | "bağlan" => self.baglan().await,
            "tor" => Self::tor_durum(),
            "ip" => self.ip().await,
            "getir" => {
                if arg.is_empty() {
                    uyari("kullanım: getir <adres>   örnek: getir check.torproject.org/api/ip");
                } else {
                    self.sayfa_getir(arg).await;
                }
            }
            "ac" | "aç" => self.ac(arg).await,
            "ara" => self.ara(arg).await,
            "form" => self.formlar_listele(),
            "gonder" | "gönder" => self.gonder(arg).await,
            "cerezler" | "çerezler" => Self::cerezler(arg),
            "yenikimlik" => {
                crate::tarayici::yeni_kimlik();
                yazdirln!("Yeni kimlik: çerezler, saklı devreler ve tarayıcı geçmişi silindi.");
            }
            "baglantilar" | "bağlantılar" => self.baglantilar(),
            "sinama" | "sınama" => self.sinama().await,
            "filtre" => crate::ag_sinamasi().await,
            "yenidenbaslat" | "yenidenbaşlat" => Self::yeniden_baslat(),
            "kapat" => Self::kapat(),
            _ => hata(&format!("bilinmeyen komut: {} ('yardim' yazın)", ad)),
        }
    }

    fn yardim() {
        yazdirln!("\x01Komutlar\x02 (Tab tamamlar, yukarı/aşağı ok geçmiş, PgUp/PgDn geri kaydırır):");
        for (k, a) in YARDIM {
            yazdirln!("  \x01{:<14}\x02 {}", k, a);
        }
        yazdirln!("Sayfa görüntüleyicide: boşluk/PgDn ileri, b/PgUp geri, ok tuşları satır, g/G baş/son, q çık.");
    }

    fn surum() {
        let (g, y, _, _, bicim, olcek) = ekran_islem(|e| e.ozet()).unwrap_or((0, 0, 0, 0, "?", 1));
        yazdirln!("KonseyOS {} (Rust, sıfırdan; araştırma sürümü)", env!("CARGO_PKG_VERSION"));
        yazdirln!("Ekran: {}x{} {} (yazı ölçeği {}x); klavye: Türkçe Q", g, y, bicim, olcek);
        yazdirln!("Ağ: virtio-net + smoltcp; Tor: ntor, 3 atlamalı devre, imzalı uzlaşı; HTTPS: web kipi TLS 1.2/1.3");
        yazdirln!("\x03Sınırlar: gerçek donanımda yalnızca Fujitsu E751 denendi, kripto denetlenmedi, TLS parmak izi Tor Browser'a benzemiyor.\x02");
    }

    fn bellek() {
        let (kul, bos) = crate::bellek::yigin_kullanim();
        yazdirln!("Çekirdek yığını: {} KiB kullanımda, {} KiB boş (toplam {} KiB)", kul / 1024, bos / 1024, (kul + bos) / 1024);
        yazdirln!("Serbest bırakılan bellek sıfırlanır; kapat/yenidenbaslat bilinen gizli verileri siler (tam RAM silme DEĞİL).");
    }

    fn zaman() {
        yazdirln!("Donanım saati (RTC, güvenilmez): {}", zaman::tarih_yaz(zaman::simdi_unix()));
        match zaman::guvenilir_simdi() {
            Some(t) => yazdirln!("Güvenilir saat (imzalı uzlaşıdan): {}", zaman::tarih_yaz(t)),
            None => yazdirln!("Güvenilir saat: yok (önce 'baglan')"),
        }
    }

    fn ag() {
        match tcpip::adres() {
            Some(a) => yazdirln!("IPv4 adresi: {} (DHCP)", a),
            None => yazdirln!("IPv4 adresi: yok (DHCP bekleniyor ya da ağ kapalı)"),
        }
        if let Some(m) = tcpip::mac() {
            yazdirln!("MAC (her açılışta rastgele): {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}", m[0], m[1], m[2], m[3], m[4], m[5]);
        }
        for s in tcpip::ag_tanilama().lines() {
            yazdirln!("{}", s);
        }
        let (g, d) = (cikis::GECEN.load(core::sync::atomic::Ordering::Relaxed), cikis::DUSEN.load(core::sync::atomic::Ordering::Relaxed));
        yazdirln!("Çıkış filtresi: {} çerçeve geçti, {} düşürüldü ({})", g, d, cikis::dusme_ozeti());
    }

    fn pci() {
        let tum = pci::tara();
        yazdirln!("PCI aygıtları ({}):", tum.len());
        for a in tum.iter().filter(|a| a.sinif != 0x06) {
            yazdirln!(
                "  {:02x}:{:02x}.{} {:04x}:{:04x} {}",
                a.yol, a.aygit, a.islev, a.satici, a.urun, crate::tanilama::sinif_adi(a.sinif, a.alt_sinif, a.arayuz)
            );
        }
    }

    fn acilis() {
        let m = crate::ACILIS.lock().metin();
        for s in m.lines() {
            yazdirln!("{}", s);
        }
    }

    fn tor_durum() {
        match TOR.lock().clone() {
            None => yazdirln!("Tor: bağlı değil. 'baglan' yazın."),
            Some(o) => {
                yazdirln!("Tor: BAĞLI (imzalı uzlaşı doğrulandı)");
                yazdirln!("  {}/9 otorite imzası geçerli, {} röle", o.uzlasi.gecerli_imza, o.uzlasi.roleler.len());
                yazdirln!(
                    "  uzlaşı geçerlilik: {} .. {}",
                    zaman::tarih_yaz(o.uzlasi.gecerli_baslangic),
                    zaman::tarih_yaz(o.uzlasi.gecerlilik_sonu)
                );
                let girisler = tor_dizin::giris_listesi();
                if girisler.is_empty() {
                    yazdirln!("  giriş rölesi: henüz seçilmedi (ilk bağlantıda seçilir, oturum boyunca sabit kalır)");
                }
                for r in girisler {
                    if let Some(i) = o.uzlasi.dizin_bul(&r) {
                        let ip = o.uzlasi.roleler[i].ip;
                        yazdirln!("  giriş rölesi (oturum boyunca sabit): {}.{}.{}.{}:{}", ip[0], ip[1], ip[2], ip[3], o.uzlasi.roleler[i].orport);
                    }
                }
            }
        }
    }

    async fn baglan(&mut self) {
        if !self.ag_acik {
            hata("ağ kapalı");
            return;
        }
        if TOR.lock().is_some() {
            yazdirln!("Zaten bağlı. (yeniden bağlanmak için yenidenbaslat)");
            return;
        }
        BAGLANIYOR.store(true, core::sync::atomic::Ordering::Relaxed);
        let _bekci = BaglaniyorBekci;
        yazdirln!("DHCP bekleniyor...");
        match tcpip::adres_bekle(20_000).await {
            Ok(a) => yazdirln!("Adres: {}", a),
            Err(e) => {
                hata(&format!("adres alınamadı: {:?}", e));
                return;
            }
        }
        yazdirln!("\x01Tor dizin otoriteleri ve imzalı uzlaşı doğrulanıyor (~1 dk, 3,5 MB iniyor)...\x02");
        let _ag = crate::tarayici::ag_kilidi().await;
        match tor_dizin::onyukle().await {
            Ok(mut o) => {
                o.uzlasi_metni = String::new(); // 3,5 MB'lık ham metne artık gerek yok
                o.sertifika_metni = String::new();
                *TOR.lock() = Some(Arc::new(o));
                yazdirln!("\x01Tor'a bağlandı.\x02 Deneyin: ip   |   getir example.com");
            }
            Err(e) => hata(&format!("açılış başarısız (güvensiz veri KULLANILMADI): {}", e)),
        }
    }

    fn tor_al() -> Option<Arc<Onyukleme>> {
        let o = TOR.lock().clone();
        if o.is_none() {
            uyari("Önce 'baglan' ile Tor'a bağlanın.");
        }
        o
    }

    async fn ip(&mut self) {
        let Some(o) = Self::tor_al() else { return };
        yazdirln!("Tor üzerinden sorgulanıyor (yeni devre, ~10 sn)...");
        let yanit = {
            let _ag = crate::tarayici::ag_kilidi().await;
            tor_https::getir_yonlendirmeli(&o, "https://check.torproject.org/api/ip").await
        };
        match yanit {
            Ok((y, _)) => {
                let g = String::from_utf8_lossy(&y.govde).into_owned();
                let tor = g.contains("\"IsTor\":true");
                let ip = g.split("\"IP\":\"").nth(1).and_then(|r| r.split('"').next()).unwrap_or("?");
                yazdirln!("Görünen IP adresi: \x01{}\x02", ip);
                if tor {
                    yazdirln!("Tor ağı: \x01evet\x02 (check.torproject.org doğruladı)");
                } else {
                    uyari("Tor ağı: HAYIR (beklenmedik! trafik Tor çıkışından görünmüyor)");
                }
            }
            Err(e) => hata(&e),
        }
    }

    fn baglantilar(&self) {
        match &self.son {
            Some(s) if !s.baglantilar.is_empty() => {
                for (i, b) in s.baglantilar.iter().enumerate() {
                    yazdirln!("  [{}] {}", i + 1, b);
                }
            }
            _ => yazdirln!("Gösterilecek bağlantı yok."),
        }
    }

    async fn ac(&mut self, arg: &str) {
        let Ok(n) = arg.parse::<usize>() else {
            uyari("kullanım: ac <bağlantı numarası>   (numaralar için 'baglantilar')");
            return;
        };
        let url = match &self.son {
            Some(s) if n >= 1 && n <= s.baglantilar.len() => s.baglantilar[n - 1].clone(),
            _ => {
                hata("böyle bir bağlantı yok");
                return;
            }
        };
        self.sayfa_getir(&url).await;
    }

    async fn sinama(&mut self) {
        let Some(o) = Self::tor_al() else { return };
        yazdirln!("HTTPS sınamaları başlıyor (yaklaşık 3 dakika; çıktı [görev D] ile başlar)...");
        let _ag = crate::tarayici::ag_kilidi().await;
        crate::https_sinamalari(&o).await;
    }

    fn yeniden_baslat() {
        yazdirln!("Bilinen gizli veriler siliniyor, sonra yeniden başlatılacak...");
        crate::guc::yeniden_baslat();
    }

    fn kapat() {
        yazdirln!("Bilinen gizli veriler siliniyor, sonra ACPI ile kapatılacak...");
        crate::guc::kapat();
    }

    // ---------------------------------------------------------------- web

    async fn sayfa_getir(&mut self, girdi: &str) {
        let Some(o) = Self::tor_al() else { return };
        let (host, port, _) = match html::url_ayristir(girdi) {
            Some(x) => x,
            None => {
                hata(&format!("geçersiz adres: {}", girdi));
                return;
            }
        };
        if girdi.to_ascii_lowercase().starts_with("http://") {
            uyari("http:// desteklenmez; https:// olarak denenecek.");
        }
        let tam = if girdi.contains("://") { String::from(girdi) } else { format!("https://{}", girdi) };
        yazdirln!("getiriliyor: {}{} (Tor, yeni devre ~10 sn)...", host, if port == 443 { String::new() } else { format!(":{}", port) });
        let yanit = {
            let _ag = crate::tarayici::ag_kilidi().await;
            crate::tor_akis::kimlikle(tor_https::getir_yonlendirmeli(&o, &tam)).await
        };
        let Some(yanit) = yanit else { return uyari("yeni kimlik istendi: istek iptal edildi") };
        match yanit {
            Ok((y, son_url)) => self.yanit_goster(y, son_url).await,
            Err(e) => hata(&e),
        }
    }

    /// `ara <terim>`: DuckDuckGo'nun JavaScript'siz HTML sürümünü Tor üzerinden sorgular.
    async fn ara(&mut self, terim: &str) {
        if terim.is_empty() {
            uyari("kullanım: ara <aranacak metin>");
            return;
        }
        let Some(o) = Self::tor_al() else { return };
        yazdirln!("DuckDuckGo'da aranıyor: {} (Tor, ~15 sn)...", terim);
        // GET isteklerini bot doğrulamasıyla (HTTP 202) reddediyor; formun kendi yöntemi olan POST kabul ediliyor
        let govde = format!("q={}", html::url_kodla(terim)).into_bytes();
        let yanit = {
            let _ag = crate::tarayici::ag_kilidi().await;
            crate::tor_akis::kimlikle(tor_https::istek_yonlendirmeli(&o, "https://html.duckduckgo.com/html/", "POST", Some(govde))).await
        };
        let Some(yanit) = yanit else { return uyari("yeni kimlik istendi: istek iptal edildi") };
        match yanit {
            Ok((y, son_url)) => self.yanit_goster(y, son_url).await,
            Err(e) => hata(&e),
        }
    }

    fn formlar_listele(&self) {
        match &self.son {
            Some(s) if !s.formlar.is_empty() => {
                for (i, f) in s.formlar.iter().enumerate() {
                    yazdirln!("\x01Form {}\x02: {} {}", i + 1, f.metot.to_ascii_uppercase(), f.action);
                    for (ad, deger, doldur) in &f.alanlar {
                        if *doldur {
                            yazdirln!("   alan   {} = \"{}\"   (doldurulur)", ad, deger);
                        } else {
                            yazdirln!("   gizli  {} = \"{}\"", ad, deger);
                        }
                    }
                }
                yazdirln!("Göndermek için: gonder <n> <metin>   (ilk alana metni yazar)   ya da   gonder <n> ad=değer;ad2=değer2");
            }
            _ => yazdirln!("Son sayfada form yok."),
        }
    }

    /// `gonder <n> <metin | ad=değer;...>`: formu doldurup (GET/POST) Tor üzerinden gönderir.
    async fn gonder(&mut self, arg: &str) {
        let Some(o) = Self::tor_al() else { return };
        let (n_metin, geri) = match arg.split_once(char::is_whitespace) {
            Some((a, b)) => (a, b.trim()),
            None => (arg, ""),
        };
        let Ok(n) = n_metin.parse::<usize>() else {
            uyari("kullanım: gonder <form no> <metin>   (formlar için 'form')");
            return;
        };
        let (action, metot, alanlar) = match self.son.as_ref().and_then(|s| s.formlar.get(n.wrapping_sub(1))) {
            Some(f) => (f.action.clone(), f.metot.clone(), f.alanlar.clone()),
            None => {
                hata("böyle bir form yok");
                return;
            }
        };
        // kullanıcı girdisi: "ad=değer;ad2=değer2" ya da tek metin (ilk doldurulur alana)
        let acik = geri.contains('=') && alanlar.iter().any(|(ad, _, d)| *d && geri.split(';').any(|p| p.split_once('=').map_or(false, |(a, _)| a.trim() == ad)));
        let mut govde = String::new();
        let mut ilk_doldurulur_atandi = false;
        for (ad, varsayilan, doldur) in &alanlar {
            let mut deger = varsayilan.clone();
            if *doldur {
                if acik {
                    if let Some(v) = geri.split(';').find_map(|p| p.split_once('=').filter(|(a, _)| a.trim() == ad).map(|(_, v)| v)) {
                        deger = String::from(v);
                    }
                } else if !ilk_doldurulur_atandi && !geri.is_empty() {
                    deger = String::from(geri);
                    ilk_doldurulur_atandi = true;
                }
            }
            if !govde.is_empty() {
                govde.push('&');
            }
            govde.push_str(&format!("{}={}", html::url_kodla(ad), html::url_kodla(&deger)));
        }
        yazdirln!("{} gönderiliyor: {} (Tor, ~10 sn)...", metot.to_ascii_uppercase(), action);
        let ag = crate::tarayici::ag_kilidi().await;
        let is = async {
            if metot == "post" {
            tor_https::istek_yonlendirmeli(&o, &action, "POST", Some(govde.into_bytes())).await
        } else {
            let ayrac = if action.contains('?') { '&' } else { '?' };
            tor_https::getir_yonlendirmeli(&o, &format!("{}{}{}", action, ayrac, govde)).await
            }
        };
        let sonuc = crate::tor_akis::kimlikle(is).await;
        drop(ag);
        let Some(sonuc) = sonuc else { return uyari("yeni kimlik istendi: istek iptal edildi") };
        match sonuc {
            Ok((y, son_url)) => self.yanit_goster(y, son_url).await,
            Err(e) => hata(&e),
        }
    }

    fn cerezler(arg: &str) {
        if arg == "sil" {
            tor_https::cerezleri_sil();
            yazdirln!("Tüm çerezler silindi.");
            return;
        }
        let ozet = tor_https::cerez_ozeti();
        if ozet.is_empty() {
            yazdirln!("Çerez yok. (Çerezler yalnızca RAM'dedir, yeniden başlatınca silinir; 'cerezler sil' hepsini siler.)");
        }
        for (h, n) in ozet {
            yazdirln!("  {:<40} {} çerez", h, n);
        }
    }

    /// Bir yanıtı metne çevirip sayfa görüntüleyicide gösterir; bağlantıları ve formları kaydeder.
    async fn yanit_goster(&mut self, y: tor_https::Yanit, son_url: String) {
        let (host, _, yol) = html::url_ayristir(&son_url).unwrap_or((String::new(), 443, String::from("/")));
        let ct = String::from(y.baslik("content-type").unwrap_or(""));
        let (sutun, _) = boyut();
        let metin = html::metin_coz(&y.govde, &ct);
        let html_mi = ct.to_ascii_lowercase().contains("html") || (ct.is_empty() && metin.trim_start().starts_with('<'));
        let metin_mi = html_mi || ct.to_ascii_lowercase().starts_with("text/") || ct.contains("json") || ct.contains("xml") || ct.is_empty();
        if !metin_mi {
            uyari(&format!("{} içerik türü gösterilemez ({} bayt). Yalnızca metin/HTML gösterilir.", ct, y.govde.len()));
            return;
        }
        let kod = y.durum_kodu();
        let (baslik, mut satirlar, baglantilar, formlar) = if html_mi {
            let s = html::metne_cevir(&metin, sutun.saturating_sub(2), Some((&host, &yol)));
            // arama motoru yönlendirme bağlantıları gerçek hedefe çevrilir
            let bag: Vec<String> = s.baglantilar.iter().map(|b| html::yonlendirme_coz(b)).collect();
            (s.baslik, s.satirlar, bag, s.formlar)
        } else {
            let mut v = Vec::new();
            for l in metin.lines() {
                let l = l.trim_end_matches('\r');
                if l.chars().count() <= sutun.saturating_sub(2) {
                    v.push(String::from(l));
                } else {
                    let chars: Vec<char> = l.chars().collect();
                    for p in chars.chunks(sutun.saturating_sub(2).max(10)) {
                        v.push(p.iter().collect());
                    }
                }
            }
            (String::new(), v, Vec::new(), Vec::new())
        };
        if satirlar.is_empty() {
            satirlar.push(String::from("(boş sayfa)"));
        }
        if !baglantilar.is_empty() {
            satirlar.push(String::new());
            satirlar.push(String::from("-- Bağlantılar (ac <n>) --"));
            for (i, b) in baglantilar.iter().enumerate() {
                satirlar.push(format!("[{}] {}", i + 1, b));
            }
        }
        let n_baglanti = baglantilar.len();
        let n_form = formlar.len();
        self.son = Some(SonSayfa { baglantilar, formlar });
        let ust = if baslik.is_empty() { son_url.clone() } else { format!("{} - {}", baslik, son_url) };
        let durum_notu = if kod != 200 { format!(" [HTTP {}]", kod) } else { String::new() };
        sayfa_goster(&format!("{}{}", ust, durum_notu), &satirlar).await;
        yazdir!("\x0c");
        yazdirln!("Sayfa kapatıldı: {}{}", son_url, durum_notu);
        if n_baglanti > 0 {
            yazdirln!("{} bağlantı var: 'baglantilar' listeler, 'ac <n>' açar.", n_baglanti);
        }
        if n_form > 0 {
            yazdirln!("{} form var: 'form' listeler, 'gonder <n> <metin>' gönderir.", n_form);
        }
    }
}

fn son_yol(url: &str) -> String {
    html::url_ayristir(url).map(|(_, _, y)| y).unwrap_or_else(|| String::from("/"))
}

/// Tam ekran sayfa görüntüleyici.
async fn sayfa_goster(baslik: &str, satirlar: &[String]) {
    let (sutun, satir_sayisi) = boyut();
    let govde_satir = satir_sayisi.saturating_sub(2).max(3);
    let en_ust_max = satirlar.len().saturating_sub(govde_satir);
    let mut ust = 0usize;
    let mut yeniden = true;
    loop {
        if yeniden {
            yazdir!("\x0c");
            let b: String = baslik.chars().take(sutun.saturating_sub(1)).collect();
            yazdir!("\x01{}\x02\n", b);
            for i in 0..govde_satir {
                match satirlar.get(ust + i) {
                    Some(s) => {
                        let s: String = s.chars().take(sutun.saturating_sub(1)).collect();
                        yazdir!("{}\n", s);
                    }
                    None => yazdir!("~\n"),
                }
            }
            let yuzde = if satirlar.len() <= govde_satir { 100 } else { (ust * 100 / en_ust_max.max(1)).min(100) };
            yazdir!("\x03satır {}-{}/{} (%{})  boşluk/PgDn ileri, b/PgUp geri, ok satır, g/G baş/son, q çık\x02", ust + 1, (ust + govde_satir).min(satirlar.len()), satirlar.len(), yuzde);
            yeniden = false;
        }
        let eski = ust;
        match tus_bekle().await {
            Tus::Harf('q') | Tus::Harf('Q') | Tus::Esc => return,
            Tus::Harf(' ') | Tus::SayfaAsagi | Tus::Harf('f') => ust = (ust + govde_satir.saturating_sub(1)).min(en_ust_max),
            Tus::Harf('b') | Tus::SayfaYukari => ust = ust.saturating_sub(govde_satir.saturating_sub(1)),
            Tus::Asagi | Tus::Enter | Tus::Harf('j') => ust = (ust + 1).min(en_ust_max),
            Tus::Yukari | Tus::Harf('k') => ust = ust.saturating_sub(1),
            Tus::Basa | Tus::Harf('g') => ust = 0,
            Tus::Sona | Tus::Harf('G') => ust = en_ust_max,
            _ => {}
        }
        if ust != eski {
            yeniden = true;
        }
    }
}
