# rusty_aac 2.3.0 üzerinde yapılan değişiklikler

Kaynak: crates.io `rusty_aac` 2.3.0, Apache License 2.0 (bkz. LICENSE). Bu kopya DEĞİŞTİRİLMİŞTİR:

- Kodlayıcı (`encode.rs`), `lab/`, `latm.rs` ve profil ölçer (`prof.rs`, yerine boş saplamalar) çıkarıldı.
- `no_std`: `std::` başvuruları `core`/`alloc` ile değiştirildi, `OnceLock` yerine `spin::Once`,
  kayan nokta işlevleri `libm` ile (`mat.rs`, `once.rs`, `prof.rs` bu projeye aittir).
- SIMD kapalıdır (çekirdek hedefinde SSE kullanılamaz).

Üretim betiği: `vendor/aac_uyarla.py`.
