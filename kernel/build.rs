//! JavaScript motorunu (QuickJS + js/motor.c) ayrı bir kullanıcı modu programı olarak derler.
use std::process::Command;

fn main() {
    let kok = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let cikti = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("motor.elf");
    println!("cargo:rerun-if-changed=../js/motor.c");
    println!("cargo:rerun-if-changed=../js/baglanti.ld");
    println!("cargo:rerun-if-changed=../vendor/quickjs");
    let mut c = Command::new("gcc");
    c.current_dir(&kok)
        .args(["-Os", "-static", "-nostdlib", "-ffreestanding", "-fno-pic", "-no-pie", "-mcmodel=kernel", "-fno-stack-protector"])
        .args(["-fno-builtin", "-fno-tree-loop-distribute-patterns", "-fno-asynchronous-unwind-tables", "-fcf-protection=none", "-s", "-w"])
        .args(["-D_GNU_SOURCE", "-DCONFIG_VERSION=\"2026-06-04\"", "-Ivendor/quickjs"])
        .args(["-Wl,-T,js/baglanti.ld", "-Wl,--build-id=none", "-Wl,-z,max-page-size=4096", "-o"])
        .arg(&cikti)
        .arg("js/motor.c");
    for f in ["quickjs", "libregexp", "libunicode", "cutils", "dtoa"] {
        c.arg(format!("vendor/quickjs/{f}.c"));
    }
    c.arg("-lgcc");
    assert!(c.status().expect("gcc çalıştırılamadı").success(), "JavaScript motoru derlenemedi");
}
