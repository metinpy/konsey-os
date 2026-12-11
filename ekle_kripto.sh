#!/bin/bash
# Çekirdeğe kripto bağımlılıklarını ekler (hepsi no_std).
. ~/.cargo/env
cd ~/konsey-os/kernel
cargo add rand_core --no-default-features 2>&1 | grep -i error
cargo add rand_chacha --no-default-features 2>&1 | grep -i error
cargo add sha2 sha1 hmac hkdf aes --no-default-features 2>&1 | grep -i error
cargo add x25519-dalek --no-default-features --features "static_secrets" 2>&1 | grep -i error
cargo add ed25519-dalek --no-default-features --features "alloc" 2>&1 | grep -i error
grep -A20 "^\[dependencies\]" Cargo.toml | cut -c1-110
