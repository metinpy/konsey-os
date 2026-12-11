//! Önyükleme imajı oluşturucu: derlenmiş çekirdekten disk imajları üretir.
//! Kullanım: boot <çekirdek-ikili-dosyası> <bios.img> [<uefi.img>]
//! - bios.img : eski BIOS ile açılır (QEMU/eski bilgisayarlar)
//! - uefi.img : UEFI ile açılır (modern bilgisayarlar). USB belleğe doğrudan yazılabilir (GPT + EFI sistem bölümü).
use std::{env, path::PathBuf, process};

fn main() {
    let mut args = env::args().skip(1);
    let (Some(kernel), Some(bios)) = (args.next(), args.next()) else {
        eprintln!("kullanım: boot <çekirdek> <bios.img> [<uefi.img>]");
        process::exit(2);
    };
    let uefi = args.next();
    let kernel = PathBuf::from(kernel);

    let bios = PathBuf::from(bios);
    if let Err(e) = bootloader::BiosBoot::new(&kernel).create_disk_image(&bios) {
        eprintln!("BIOS imajı oluşturulamadı: {e:#}");
        process::exit(1);
    }
    println!("BIOS imajı hazır: {}", bios.display());

    if let Some(uefi) = uefi {
        let uefi = PathBuf::from(uefi);
        if let Err(e) = bootloader::UefiBoot::new(&kernel).create_disk_image(&uefi) {
            eprintln!("UEFI imajı oluşturulamadı: {e:#}");
            process::exit(1);
        }
        println!("UEFI imajı hazır: {}", uefi.display());
    }
}
