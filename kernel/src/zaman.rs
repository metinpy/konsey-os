//! Donanım saati (CMOS RTC) ve tarih hesapları.
//!
//! UYARI: RTC GÜVENİLİR DEĞİLDİR (pil, yerel saat/UTC karışıklığı, saldırgan fiziksel erişimi). Yalnızca
//! "imzalı uzlaşı bir günden fazla eski/ileri mi" kaba denetimi ve sertifika süre denetimi için kullanılır.
//! Saat ağa SIZDIRILMAZ (Tor NETINFO'da 0 gönderilir).
use x86_64::instructions::port::Port;

fn cmos_oku(yazmac: u8) -> u8 {
    let mut dizin: Port<u8> = Port::new(0x70);
    let mut veri: Port<u8> = Port::new(0x71);
    unsafe {
        dizin.write(yazmac); // bit 7 = 0: NMI açık kalır
        veri.read()
    }
}

fn guncelleniyor() -> bool {
    cmos_oku(0x0A) & 0x80 != 0
}

fn bcd(b: u8) -> u8 {
    (b & 0x0F) + (b >> 4) * 10
}

/// (yıl, ay, gün, saat, dakika, saniye); ardışık iki okuma uyuşana kadar tekrarlar.
fn rtc_oku() -> (u32, u32, u32, u32, u32, u32) {
    let oku = || {
        while guncelleniyor() {}
        let b = cmos_oku(0x0B);
        let ikili = b & 0x04 != 0;
        let saat24 = b & 0x02 != 0;
        let mut sn = cmos_oku(0x00);
        let mut dk = cmos_oku(0x02);
        let mut sa = cmos_oku(0x04);
        let mut gun = cmos_oku(0x07);
        let mut ay = cmos_oku(0x08);
        let mut yil = cmos_oku(0x09);
        let pm = !saat24 && sa & 0x80 != 0;
        sa &= 0x7F;
        if !ikili {
            sn = bcd(sn);
            dk = bcd(dk);
            sa = bcd(sa);
            gun = bcd(gun);
            ay = bcd(ay);
            yil = bcd(yil);
        }
        let mut sa = sa as u32;
        if !saat24 {
            sa %= 12;
            if pm {
                sa += 12;
            }
        }
        (2000 + yil as u32, ay as u32, gun as u32, sa, dk as u32, sn as u32)
    };
    loop {
        let a = oku();
        let b = oku();
        if a == b {
            return a;
        }
    }
}

/// Gregoryen takvimden gün sayısı (1970-01-01'den).
pub fn gun_sayisi(yil: i64, ay: i64, gun: i64) -> i64 {
    let y = if ay <= 2 { yil - 1 } else { yil };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if ay > 2 { ay - 3 } else { ay + 9 }) + 2) / 5 + gun - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn unix_zaman(yil: u32, ay: u32, gun: u32, sa: u32, dk: u32, sn: u32) -> u64 {
    (gun_sayisi(yil as i64, ay as i64, gun as i64) * 86400 + sa as i64 * 3600 + dk as i64 * 60 + sn as i64) as u64
}

/// "2026-12-11 19:00:00" biçimini ayrıştırır (UTC).
pub fn tarih_ayristir(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() != 19 || b[4] != b'-' || b[7] != b'-' || b[10] != b' ' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let n = |a: usize, z: usize| s.get(a..z)?.parse::<u32>().ok();
    let (yil, ay, gun, sa, dk, sn) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    if !(1..=12).contains(&ay) || !(1..=31).contains(&gun) || sa > 23 || dk > 59 || sn > 60 {
        return None;
    }
    Some(unix_zaman(yil, ay, gun, sa, dk, sn))
}

/// RTC'ye göre şimdiki Unix zamanı (UTC varsayılır).
pub fn simdi_unix() -> u64 {
    let (y, a, g, sa, dk, sn) = rtc_oku();
    unix_zaman(y, a, g, sa, dk, sn)
}

// ---- güvenilir zaman: imzası doğrulanmış uzlaşının geçerlilik penceresi + monoton tik (RTC'ye güvenmez)

static GUV_TABAN_UNIX: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static GUV_TABAN_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// İmzası doğrulanmış uzlaşıdan sonra çağrılır: `unix`, uzlaşının geçerlilik penceresine sıkıştırılmış zamandır.
/// Bundan sonra zaman, çekirdeğin monoton sayacıyla ilerler. TLS sertifika süreleri bu saate göre denetlenir.
pub fn guvenilir_ayarla(unix: u64) {
    use core::sync::atomic::Ordering::SeqCst;
    GUV_TABAN_MS.store(crate::gorev::simdi_ms(), SeqCst);
    GUV_TABAN_UNIX.store(unix, SeqCst);
}

/// Güvenilir saat ayarlanmadıysa None (web sertifikaları o zaman REDDEDİLİR: fail-closed).
pub fn guvenilir_simdi() -> Option<u64> {
    use core::sync::atomic::Ordering::SeqCst;
    let taban = GUV_TABAN_UNIX.load(SeqCst);
    if taban == 0 {
        return None;
    }
    Some(taban + (crate::gorev::simdi_ms() - GUV_TABAN_MS.load(SeqCst)) / 1000)
}

/// Unix zamanını "YYYY-AA-GG SS:DD:SS UTC" olarak yazar.
pub fn tarih_yaz(unix: u64) -> alloc::string::String {
    let gun = (unix / 86400) as i64;
    let sn = unix % 86400;
    let z = gun + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    alloc::format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC", y, m, d, sn / 3600, sn % 3600 / 60, sn % 60)
}

/// Kendi kendini sınama: bilinen tarihler.
pub fn sinama() -> bool {
    unix_zaman(1970, 1, 1, 0, 0, 0) == 0
        && unix_zaman(2000, 3, 1, 0, 0, 0) == 951_868_800
        && tarih_ayristir("2026-12-11 00:00:00") == Some(1_796_947_200)
        && tarih_ayristir("2026-13-11 00:00:00").is_none()
        && tarih_yaz(1_796_947_200) == "2026-12-11 00:00:00 UTC"
}
