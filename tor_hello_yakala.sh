#!/bin/bash
# Gerçek (Debian) Tor istemcisinin röleye gönderdiği TLS ClientHello'yu ve rölelerin ServerHello yanıtlarını CANLI yakalar
# (ham soket, kök gerekir). Yerel tor hizmeti yeniden başlatılır ki yeni röle bağlantıları kurulsun.
set -e
cd "$(dirname "$0")"
sudo -n python3 ~/anonimlik/ja3.py canli 75 /tmp/tor_hello.json > /tmp/tor_hello.txt 2>&1 &
YAK=$!
sudo -n python3 ~/anonimlik/sunucu_hello.py 75 > /tmp/tor_sunucu.txt 2>&1 &
YAK2=$!
sleep 3
sudo -n systemctl restart tor
wait $YAK || true
wait $YAK2 || true
echo "== Rölelerin seçtiği (ServerHello):"
cat /tmp/tor_sunucu.txt
