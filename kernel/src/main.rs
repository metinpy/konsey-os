//! KonseyOS çekirdeği (Rust, sıfırdan).
//! Aşama 1: açılış, seri günlük, Türkçe ekran yazısı, panik işleyicisi.
//! Aşama 2: GDT/IDT, istisnalar, 100 Hz zamanlayıcı, klavye.
//! Aşama 3: sayfa tablosu, kare ayırıcı, çekirdek yığını; serbest bırakılan bellek sıfırlanır.
#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

extern crate alloc;

use alloc::{boxed::Box, string::String, vec::Vec};
use bootloader_api::{
    config::Mapping, entry_point, info::MemoryRegionKind, info::MemoryRegions, BootInfo, BootloaderConfig,
};
use core::fmt::{self, Write};
use core::panic::PanicInfo;
use core::sync::atomic::Ordering;
use x86_64::VirtAddr;

/// Yalnızca seri porta yazar (kesme işleyicilerinde güvenlidir; ekran kilidine dokunmaz).
#[macro_export]
macro_rules! seri_yazdirln {
    ($($arg:tt)*) => {{
        use core::fmt::Write as _;
        let _ = writeln!($crate::seri::Seri, $($arg)*);
    }};
}

#[macro_export]
macro_rules! yazdir {
    ($($arg:tt)*) => ($crate::_yazdir(format_args!($($arg)*)));
}

#[macro_export]
macro_rules! yazdirln {
    () => ($crate::yazdir!("\n"));
    ($($arg:tt)*) => ($crate::yazdir!("{}\n", format_args!($($arg)*)));
}

mod ag;
mod bellek;
mod ekran;
mod pci;
mod rastgele;
mod tcpip;
mod gdt;
mod kesme;
mod seri;

pub fn _yazdir(args: fmt::Arguments) {
    let _ = seri::Seri.write_fmt(args);
    // Ekran kilidi alınırken kesmeler kapatılır; işleyiciler zaten ekrana yazmıyor ama ileride yazabilir.
    x86_64::instructions::interrupts::without_interrupts(|| {
        if let Some(e) = ekran::EKRAN.lock().as_mut() {
            let _ = e.write_fmt(args);
        }
    });
}

const AYAR: BootloaderConfig = {
    let mut c = BootloaderConfig::new_default();
    c.kernel_stack_size = 128 * 1024;
    // Tüm fiziksel belleği sanal adres uzayına eşle (sayfa tablosuna erişmek için gerekli).
    c.mappings.physical_memory = Some(Mapping::Dynamic);
    c
};

entry_point!(cekirdek_ana, config = &AYAR);

fn cekirdek_ana(bilgi: &'static mut BootInfo) -> ! {
    seri::baslat();

    // Çerçeve tamponu 'static olarak alınır; bilgi'nin ayrı alanları (bellek haritası vb.) kullanılabilir kalır.
    if let Some(fb) = bilgi.framebuffer.as_mut() {
        *ekran::EKRAN.lock() = Some(ekran::Ekran::yeni(fb));
    }

    yazdirln!("KonseyOS çekirdeği v0.3");
    yazdirln!("=======================");
    yazdirln!();

    // ---- Aşama 2: istisnalar ve kesmeler
    gdt::baslat();
    kesme::baslat();
    x86_64::instructions::interrupts::int3(); // yazılım kesmesi: işleyici seri porta yazar, devam ederiz
    yazdirln!("[tamam] GDT/IDT yüklendi, breakpoint istisnası işlendi");
    kesme::kesmeleri_ac();
    yazdirln!("[tamam] Zamanlayıcı {} Hz, klavye kesmesi açık", kesme::PIT_HZ);

    // ---- Aşama 3: bellek
    let bolgeler: &'static MemoryRegions = &bilgi.memory_regions;
    let mut kullanilabilir: u64 = 0;
    for b in bolgeler.iter() {
        if b.kind == MemoryRegionKind::Usable {
            kullanilabilir += b.end - b.start;
        }
    }
    yazdirln!("[tamam] Kullanılabilir bellek: {} MiB", kullanilabilir / (1024 * 1024));

    let ofset = VirtAddr::new(
        bilgi
            .physical_memory_offset
            .into_option()
            .expect("önyükleyici fiziksel bellek eşlemesini vermedi"),
    );
    let mut esleyici = unsafe { bellek::sayfa_tablosu(ofset) };
    let mut ayirici = unsafe { bellek::KareAyirici::yeni(bolgeler) };
    bellek::yigin_baslat(&mut esleyici, &mut ayirici).expect("yığın başlatılamadı");
    yazdirln!("[tamam] Çekirdek yığını hazır: {} KiB", bellek::YIGIN_BOYUTU / 1024);

    let kutu = Box::new(41);
    let mut sayilar = Vec::new();
    for i in 1..=8 {
        sayilar.push(i * i);
    }
    let metin = String::from("ığüşöç İĞÜŞÖÇ");
    yazdirln!("[tamam] Box={}  Vec={:?}  String={}", *kutu + 1, sayilar, metin);
    drop((kutu, sayilar, metin));

    let sifirlandi = sifirlama_testi();
    yazdirln!(
        "[{}] Serbest bırakılan bellek sıfırlanıyor (SARTNAME G6)",
        if sifirlandi { "tamam" } else { "BAŞARISIZ" }
    );

    // ---- Aşama 5: ağ
    yazdirln!();
    yazdirln!("Ağ aygıtı aranıyor (PCI)...");
    match ag::VirtioAg::baslat(&mut ayirici, ofset) {
        Some(mut aygit) => {
            yazdirln!("[tamam] virtio-net bulundu");
            yazdirln!("  donanım MAC {:02x?} KULLANILMIYOR", aygit.donanim_mac);
            yazdirln!("  rastgele MAC {:02x?} (SARTNAME G4)", aygit.mac);
            let tamam = tcpip::dene(&mut aygit, [10, 0, 2, 2], 7777);
            yazdirln!("[{}] TCP/IP sınaması", if tamam { "tamam" } else { "BAŞARISIZ" });
        }
        None => yazdirln!("[uyarı] virtio-net aygıtı bulunamadı"),
    }

    yazdirln!();
    yazdirln!("Klavyeden yazın (şimdilik ABD düzeni). 5 saniyede bir sayaç görünür.");
    yazdirln!();

    let mut son_gosterilen = 0;
    loop {
        x86_64::instructions::hlt();
        while let Some(c) = kesme::tus_oku() {
            yazdir!("{}", c);
        }
        let saniye = kesme::TIKLAR.load(Ordering::Relaxed) / kesme::PIT_HZ;
        if saniye != son_gosterilen && saniye % 5 == 0 {
            son_gosterilen = saniye;
            yazdirln!("\n[çalışma süresi: {} sn]", saniye);
        }
    }
}

/// Bir bloğu 0xAA ile doldurup serbest bırakır, sonra aynı adresi okur: ayırıcının bağlı-liste
/// başlığı (ilk 16 bayt) dışındaki her bayt sıfır olmalıdır.
fn sifirlama_testi() -> bool {
    let mut v: Vec<u8> = Vec::with_capacity(256);
    v.resize(256, 0xAA);
    let isaretci = v.as_ptr();
    drop(v);
    // Serbest bırakılmış belleği okumak normalde yasaktır; bu bilinçli bir çekirdek öz-sınamasıdır
    // (yığın eşlenmiş durumda kalır, yalnızca ayırıcı davranışı doğrulanır).
    (16..256).all(|i| unsafe { core::ptr::read_volatile(isaretci.add(i)) } == 0)
}

#[panic_handler]
fn panik(bilgi: &PanicInfo) -> ! {
    x86_64::instructions::interrupts::disable();
    let _ = writeln!(seri::Seri, "\nÇEKİRDEK PANİĞİ: {}", bilgi);
    if let Some(mut ekran) = ekran::EKRAN.try_lock() {
        if let Some(e) = ekran.as_mut() {
            let _ = writeln!(e, "\nÇEKİRDEK PANİĞİ: {}", bilgi);
        }
    }
    loop {
        x86_64::instructions::hlt();
    }
}
