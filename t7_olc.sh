#!/bin/bash
# T7: kullanım: t7_olc.sh derle | kopyala <ad> | analiz <ad>
. ~/.cargo/env
cd ~/konsey-os
case "$1" in
  derle)
    cargo build -p kernel --release --target x86_64-unknown-none 2>&1 | grep -E -A12 '^error' | head -40 || true
    cargo build -p kernel --release --target x86_64-unknown-none 2>&1 | grep Finished
    ;;
  kopyala)
    mkdir -p t7
    cp ag.pcap "t7/$2.pcap"
    cp seri.log "t7/$2.seri.log"
    ls -la t7
    ;;
  analiz)
    echo "===== G1/G3: sızıntı analizi ====="
    python3 ~/anonimlik/pcap_analiz.py "t7/$2.pcap"; echo "çıkış kodu: $?"
    echo
    echo "===== G1: her dış TCP hedefi bir Tor rölesi mi? ====="
    python3 ~/anonimlik/role_dogrula.py "t7/$2.pcap"; echo "çıkış kodu: $?"
    echo
    echo "===== G5: DHCP seçenekleri (ana makine adı/satıcı) ====="
    python3 ~/anonimlik/dhcp_secenekleri.py "t7/$2.pcap"
    echo
    echo "===== G1: yakalamada UDP/ICMP/IPv6 özeti ====="
    python3 ~/anonimlik/pcap_dok.py "t7/$2.pcap" 1000000 > /tmp/dok_$2.txt
    echo "UDP: $(grep -c ' UDP ' /tmp/dok_$2.txt)  (DHCP olanlar: $(grep -c ' UDP .*:68 -> \|UDP 0.0.0.0:68\|:67 -> 255' /tmp/dok_$2.txt))"
    echo "ICMP: $(grep -c ' ICMP ' /tmp/dok_$2.txt || true)"
    echo "toplam paket: $(wc -l < /tmp/dok_$2.txt)"
    ;;
esac
