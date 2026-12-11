#!/bin/bash
# Çekirdeğe TLS bağımlılıklarını ekler ve kaynak API'lerini gösterir.
. ~/.cargo/env
cd ~/konsey-os/kernel
cargo add rustls --no-default-features --features "tls12" 2>&1 | grep -i error
cargo add rustls-pki-types --no-default-features --features "alloc" 2>&1 | grep -i error
cargo add rustls-rustcrypto --no-default-features --features "alloc,tls12" 2>&1 | grep -i error
cargo add getrandom --no-default-features 2>&1 | grep -i error
cd ..
cargo fetch 2>&1 | tail -1
R=$(ls -d ~/.cargo/registry/src/*/rustls-0.23.*/ | tail -1)
echo "== rustls: $R"
grep -n "pub fn builder_with_details\|pub fn builder_with_provider" "$R"src/client/client_conn.rs | head -4
grep -n "pub struct UnbufferedClientConnection" -r "$R"src/ | head -2
echo "== rustls-rustcrypto"
RC=$(ls -d ~/.cargo/registry/src/*/rustls-rustcrypto-*/ | tail -1)
grep -n "pub fn provider\|pub const fn provider\|pub fn crypto_provider\|pub static\|pub fn" "$RC"src/lib.rs | head -12
