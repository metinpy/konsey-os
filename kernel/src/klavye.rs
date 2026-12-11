//! Klavye: Türkçe Q düzeni ve tuş olayları. PS/2 kesme işleyicisi `pc-keyboard` ile tarama kodlarını çözer; burada
//! fiziksel tuş -> karakter eşlemesi Türkçe Q'ya göre yapılır (ı/İ, ğ, ü, ş, ö, ç, AltGr simgeleri).
//! Türkçe Q'da "I" tuşu ı/I, "İ" tuşu (ABD düzeninde ' tuşu) i/İ üretir; büyük harf dönüşümü buna göre yapılır.
use pc_keyboard::{layouts, DecodedKey, HandleControl, KeyCode, KeyboardLayout, Modifiers, PhysicalKeyboard};

/// Kabuğun gördüğü tuş olayı.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tus {
    Harf(char),
    Enter,
    Geri,
    Sil,
    Tab,
    Esc,
    Sol,
    Sag,
    Yukari,
    Asagi,
    SayfaYukari,
    SayfaAsagi,
    Basa,
    Sona,
}

pub struct TurkceQ;

fn harf(kucuk: char, buyuk: bool) -> DecodedKey {
    // Türkçe'ye özgü büyük/küçük eşleri doğrudan verilir; geri kalanı ASCII
    let c = if buyuk {
        match kucuk {
            'ı' => 'I',
            'i' => 'İ',
            'ğ' => 'Ğ',
            'ü' => 'Ü',
            'ş' => 'Ş',
            'ö' => 'Ö',
            'ç' => 'Ç',
            x => x.to_ascii_uppercase(),
        }
    } else {
        kucuk
    };
    DecodedKey::Unicode(c)
}

impl KeyboardLayout for TurkceQ {
    fn map_keycode(&self, keycode: KeyCode, m: &Modifiers, handle_ctrl: HandleControl) -> DecodedKey {
        use KeyCode::*;
        let shift = m.lshift || m.rshift;
        let altgr = m.ralt;
        // Caps Lock yalnızca harfleri büyütür
        let harf_buyuk = shift ^ m.capslock;
        // rakam/noktalama satırı için: (normal, shift, altgr)
        let simge = |n: char, s: char, a: Option<char>| -> DecodedKey {
            if altgr {
                if let Some(a) = a {
                    return DecodedKey::Unicode(a);
                }
            }
            DecodedKey::Unicode(if shift { s } else { n })
        };
        match keycode {
            // --- harf tuşları (Türkçe Q)
            Q if altgr => DecodedKey::Unicode('@'),
            Q => harf('q', harf_buyuk),
            W => harf('w', harf_buyuk),
            E => harf('e', harf_buyuk),
            R => harf('r', harf_buyuk),
            T => harf('t', harf_buyuk),
            Y => harf('y', harf_buyuk),
            U => harf('u', harf_buyuk),
            I => harf('ı', harf_buyuk), // ABD "I" tuşu = Türkçe ı / I
            O => harf('o', harf_buyuk),
            P => harf('p', harf_buyuk),
            A => harf('a', harf_buyuk),
            S => harf('s', harf_buyuk),
            D => harf('d', harf_buyuk),
            F => harf('f', harf_buyuk),
            G => harf('g', harf_buyuk),
            H => harf('h', harf_buyuk),
            J => harf('j', harf_buyuk),
            K => harf('k', harf_buyuk),
            L => harf('l', harf_buyuk),
            Z => harf('z', harf_buyuk),
            X => harf('x', harf_buyuk),
            C => harf('c', harf_buyuk),
            V => harf('v', harf_buyuk),
            B => harf('b', harf_buyuk),
            N => harf('n', harf_buyuk),
            M => harf('m', harf_buyuk),
            // --- Türkçe harfler (ABD düzenindeki noktalama tuşları)
            Oem4 => harf('ğ', harf_buyuk),
            Oem6 if altgr => DecodedKey::Unicode('~'),
            Oem6 => harf('ü', harf_buyuk),
            Oem1 => harf('ş', harf_buyuk),
            Oem3 => harf('i', harf_buyuk), // ABD ' tuşu = Türkçe i / İ
            OemComma => harf('ö', harf_buyuk),
            OemPeriod => harf('ç', harf_buyuk),
            // --- rakam satırı
            Oem8 => simge('"', 'é', None),
            Key1 => simge('1', '!', None),
            Key2 => simge('2', '\'', Some('@')),
            Key3 => simge('3', '^', Some('#')),
            Key4 => simge('4', '+', Some('$')),
            Key5 => simge('5', '%', None),
            Key6 => simge('6', '&', None),
            Key7 => simge('7', '/', Some('{')),
            Key8 => simge('8', '(', Some('[')),
            Key9 => simge('9', ')', Some(']')),
            Key0 => simge('0', '=', Some('}')),
            OemMinus => simge('*', '?', Some('\\')),
            OemPlus => simge('-', '_', Some('|')),
            // --- diğer noktalama
            Oem7 => simge(',', ';', None),
            Oem2 => simge('.', ':', None),
            Oem5 => simge('<', '>', Some('|')),
            // geri kalan her şey (boşluk, Enter, ok tuşları, sayısal tuş takımı...) ABD düzeniyle aynı
            _ => layouts::Us104Key.map_keycode(keycode, m, handle_ctrl),
        }
    }

    fn get_physical(&self) -> PhysicalKeyboard {
        PhysicalKeyboard::Iso
    }
}

/// Çözülmüş tuşu kabuk olayına çevirir.
pub fn tus_cevir(k: DecodedKey) -> Option<Tus> {
    match k {
        DecodedKey::Unicode('\n') | DecodedKey::Unicode('\r') => Some(Tus::Enter),
        DecodedKey::Unicode('\x08') => Some(Tus::Geri),
        DecodedKey::Unicode('\x7f') => Some(Tus::Sil),
        DecodedKey::Unicode('\t') => Some(Tus::Tab),
        DecodedKey::Unicode('\x1b') => Some(Tus::Esc),
        DecodedKey::Unicode(c) if !c.is_control() => Some(Tus::Harf(c)),
        DecodedKey::Unicode(_) => None,
        DecodedKey::RawKey(k) => match k {
            KeyCode::ArrowLeft => Some(Tus::Sol),
            KeyCode::ArrowRight => Some(Tus::Sag),
            KeyCode::ArrowUp => Some(Tus::Yukari),
            KeyCode::ArrowDown => Some(Tus::Asagi),
            KeyCode::PageUp => Some(Tus::SayfaYukari),
            KeyCode::PageDown => Some(Tus::SayfaAsagi),
            KeyCode::Home => Some(Tus::Basa),
            KeyCode::End => Some(Tus::Sona),
            KeyCode::Delete => Some(Tus::Sil),
            _ => None,
        },
    }
}

/// Açılış sınaması: Türkçe Q eşlemesi doğru mu?
pub fn sinama() -> bool {
    let k = Modifiers {
        lshift: false, rshift: false, lctrl: false, rctrl: false, numlock: false, capslock: false,
        lalt: false, ralt: false, rctrl2: false,
    };
    let s = Modifiers { lshift: true, ..k };
    let g = Modifiers { ralt: true, ..k };
    let c = Modifiers { capslock: true, ..k };
    let al = |kc, m: &Modifiers| match TurkceQ.map_keycode(kc, m, HandleControl::Ignore) {
        DecodedKey::Unicode(c) => c,
        DecodedKey::RawKey(_) => '\0',
    };
    al(KeyCode::I, &k) == 'ı'
        && al(KeyCode::I, &s) == 'I'
        && al(KeyCode::Oem3, &k) == 'i'
        && al(KeyCode::Oem3, &s) == 'İ'
        && al(KeyCode::Oem4, &k) == 'ğ'
        && al(KeyCode::Oem4, &s) == 'Ğ'
        && al(KeyCode::Oem1, &k) == 'ş'
        && al(KeyCode::OemComma, &k) == 'ö'
        && al(KeyCode::OemPeriod, &s) == 'Ç'
        && al(KeyCode::Oem6, &k) == 'ü'
        && al(KeyCode::Oem2, &k) == '.'
        && al(KeyCode::Oem2, &s) == ':'
        && al(KeyCode::Key7, &s) == '/'
        && al(KeyCode::Key0, &s) == '='
        && al(KeyCode::OemMinus, &s) == '?'
        && al(KeyCode::OemPlus, &k) == '-'
        && al(KeyCode::Q, &g) == '@'
        && al(KeyCode::Key3, &g) == '#'
        && al(KeyCode::A, &c) == 'A'
        && al(KeyCode::A, &Modifiers { lshift: true, capslock: true, ..k }) == 'a'
        && al(KeyCode::Spacebar, &k) == ' '
}
