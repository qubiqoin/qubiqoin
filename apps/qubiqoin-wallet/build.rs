// Derived from Genoryn Krypton (apps/krypton-wallet/build.rs); see NOTICE.

fn main() {
    println!("cargo:rerun-if-changed=../../design/assets/icons/qubiqoin.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../design/assets/icons/qubiqoin.ico")
            .set("FileDescription", "QUBIQOIN Wallet")
            .set("ProductName", "QUBIQOIN")
            .set(
                "CompanyName",
                "QUBIQOIN contributors, Genoryn Krypton contributors",
            )
            .set("LegalCopyright", "MIT OR Apache-2.0");
        if std::env::var_os("CARGO_FEATURE_PREVIEW").is_some() {
            let version = (1u64 << 48) | (1u64 << 32) | 1;
            res.set("ProductName", "QUBIQOIN Wallet Preview")
                .set("ProductVersion", "1.1.0-preview.1")
                .set("FileVersion", "1.1.0-preview.1")
                .set_version_info(winresource::VersionInfo::PRODUCTVERSION, version)
                .set_version_info(winresource::VersionInfo::FILEVERSION, version);
        }
        if let Err(e) = res.compile() {
            println!("cargo:warning=icon not embedded: {e}");
        }
    }
}
