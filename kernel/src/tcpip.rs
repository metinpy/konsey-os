//! TCP/IP sınaması (smoltcp): DHCP ile adres al, ana makinedeki sınama sunucusuna TCP ile bağlan.
//! ANONİMLİK NOTU: DHCP'nin verdiği DNS sunucuları BİLEREK yok sayılır; çekirdek hiçbir zaman yerel
//! DNS sorgusu yapmaz (SARTNAME G3). İsim çözümleme, Tor aşamasında Tor üzerinden yapılacaktır.
use crate::ag::VirtioAg;
use crate::kesme::TIKLAR;
use crate::rastgele;
use alloc::vec;
use core::sync::atomic::Ordering;
use smoltcp::iface::{Config, Interface, SocketSet};
use smoltcp::socket::{dhcpv4, tcp};
use smoltcp::time::Instant;
use smoltcp::wire::{EthernetAddress, HardwareAddress, IpAddress, IpCidr};

fn simdi() -> Instant {
    Instant::from_millis((TIKLAR.load(Ordering::Relaxed) * 10) as i64)
}

/// Başarılıysa true: DHCP adresi alındı, TCP bağlandı, veri gönderilip yanıt alındı.
pub fn dene(ag: &mut VirtioAg, sunucu: [u8; 4], port: u16) -> bool {
    let mut ayar = Config::new(HardwareAddress::Ethernet(EthernetAddress(ag.mac)));
    ayar.random_seed = rastgele::u64();
    let mut arayuz = Interface::new(ayar, ag, simdi());

    let mut soketler = SocketSet::new(vec![]);
    let dhcp = soketler.add(dhcpv4::Socket::new());
    let tcp_soketi = soketler.add(tcp::Socket::new(
        tcp::SocketBuffer::new(vec![0u8; 2048]),
        tcp::SocketBuffer::new(vec![0u8; 2048]),
    ));

    let baslangic = TIKLAR.load(Ordering::Relaxed);
    let (mut adresli, mut baglanti_basladi, mut gonderildi, mut yanit_alindi) = (false, false, false, false);

    // En çok 15 saniye (1500 tik) bekle
    while TIKLAR.load(Ordering::Relaxed) - baslangic < 1500 && !yanit_alindi {
        arayuz.poll(simdi(), ag, &mut soketler);

        match soketler.get_mut::<dhcpv4::Socket>(dhcp).poll() {
            None => {}
            Some(dhcpv4::Event::Configured(c)) => {
                yazdirln!("  DHCP: adres {} ağ geçidi {:?}", c.address, c.router);
                arayuz.update_ip_addrs(|adresler| {
                    adresler.clear();
                    let _ = adresler.push(IpCidr::Ipv4(c.address));
                });
                if let Some(yonlendirici) = c.router {
                    let _ = arayuz.routes_mut().add_default_ipv4_route(yonlendirici);
                }
                adresli = true;
            }
            Some(dhcpv4::Event::Deconfigured) => adresli = false,
        }

        if adresli && !baglanti_basladi {
            let yerel_port = 49152 + (rastgele::u64() % 16000) as u16; // rastgele kaynak portu
            let s = soketler.get_mut::<tcp::Socket>(tcp_soketi);
            let hedef = (IpAddress::v4(sunucu[0], sunucu[1], sunucu[2], sunucu[3]), port);
            match s.connect(arayuz.context(), hedef, yerel_port) {
                Ok(()) => {
                    yazdirln!("  TCP: {}.{}.{}.{}:{} adresine bağlanılıyor (yerel port {})",
                        sunucu[0], sunucu[1], sunucu[2], sunucu[3], port, yerel_port);
                    baglanti_basladi = true;
                }
                Err(e) => {
                    yazdirln!("  TCP bağlantısı başlatılamadı: {:?}", e);
                    return false;
                }
            }
        }

        if baglanti_basladi {
            let s = soketler.get_mut::<tcp::Socket>(tcp_soketi);
            if s.may_send() && !gonderildi {
                let _ = s.send_slice("merhaba KonseyOS çekirdeği\n".as_bytes());
                gonderildi = true;
                yazdirln!("  TCP: bağlantı kuruldu, veri gönderildi");
            }
            if s.can_recv() {
                let _ = s.recv(|veri| {
                    match core::str::from_utf8(veri) {
                        Ok(m) => yazdirln!("  TCP yanıt: {}", m.trim_end()),
                        Err(_) => yazdirln!("  TCP yanıt: {} bayt (UTF-8 değil)", veri.len()),
                    }
                    (veri.len(), ())
                });
                yanit_alindi = true;
            }
        }

        x86_64::instructions::hlt(); // bir sonraki zamanlayıcı tikine kadar uyu (10 ms)
    }
    yanit_alindi
}
