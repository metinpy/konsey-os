//! Ağ yığını (smoltcp) ve async TCP arayüzü.
//! ANONİMLİK NOTU: DHCP'nin verdiği DNS sunucuları BİLEREK yok sayılır; çekirdek hiçbir zaman yerel
//! DNS sorgusu yapmaz (SARTNAME G3). İsim çözümleme Tor üzerinden yapılacaktır.
//! Bu modül dışarıya yalnızca "hedef IP + port'a TCP bağlan" arayüzünü verir; uygulamalar ham
//! paket/soket erişimi görmez (SARTNAME bölüm 3: tek çıkış yolu ilkesi için ilk adım).
use crate::ag::Ag;
use crate::gorev;
use crate::rng;
use alloc::vec;
use core::future::poll_fn;
use core::task::Poll;
use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::socket::{dhcpv4, tcp};
use smoltcp::time::Instant;
use smoltcp::wire::{EthernetAddress, HardwareAddress, IpAddress, IpCidr, Ipv4Cidr};
use spin::Mutex;

struct Yigin {
    cihaz: Ag,
    arayuz: Interface,
    soketler: SocketSet<'static>,
    dhcp: SocketHandle,
    adres: Option<Ipv4Cidr>,
}

static YIGIN: Mutex<Option<Yigin>> = Mutex::new(None);

fn simdi() -> Instant {
    Instant::from_millis(gorev::simdi_ms() as i64)
}

#[derive(Debug)]
pub enum Hata {
    AdresYok,
    BaglantiBaslamadi,
    BaglantiKurulamadi,
    Kapandi,
}

/// Ağ yığınını kurar (cihaz yığına taşınır).
pub fn kur(mut cihaz: Ag) {
    let mut ayar = Config::new(HardwareAddress::Ethernet(EthernetAddress(cihaz.mac())));
    ayar.random_seed = rng::u64();
    let arayuz = Interface::new(ayar, &mut cihaz, simdi());
    let mut soketler = SocketSet::new(vec![]);
    let dhcp = soketler.add(dhcpv4::Socket::new());
    *YIGIN.lock() = Some(Yigin { cihaz, arayuz, soketler, dhcp, adres: None });
}

/// YALNIZCA SINAMA: sızıntı çerçevelerini cihaz katmanına (filtreli `gonder`) doğrudan verir. Filtre çalışıyorsa
/// hiçbiri ağa çıkmaz. (Filtreyi atlamaz; tersine, atlanamadığını kanıtlamak içindir.)
pub fn sizinti_denemesi() -> (usize, u64) {
    use core::sync::atomic::Ordering;
    let mut koruma = YIGIN.lock();
    let Some(y) = koruma.as_mut() else { return (0, 0) };
    let once = crate::cikis::DUSEN.load(Ordering::Relaxed);
    let cerceveler = crate::cikis::sizinti_cerceveleri();
    for (_, c) in cerceveler.iter() {
        y.cihaz.gonder(c);
    }
    (cerceveler.len(), crate::cikis::DUSEN.load(Ordering::Relaxed) - once)
}

/// Edinilmiş IPv4 adresi (DHCP).
pub fn adres() -> Option<Ipv4Cidr> {
    YIGIN.lock().as_ref().and_then(|y| y.adres)
}

/// Ağ kartı tanılaması (çok satırlı metin); ağ kapalıysa boş.
pub fn ag_tanilama() -> alloc::string::String {
    YIGIN.lock().as_ref().map(|y| y.cihaz.tanilama()).unwrap_or_default()
}

/// Fiziksel bağlantı (kablo) var mı? Ağ yığını yoksa false.
pub fn baglanti_var() -> bool {
    YIGIN.lock().as_ref().map(|y| y.cihaz.canli_baglanti()).unwrap_or(false)
}

/// Aygıtın (rastgele) MAC adresi.
/// Yalnızca sınama imajı: çerçeveyi çıkış filtresini atlayarak gönderir.
#[cfg(feature = "rapor")]
pub fn suzgecsiz_gonder(cerceve: &[u8]) -> bool {
    let Some(mut y) = YIGIN.try_lock() else { return false };
    let Some(y) = y.as_mut() else { return false };
    y.cihaz.suzgecsiz_gonder(cerceve);
    true
}

pub fn mac() -> Option<[u8; 6]> {
    YIGIN.lock().as_ref().map(|y| y.cihaz.mac())
}

/// Yığını bir adım ilerletir (yürütücü her turda çağırır).
pub fn yokla() {
    let mut koruma = YIGIN.lock();
    let Some(y) = koruma.as_mut() else { return };
    let Yigin { cihaz, arayuz, soketler, dhcp, adres } = y;
    arayuz.poll(simdi(), cihaz, soketler);
    match soketler.get_mut::<dhcpv4::Socket>(*dhcp).poll() {
        None => {}
        Some(dhcpv4::Event::Configured(c)) => {
            // c.dns_servers bilerek kullanılmıyor.
            arayuz.update_ip_addrs(|a| {
                a.clear();
                let _ = a.push(IpCidr::Ipv4(c.address));
            });
            if let Some(r) = c.router {
                let _ = arayuz.routes_mut().add_default_ipv4_route(r);
            }
            *adres = Some(c.address);
        }
        Some(dhcpv4::Event::Deconfigured) => *adres = None,
    }
}

/// DHCP ile adres alınana kadar bekler (en çok `ms` milisaniye).
pub async fn adres_bekle(ms: u64) -> Result<Ipv4Cidr, Hata> {
    let bitis = gorev::simdi_ms() + ms;
    poll_fn(|_| {
        if let Some(a) = YIGIN.lock().as_ref().and_then(|y| y.adres) {
            Poll::Ready(Ok(a))
        } else if gorev::simdi_ms() >= bitis {
            Poll::Ready(Err(Hata::AdresYok))
        } else {
            Poll::Pending
        }
    })
    .await
}

/// Açık bir TCP bağlantısı. Düşürülünce soket yığından kaldırılır.
pub struct Akis {
    tutamac: SocketHandle,
}

/// `hedef:port` adresine TCP bağlantısı kurar (kaynak portu rastgele).
pub async fn baglan(hedef: [u8; 4], port: u16) -> Result<Akis, Hata> {
    let tutamac = {
        let mut koruma = YIGIN.lock();
        let y = koruma.as_mut().ok_or(Hata::AdresYok)?;
        let t = y.soketler.add(tcp::Socket::new(
            tcp::SocketBuffer::new(vec![0u8; 4096]),
            tcp::SocketBuffer::new(vec![0u8; 4096]),
        ));
        let yerel_port = 49152 + (rng::u64() % 16000) as u16;
        let uzak = (IpAddress::v4(hedef[0], hedef[1], hedef[2], hedef[3]), port);
        let Yigin { arayuz, soketler, .. } = y;
        if soketler.get_mut::<tcp::Socket>(t).connect(arayuz.context(), uzak, yerel_port).is_err() {
            soketler.remove(t);
            return Err(Hata::BaglantiBaslamadi);
        }
        t
    };
    let akis = Akis { tutamac };
    let bitis = gorev::simdi_ms() + 15_000;
    poll_fn(|_| {
        let mut k = YIGIN.lock();
        let y = k.as_mut().unwrap();
        let s = y.soketler.get_mut::<tcp::Socket>(akis.tutamac);
        match s.state() {
            tcp::State::Established => Poll::Ready(Ok(())),
            tcp::State::Closed | tcp::State::TimeWait => Poll::Ready(Err(Hata::BaglantiKurulamadi)),
            _ if gorev::simdi_ms() >= bitis => Poll::Ready(Err(Hata::BaglantiKurulamadi)),
            _ => Poll::Pending,
        }
    })
    .await?;
    Ok(akis)
}

impl Akis {
    /// Verinin tamamı gönderim tamponuna yazılana kadar bekler.
    pub async fn yaz_hepsi(&mut self, veri: &[u8]) -> Result<(), Hata> {
        let mut gonderilen = 0;
        poll_fn(|_| {
            let mut k = YIGIN.lock();
            let s = k.as_mut().unwrap().soketler.get_mut::<tcp::Socket>(self.tutamac);
            if !s.may_send() {
                return Poll::Ready(Err(Hata::Kapandi));
            }
            if s.can_send() {
                match s.send_slice(&veri[gonderilen..]) {
                    Ok(n) => gonderilen += n,
                    Err(_) => return Poll::Ready(Err(Hata::Kapandi)),
                }
            }
            if gonderilen == veri.len() { Poll::Ready(Ok(())) } else { Poll::Pending }
        })
        .await
    }

    /// En az 1 bayt okur; Ok(0) karşı tarafın bağlantıyı kapattığı (EOF) anlamına gelir.
    pub async fn oku(&mut self, tampon: &mut [u8]) -> Result<usize, Hata> {
        poll_fn(|_| {
            let mut k = YIGIN.lock();
            let s = k.as_mut().unwrap().soketler.get_mut::<tcp::Socket>(self.tutamac);
            if s.can_recv() {
                Poll::Ready(s.recv_slice(tampon).map_err(|_| Hata::Kapandi))
            } else if !s.may_recv() {
                Poll::Ready(Ok(0))
            } else {
                Poll::Pending
            }
        })
        .await
    }

    /// Bağlantıyı düzgünce kapatır (FIN gönderir ve kapanışı bekler, en çok 3 sn).
    pub async fn kapat(self) {
        {
            let mut k = YIGIN.lock();
            k.as_mut().unwrap().soketler.get_mut::<tcp::Socket>(self.tutamac).close();
        }
        let bitis = gorev::simdi_ms() + 3000;
        poll_fn(|_| {
            let mut k = YIGIN.lock();
            let s = k.as_mut().unwrap().soketler.get_mut::<tcp::Socket>(self.tutamac);
            if matches!(s.state(), tcp::State::Closed | tcp::State::TimeWait) || gorev::simdi_ms() >= bitis {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
    }
}

impl Drop for Akis {
    fn drop(&mut self) {
        if let Some(y) = YIGIN.lock().as_mut() {
            y.soketler.get_mut::<tcp::Socket>(self.tutamac).abort();
            y.soketler.remove(self.tutamac);
        }
    }
}
