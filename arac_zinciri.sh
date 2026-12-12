#!/bin/bash
# Kullanılan derleyiciyle BİREBİR aynı olan tarihli nightly'yi bulur (commit karması karşılaştırılır).
. ~/.cargo/env
cd "$(dirname "$0")"
echo "mevcut:"; rustc -vV | grep -E "^(release|commit-hash|commit-date)"
HEDEF=$(rustc -vV | sed -n 's/^commit-hash: //p')
for TARIH in ${@:-2026-12-11 2026-12-10}; do
  echo "== nightly-$TARIH deneniyor"
  if rustup toolchain install "nightly-$TARIH" --profile minimal -c rust-src -c llvm-tools-preview -t x86_64-unknown-none 2>&1 | tail -2; then
    H=$(rustup run "nightly-$TARIH" rustc -vV 2>/dev/null | sed -n 's/^commit-hash: //p')
    echo "   commit: $H"
    if [ "$H" = "$HEDEF" ]; then echo "EŞLEŞTİ: nightly-$TARIH"; exit 0; fi
  fi
done
echo "eşleşen tarih bulunamadı"
