//! Kripto bilinen-cevap sınamaları (KAT, "known-answer test"). Her açılışta çalışır.
//! Amaç: derlenmiş kütüphanelerin, yayımlanmış standart test vektörlerine doğru cevap verdiğini doğrulamak
//! (yanlış derleme, yanlış hedef, bozuk bağımlılık gibi sorunları yakalar). Bu bir DENETİM DEĞİLDİR:
//! zamanlama yan kanallarını, tasarım hatalarını veya tedarik zinciri saldırılarını yakalamaz.
//! Başarısız bir sınama varsa `calistir` false döndürür ve çağıran Tor/TLS'yi başlatmamalıdır.
use alloc::vec::Vec;
use rand_chacha::ChaCha20Rng;
use rand_core::{Rng, SeedableRng};

fn hex(s: &str) -> Vec<u8> {
    let b: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    b.chunks(2)
        .map(|p| {
            let h = |c: u8| (c as char).to_digit(16).unwrap() as u8;
            h(p[0]) << 4 | h(p[1])
        })
        .collect()
}

fn sha256() -> bool {
    use sha2::{Digest, Sha256};
    Sha256::digest(b"abc").as_slice() == hex("ba7816bf 8f01cfea 414140de 5dae2223 b00361a3 96177a9c b410ff61 f20015ad")
}

fn sha1() -> bool {
    use sha1::{Digest, Sha1};
    Sha1::digest(b"abc").as_slice() == hex("a9993e36 4706816a ba3e2571 7850c26c 9cd0d89d")
}

fn sha512() -> bool {
    use sha2::{Digest, Sha512};
    Sha512::digest(b"abc").as_slice()
        == hex(
            "ddaf35a193617aba cc417349ae204131 12e6fa4e89a97ea2 0a9eeee64b55d39a \
             2192992a274fc1a8 36ba3c23a3feebbd 454d4423643ce80e 2a9ac94fa54ca49f",
        )
}

fn aes128() -> bool {
    use aes::cipher::{BlockCipherEncrypt, KeyInit};
    let anahtar: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
    let acik: [u8; 16] = hex("00112233445566778899aabbccddeeff").try_into().unwrap();
    let sifreci = aes::Aes128::new(&anahtar.into());
    let mut blok = aes::Block::from(acik);
    sifreci.encrypt_block(&mut blok);
    blok.as_slice() == hex("69c4e0d86a7b0430d8cdb78070b4c55a")
}

fn chacha20() -> bool {
    // RFC 7539 Ek A.1, sınama vektörü #1: sıfır anahtar, sıfır nonce, sayaç 0 anahtar akışı
    let mut rng = ChaCha20Rng::from_seed([0u8; 32]);
    let mut b = [0u8; 64];
    rng.fill_bytes(&mut b);
    b.as_slice()
        == hex(
            "76b8e0ada0f13d90405d6ae55386bd28bdd219b8a08ded1aa836efcc8b770dc7 \
             da41597c5157488d7724e03fb8d84a376a43b8f41518a11cc387b669b2ee6586",
        )
}

fn hmac_sha256() -> bool {
    // RFC 4231 sınama durumu 1
    use hmac::{Hmac, KeyInit, Mac};
    let mut m = <Hmac<sha2::Sha256> as KeyInit>::new_from_slice(&[0x0b; 20]).unwrap();
    m.update(b"Hi There");
    m.finalize().into_bytes().as_slice()
        == hex("b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7")
}

fn hkdf_sha256() -> bool {
    // RFC 5869 sınama durumu 1
    use hkdf::Hkdf;
    let ikm = [0x0b; 22];
    let salt = hex("000102030405060708090a0b0c");
    let info = hex("f0f1f2f3f4f5f6f7f8f9");
    let hk = Hkdf::<sha2::Sha256>::new(Some(&salt), &ikm);
    let mut okm = [0u8; 42];
    hk.expand(&info, &mut okm).is_ok()
        && okm.as_slice()
            == hex(
                "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf \
                 34007208d5b887185865",
            )
}

fn x25519() -> bool {
    // RFC 7748 bölüm 5.2, ilk sınama vektörü
    let k: [u8; 32] = hex("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4").try_into().unwrap();
    let u: [u8; 32] = hex("e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c").try_into().unwrap();
    x25519_dalek::x25519(k, u).as_slice()
        == hex("c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552")
}

fn ed25519() -> bool {
    // RFC 8032 bölüm 7.1, sınama 1 (boş ileti): geçerli imza doğrulanmalı, bozulmuş imza reddedilmeli
    use ed25519_dalek::{Signature, VerifyingKey};
    let pk: [u8; 32] = hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a").try_into().unwrap();
    let mut imza: [u8; 64] = hex(
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155 \
         5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
    )
    .try_into()
    .unwrap();
    let Ok(anahtar) = VerifyingKey::from_bytes(&pk) else { return false };
    let gecerli = anahtar.verify_strict(b"", &Signature::from_bytes(&imza)).is_ok();
    imza[10] ^= 1;
    let bozuk_reddedildi = anahtar.verify_strict(b"", &Signature::from_bytes(&imza)).is_err();
    gecerli && bozuk_reddedildi
}

/// (toplam, geçen) döndürür; her sınamanın sonucunu yazdırır.
pub fn calistir() -> (usize, usize) {
    let sinamalar: [(&str, fn() -> bool); 17] = [
        ("AES-128-CTR", crate::tor_devre::ctr_kat),
        ("tarih hesabı", crate::zaman::sinama),
        ("çıkış filtresi", crate::cikis::sinama),
        ("Türkçe Q klavye", crate::klavye::sinama),
        ("HTML ayrıştırıcı", crate::html::sinama),
        ("çerez kavanozu", crate::tor_https::cerez_sinama),
        ("özel TLS (Tor ClientHello düzeni, HKDF, AEAD)", crate::tls_tor::sinama),
        ("dayanıklılık: ayrıştırıcılar rastgele/bozuk girdiyle (fuzz)", crate::fuzz::sinama),
        ("SHA-1", sha1),
        ("SHA-256", sha256),
        ("SHA-512", sha512),
        ("AES-128", aes128),
        ("ChaCha20", chacha20),
        ("HMAC-SHA256", hmac_sha256),
        ("HKDF-SHA256", hkdf_sha256),
        ("X25519", x25519),
        ("Ed25519", ed25519),
    ];
    let mut gecen = 0;
    for (ad, f) in sinamalar {
        let tamam = f();
        gecen += tamam as usize;
        crate::yazdirln!("  [{}] {}", if tamam { "tamam" } else { "BAŞARISIZ" }, ad);
    }
    (sinamalar.len(), gecen)
}
