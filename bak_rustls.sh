#!/bin/bash
R=$(ls -d ~/.cargo/registry/src/*/rustls-0.23.49/)
echo "== builder_with_details"; sed -n 380,400p "$R"src/client/client_conn.rs | cut -c1-130
echo "== UnbufferedClientConnection"; grep -n "impl UnbufferedClientConnection" -A30 "$R"src/client/client_conn.rs | grep "pub fn\|impl" | cut -c1-150
echo "== unbuffered.rs"; ls "$R"src/conn/ | tr '\n' ' '; echo
F="$R"src/conn/unbuffered.rs
grep -n "pub enum ConnectionState" -A60 "$F" | grep -E "^[0-9]+-    [A-Z]" | cut -c1-120
grep -n "pub fn encode\|pub fn done\|pub fn encrypt\|pub fn next_record\|pub struct AppDataRecord\|pub fn queue_close_notify\|pub fn may_encrypt_app_data\|pub fn process_tls_records\|pub struct UnbufferedStatus" -A4 "$F" | cut -c1-130 | head -80
echo "== time provider"; grep -rn "pub trait TimeProvider" -A8 "$R"src/time_provider.rs | head -12
echo "== verifier trait"; grep -n "pub trait ServerCertVerifier" -A60 "$R"src/verify.rs | grep "fn " | cut -c1-140
