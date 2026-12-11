fn main() {
    // Kullanıcı programları çekirdeğin kullanıcı alanında (0xFFFF_FFFF_8010_0000) çalışacak şekilde bağlanır.
    let dizin = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg=-T{dizin}/link.ld");
    println!("cargo:rustc-link-arg=-zmax-page-size=0x1000");
    println!("cargo:rerun-if-changed=link.ld");
}
