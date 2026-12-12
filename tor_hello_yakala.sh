#!/bin/bash
# Gerçek (Debian) Tor istemcisinin röleye gönderdiği TLS ClientHello'yu CANLI yakalar (ham soket, kök gerekir).
# Yerel tor hizmeti yeniden başlatılır ki yeni röle bağlantıları kurulsun.
set -e
cd "$(dirname "$0")"
sudo -n python3 ~/anonimlik/ja3.py canli 70 /tmp/tor_hello.json > /tmp/tor_hello.txt 2>&1 &
YAK=$!
sleep 3
sudo -n systemctl restart tor
wait $YAK || true
echo "== gerçek Tor istemcisi (yerel hizmet) ClientHello'ları:"
cat /tmp/tor_hello.txt | head -40
