# rusty_aac 2.3.0 -> vendor/aac: yalnızca çözücü, no_std. Her çalıştırmada baştan üretir.
import os, re, shutil, glob
kaynak = glob.glob(os.path.expanduser('~/.cargo/registry/src/index.crates.io-*/rusty_aac-2.3.0'))[0]
hedef = os.path.expanduser('~/konsey-os/vendor/aac')
shutil.rmtree(hedef, ignore_errors=True)
shutil.copytree(kaynak + '/src', hedef + '/src')
shutil.copy(kaynak + '/LICENSE', hedef + '/LICENSE')
os.chdir(hedef)
shutil.rmtree('src/lab'); os.remove('src/encode.rs'); os.remove('src/latm.rs'); os.remove('src/prof.rs')

open('Cargo.toml','w').write('''[package]
# rusty_aac 2.3.0'ın (Apache-2.0) KonseyOS için uyarlanmış, yalnızca çözücü kopyası. Bkz. DEGISIKLIKLER.md
name = "rusty_aac"
version = "2.3.0"
edition = "2021"
license = "Apache-2.0"
publish = false

[features]
simd = []
simd-avx512 = []
profile = []
lab = []

[dependencies]
libm = "0.2"
spin = "0.12.3"
''')
open('DEGISIKLIKLER.md','w').write('''# rusty_aac 2.3.0 üzerinde yapılan değişiklikler

Kaynak: crates.io `rusty_aac` 2.3.0, Apache License 2.0 (bkz. LICENSE). Bu kopya DEĞİŞTİRİLMİŞTİR:

- Kodlayıcı (`encode.rs`), `lab/`, `latm.rs` ve profil ölçer (`prof.rs`, yerine boş saplamalar) çıkarıldı.
- `no_std`: `std::` başvuruları `core`/`alloc` ile değiştirildi, `OnceLock` yerine `spin::Once`,
  kayan nokta işlevleri `libm` ile (`mat.rs`, `once.rs`, `prof.rs` bu projeye aittir).
- SIMD kapalıdır (çekirdek hedefinde SSE kullanılamaz).

Üretim betiği: `vendor/aac_uyarla.py`.
''')

open('src/once.rs','w').write('''//! `std::sync::OnceLock` yerine (KonseyOS uyarlaması).
pub struct OnceLock<T>(spin::Once<T>);

impl<T> OnceLock<T> {
    pub const fn new() -> Self {
        OnceLock(spin::Once::new())
    }
    pub fn get_or_init(&self, f: impl FnOnce() -> T) -> &T {
        self.0.call_once(f)
    }
    pub fn get(&self) -> Option<&T> {
        self.0.get()
    }
}
''')
f = ['sqrt','sin','cos','exp','exp2','ln','log2','log10','floor','ceil','round','atan','cbrt']
m = '//! `std`siz kayan nokta işlevleri (KonseyOS uyarlaması).\npub trait Mat {\n'
for t in ['powf','powi','atan2','fract','round_ties_even']: pass
imza = ''.join(f'    fn {n}(self) -> Self;\n' for n in f) + '    fn powf(self, u: Self) -> Self;\n    fn powi(self, u: i32) -> Self;\n    fn atan2(self, x: Self) -> Self;\n    fn hypot(self, x: Self) -> Self;\n    fn fract(self) -> Self;\n    fn round_ties_even(self) -> Self;\n'
m += imza + '}\n'
for tip, ek in [('f32','f'), ('f64','')]:
    m += f'impl Mat for {tip} {{\n'
    for n in f:
        ad = {'ln':'log'}.get(n, n)
        m += f'    fn {n}(self) -> Self {{ libm::{ad}{ek}(self) }}\n'
    m += f'''    fn powf(self, u: Self) -> Self {{ libm::pow{ek}(self, u) }}
    fn powi(self, u: i32) -> Self {{
        let (mut t, mut s, mut k) = (self, 1.0, u.unsigned_abs());
        while k > 0 {{
            if k & 1 == 1 {{ s *= t; }}
            t *= t;
            k >>= 1;
        }}
        if u < 0 {{ 1.0 / s }} else {{ s }}
    }}
    fn atan2(self, x: Self) -> Self {{ libm::atan2{ek}(self, x) }}
    fn hypot(self, x: Self) -> Self {{ libm::hypot{ek}(self, x) }}
    fn fract(self) -> Self {{ self - libm::trunc{ek}(self) }}
    fn round_ties_even(self) -> Self {{ libm::rint{ek}(self) }}
}}
'''
open('src/mat.rs','w').write(m)
open('src/prof.rs','w').write('''//! Profil ölçer saplaması (asıl ölçer çıkarıldı).
#![allow(dead_code)]
#[derive(Clone, Copy)]
pub enum Stage { DecImdct, DecOutput, DecTools, DecIcs, DecSpectral, DecDequant, DecSbrAnalysis, DecSbrHf, DecPs, DecSbrSynthesis }
#[derive(Clone, Copy)]
pub enum Kernel { Fft, FmulWindow, QmfWindow }
#[derive(Clone, Copy)]
pub enum Counter { SlowTuples, SymTuples, EscTuples, ChannelFrames, ShortFrames, TnsChannels, Codewords, CodedCoeffs, ZeroCoeffs, PnsCoeffs }
pub struct Scope;
#[inline] pub fn scope(_: Stage) -> Scope { Scope }
#[inline] pub fn count(_: Kernel, _: bool, _: usize) {}
#[inline] pub fn bump(_: Counter, _: usize) {}
''')

mak = ['vec', 'format']
for yol in glob.glob('src/**/*.rs', recursive=True):
    if yol in ('src/once.rs', 'src/mat.rs', 'src/prof.rs'): continue
    s = open(yol, encoding='utf-8').read()
    # sondaki test modülleri atılır
    i = s.find('\n#[cfg(test)]\nmod tests')
    if i >= 0: s = s[:i] + '\n'
    s = s.replace('std::sync::OnceLock', 'crate::once::OnceLock')
    s = s.replace('std::borrow::', 'alloc::borrow::').replace('std::vec::', 'alloc::vec::').replace('std::sync::atomic', 'core::sync::atomic').replace('std::sync::Arc', 'alloc::sync::Arc')
    s = re.sub(r'\bstd::(f32|f64|mem|cell|array|ops|ptr|hint|iter|cmp|time::Duration|str|result|option|arch|fmt|convert|num|slice)\b', r'core::\1', s)
    s = s.replace('std::error::Error', 'core::error::Error')
    s = re.sub(r'(?ms)^#!\[(?:warn|allow)\(.*?\)\]\n', '', s)
    # alloc türleri ve makroları (dosya başındaki iç belge yorumlarından sonra)
    satirlar = s.split('\n'); k = 0
    while k < len(satirlar) and (satirlar[k].startswith('//!') or satirlar[k].startswith('#![') or not satirlar[k].strip()): k += 1
    ek = []
    kod = re.sub(r'//[^\n]*', '', s)
    for ad, yolu in [('Vec','alloc::vec::Vec'), ('Box','alloc::boxed::Box'), ('String','alloc::string::String')]:
        if re.search(r'(?<![:\w])%s\b' % ad, kod) and not re.search(r'use [^;]*\b%s\b[^;]*;' % ad, kod): ek.append(f'#[allow(unused_imports)]\nuse {yolu};')
    if re.search(r'\bvec!', kod): ek.append('#[allow(unused_imports)]\nuse alloc::vec;')
    if re.search(r'\bformat!', kod): ek.append('#[allow(unused_imports)]\nuse alloc::format;')
    if re.search(r'\.to_string\(|\.to_owned\(', kod): ek.append('#[allow(unused_imports)]\nuse alloc::string::ToString;')
    if re.search(r'\.to_vec\(', kod): pass
    if re.search(r'\.(sqrt|sin|cos|exp|exp2|ln|log2|log10|floor|ceil|round|atan|atan2|hypot|cbrt|powf|powi|fract|round_ties_even)\(', kod):
        ek.append('#[allow(unused_imports)]\nuse crate::mat::Mat as _;')
    satirlar[k:k] = ek
    open(yol, 'w', encoding='utf-8').write('\n'.join(satirlar))

s = open('src/lib.rs', encoding='utf-8').read()
a = s.index('pub use encode::{'); b = s.index('};', a) + 3
s = s[:a] + s[b:]
for satir in ['pub mod encode;', 'pub mod latm;']:
    s = s.replace(satir, '')
a = s.find('#[cfg(feature = "lab")]\npub mod lab;')
if a >= 0: s = s[:a] + s[a+len('#[cfg(feature = "lab")]\npub mod lab;'):]
# ilk kod satırından önce no_std
i = s.index('\nmod bits;')
s = s[:i] + '\nextern crate alloc;\nmod mat;\nmod once;\n' + s[i:]
s = '#![no_std]\n#![allow(dead_code, unused_imports, clippy::all)]\n' + s
open('src/lib.rs','w',encoding='utf-8').write(s)
