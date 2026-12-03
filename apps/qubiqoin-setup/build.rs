// Derived from Genoryn Krypton (apps/krypton-setup/build.rs); see NOTICE.

// Prepares what the installer embeds:
//
//   payload.zip   the release payload (a zip of the programs). Its path comes
//                 from QUBIQOIN_SETUP_PAYLOAD; without it an empty payload is
//                 embedded (a developer build, which says so and installs
//                 nothing).
//   palette.rs    the QUBIQOIN colours, read from design/assets/tokens.css,
//                 or a mirror of them if that file is absent.
//   qubiqoin.ico  the application icon from design/assets/icons, or empty.
//   icon.png      the same icon as a picture for the window, or empty.

#[path = "build/tokens.rs"]
mod tokens;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn copy_or_empty(source: &Path, target: &Path) -> bool {
    if source.is_file() {
        // Only an existing file is watched: cargo treats a watched path that
        // does not exist as always changed.
        println!("cargo::rerun-if-changed={}", source.display());
        std::fs::copy(source, target).unwrap_or_else(|e| panic!("copy {}: {e}", source.display()));
        true
    } else {
        std::fs::write(target, []).unwrap_or_else(|e| panic!("write {}: {e}", target.display()));
        false
    }
}

fn palette_source(values: &[[u8; 3]; 15]) -> String {
    let mut out = String::from("Palette::from_tokens([");
    for [r, g, b] in values {
        write!(out, "[{r}, {g}, {b}], ").unwrap();
    }
    out.push_str("])");
    out
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=build/tokens.rs");
    println!("cargo::rerun-if-env-changed=QUBIQOIN_SETUP_PAYLOAD");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let design = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("design")
        .join("assets");

    // Payload.
    let payload = out.join("payload.zip");
    let has_payload = match std::env::var("QUBIQOIN_SETUP_PAYLOAD") {
        Ok(path) if !path.is_empty() => {
            println!("cargo::rerun-if-changed={path}");
            let copied = std::fs::copy(&path, &payload)
                .unwrap_or_else(|e| panic!("copy payload {path}: {e}"));
            assert!(copied > 0, "the payload {path} is empty");
            true
        }
        _ => {
            std::fs::write(&payload, []).expect("write empty payload");
            false
        }
    };
    println!(
        "cargo::rustc-env=QUBIQOIN_SETUP_HAS_PAYLOAD={}",
        if has_payload { "1" } else { "0" }
    );

    // Palette.
    let tokens_file = design.join("tokens.css");
    let from_file = std::fs::read_to_string(&tokens_file).ok().and_then(|css| {
        println!("cargo::rerun-if-changed={}", tokens_file.display());
        Some((
            tokens::palette(&css, tokens::LIGHT_SELECTOR)?,
            tokens::palette(&css, tokens::DARK_SELECTOR)?,
        ))
    });
    if tokens_file.is_file() && from_file.is_none() {
        println!(
            "cargo::warning={} lacks a colour the installer uses; using the built-in mirror",
            tokens_file.display()
        );
    }
    let (light, dark) = from_file.unwrap_or((tokens::MIRROR_LIGHT, tokens::MIRROR_DARK));
    let palette = format!(
        "/// The light theme (`:root, [data-theme=\"light\"]` in design/assets/tokens.css).\n\
         pub const LIGHT: Palette = {};\n\
         /// The dark theme (`[data-theme=\"dark\"]` in design/assets/tokens.css).\n\
         pub const DARK: Palette = {};\n\
         /// Whether the colours were read from design/assets/tokens.css at build time.\n\
         #[allow(dead_code)]\n\
         pub const PALETTE_FROM_TOKENS: bool = {};\n",
        palette_source(&light),
        palette_source(&dark),
        from_file.is_some()
    );
    std::fs::write(out.join("palette.rs"), palette).expect("write palette.rs");

    // Icons. Their absence is not an error.
    let ico = design.join("icons").join("qubiqoin.ico");
    let has_ico = copy_or_empty(&ico, &out.join("qubiqoin.ico"));
    copy_or_empty(
        &design.join("icons").join("icon-192.png"),
        &out.join("icon.png"),
    );

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        if has_ico {
            res.set_icon(&ico.display().to_string());
        }
        res.set("FileDescription", "QUBIQOIN Wallet Setup")
            .set("ProductName", "QUBIQOIN Wallet")
            .set("CompanyName", "QUBIQOIN contributors")
            .set("LegalCopyright", "MIT OR Apache-2.0");
        if let Err(e) = res.compile() {
            println!("cargo::warning=version resource not embedded: {e}");
        }
    }
}
