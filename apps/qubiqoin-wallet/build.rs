// Derived from Genoryn Krypton (apps/krypton-wallet/build.rs); see NOTICE.

fn main() {
    println!("cargo:rerun-if-changed=../../design/assets/icons/qubiqoin.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../design/assets/icons/qubiqoin.ico")
            .set("FileDescription", "QCoin Wallet")
            .set("ProductName", "QCoin (QUBIQOIN)")
            .set(
                "CompanyName",
                "QUBIQOIN contributors, Genoryn Krypton contributors",
            )
            .set("LegalCopyright", "MIT OR Apache-2.0");
        if let Err(e) = res.compile() {
            println!("cargo:warning=icon not embedded: {e}");
        }
    }
}
