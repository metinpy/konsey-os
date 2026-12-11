//! Önyükleme imajı oluşturucu: derlenmiş çekirdekten BIOS ile açılan bir disk imajı üretir.
//! Kullanım: boot <çekirdek-ikili-dosyası> <çıktı.img>
use std::{env, path::PathBuf, process};

fn main() {
    let mut args = env::args().skip(1);
    let (Some(kernel), Some(out)) = (args.next(), args.next()) else {
        eprintln!("kullanım: boot <çekirdek> <çıktı.img>");
        process::exit(2);
    };
    let kernel = PathBuf::from(kernel);
    let out = PathBuf::from(out);
    if let Err(e) = bootloader::BiosBoot::new(&kernel).create_disk_image(&out) {
        eprintln!("imaj oluşturulamadı: {e:#}");
        process::exit(1);
    }
    println!("imaj hazır: {}", out.display());
}
