#!/bin/bash
# KonseyOS görsel varlıklarını (logo, duvar kâğıdı) SVG kaynaklarından ham bit eşlemlere çevirir ve kernel/varlik/ içine koyar.
# Kaynaklar: ~/tails-fork/konseyos/konseyos-*.svg (kullanıcının logoları). Gerekenler: rsvg-convert, ImageMagick (convert).
set -e
cd "$(dirname "$0")"
KAYNAK=${KAYNAK:-$HOME/tails-fork/konseyos}
OUT=kernel/varlik
mkdir -p "$OUT"
for b in 256 64 24; do
  rsvg-convert -w $b -h $b "$KAYNAK/konseyos-logo.svg" -o /tmp/logo$b.png
  convert /tmp/logo$b.png -background none -depth 8 rgba:"$OUT/logo_$b.rgba"
done
rsvg-convert -w 1920 -h 1080 "$KAYNAK/konseyos-wallpaper.svg" -o /tmp/duvar.png
convert /tmp/duvar.png -background black -alpha remove -alpha off -depth 8 rgb:"$OUT/duvar_1920x1080.rgb"
ls -la "$OUT"
