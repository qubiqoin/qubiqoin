//! How the built installer is loaded by Windows (audit finding QBQ-S-6).
//!
//! The DLLs in a program's import table are loaded before any code of the
//! program runs, so no call inside the program can protect them. What
//! protects them is a field of the program file itself, `DependentLoadFlags`
//! in the load configuration directory: with the value 0x800
//! (`LOAD_LIBRARY_SEARCH_SYSTEM32`) the loader looks for every imported DLL
//! in the Windows system folder only, never in the folder the installer was
//! started from.
//!
//! These tests read that field, and the import table, from the installer
//! that cargo built for this test run. They run nothing.
#![cfg(all(windows, target_env = "msvc"))]

use std::collections::BTreeSet;

/// The parts of a PE32+ image these tests need.
struct Image {
    bytes: Vec<u8>,
    /// `(virtual address, virtual size, file offset)` of every section.
    sections: Vec<(u32, u32, u32)>,
    /// `(virtual address, size)` of every data directory.
    directories: Vec<(u32, u32)>,
}

impl Image {
    fn u16(&self, at: usize) -> u16 {
        u16::from_le_bytes(self.bytes[at..at + 2].try_into().unwrap())
    }

    fn u32(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.bytes[at..at + 4].try_into().unwrap())
    }

    fn open(path: &str) -> Self {
        let mut image = Image {
            bytes: std::fs::read(path).unwrap(),
            sections: Vec::new(),
            directories: Vec::new(),
        };
        assert_eq!(&image.bytes[..2], b"MZ", "{path} is not a program");
        let pe = image.u32(0x3c) as usize;
        assert_eq!(&image.bytes[pe..pe + 4], b"PE\0\0");
        let section_count = image.u16(pe + 6) as usize;
        let optional_size = image.u16(pe + 20) as usize;
        let optional = pe + 24;
        assert_eq!(image.u16(optional), 0x20b, "a 64-bit program (PE32+)");
        let directory_count = image.u32(optional + 108) as usize;
        for index in 0..directory_count {
            let at = optional + 112 + 8 * index;
            image.directories.push((image.u32(at), image.u32(at + 4)));
        }
        let table = optional + optional_size;
        for index in 0..section_count {
            let at = table + 40 * index;
            image
                .sections
                .push((image.u32(at + 12), image.u32(at + 8), image.u32(at + 20)));
        }
        image
    }

    /// The file offset of a virtual address.
    fn offset(&self, address: u32) -> usize {
        let (start, _, file) = self
            .sections
            .iter()
            .find(|(start, size, _)| (*start..start + size).contains(&address))
            .unwrap_or_else(|| panic!("address {address:#x} is in no section"));
        (address - start + file) as usize
    }

    /// `DependentLoadFlags` of the load configuration directory.
    fn dependent_load_flags(&self) -> u16 {
        const LOAD_CONFIG: usize = 10;
        const DEPENDENT_LOAD_FLAGS: usize = 0x4e;
        let (address, _) = self.directories[LOAD_CONFIG];
        assert_ne!(address, 0, "the program has no load configuration");
        let at = self.offset(address);
        let size = self.u32(at) as usize;
        assert!(
            size >= DEPENDENT_LOAD_FLAGS + 2,
            "the load configuration ({size} bytes) has no DependentLoadFlags"
        );
        self.u16(at + DEPENDENT_LOAD_FLAGS)
    }

    /// The names of the DLLs in the import table, in lower case.
    fn imports(&self) -> BTreeSet<String> {
        const IMPORT: usize = 1;
        let (address, _) = self.directories[IMPORT];
        let mut names = BTreeSet::new();
        let mut at = self.offset(address);
        loop {
            let name = self.u32(at + 12);
            if name == 0 {
                break;
            }
            let start = self.offset(name);
            let end = start + self.bytes[start..].iter().position(|b| *b == 0).unwrap();
            names.insert(String::from_utf8_lossy(&self.bytes[start..end]).to_ascii_lowercase());
            at += 20;
        }
        names
    }
}

#[test]
fn imported_dlls_are_searched_in_the_system_folder_only() {
    let image = Image::open(env!("CARGO_BIN_EXE_qubiqoin-setup"));
    assert_eq!(
        image.dependent_load_flags(),
        0x800,
        "the installer is not linked with /DEPENDENTLOADFLAG:0x800: a DLL planted next to it \
         would be loaded before any of its code runs"
    );
    // The DLLs the audit named are still imported: the flag is what makes
    // that safe, not their absence.
    let imports = image.imports();
    assert!(imports.contains("kernel32.dll"), "{imports:?}");
    for name in &imports {
        assert!(
            !name.contains(['\\', '/', ':']),
            "{name}: an import is a plain DLL name"
        );
    }
}

/// A shipped installer does not need the Visual C++ runtime of the machine.
/// A developer build may; the build script refuses to embed a payload into
/// such a build.
#[test]
fn a_statically_linked_installer_does_not_import_the_c_runtime() {
    let image = Image::open(env!("CARGO_BIN_EXE_qubiqoin-setup"));
    let imports = image.imports();
    let runtime: Vec<&String> = imports
        .iter()
        .filter(|n| n.starts_with("vcruntime") || n.starts_with("msvcp"))
        .collect();
    if env!("QUBIQOIN_SETUP_STATIC_RUNTIME") == "1" {
        assert!(runtime.is_empty(), "{runtime:?}");
    } else {
        assert_eq!(
            env!("QUBIQOIN_SETUP_HAS_PAYLOAD"),
            "0",
            "an installer with a payload must be linked with the static C runtime"
        );
        eprintln!(
            "note: this is a developer build with the dynamic C runtime ({runtime:?}); a \
             packaged installer is built with -C target-feature=+crt-static"
        );
    }
}
