# Third-party licenses

Everything in this repository that was not written for QUBIQOIN is listed here with its
license and its source. Add an entry in the same change that adds the material.

## Fonts

Shipped in `design/assets/fonts/` as WOFF2 files, with the license text of each family next
to them. The files are byte-identical to the ones in the upstream Genoryn Krypton repository
(`design/assets/fonts/`), from which they were copied. They are subsets (Latin, Latin
Extended, Cyrillic) selected in CSS by `unicode-range`. None of the three license texts
declares a Reserved Font Name.

| Family | Files | Version in the files | Copyright | License | Source |
|---|---|---|---|---|---|
| Space Grotesk | `space-grotesk-600.woff2`, `space-grotesk-700.woff2`, `space-grotesk-latin-ext.woff2` | 2.000 | Copyright 2020 The Space Grotesk Project Authors | SIL Open Font License 1.1, `design/assets/fonts/SpaceGrotesk-OFL.txt` | https://github.com/floriankarsten/space-grotesk |
| Inter | `inter-400.woff2`, `inter-600.woff2`, `inter-latin-ext.woff2`, `inter-cyrillic.woff2` | 4.001 | Copyright (c) 2016 The Inter Project Authors | SIL Open Font License 1.1, `design/assets/fonts/Inter-OFL.txt` | https://github.com/rsms/inter |
| JetBrains Mono | `jetbrains-mono-400.woff2`, `jetbrains-mono-latin-ext.woff2`, `jetbrains-mono-cyrillic.woff2` | 2.211 | Copyright 2020 The JetBrains Mono Project Authors | SIL Open Font License 1.1, `design/assets/fonts/JetBrainsMono-OFL.txt` | https://github.com/JetBrains/JetBrainsMono |

Where the fonts end up besides the font files themselves:

* **Outlines in the logo files.** The word QUBIQOIN in
  `design/assets/brand/qubiqoin-wordmark-*.svg` and `qubiqoin-lockup-horizontal-*.svg` is
  stored as outlines of Space Grotesk Bold glyphs, and the primary line in the lockups as
  outlines of Inter Regular glyphs. The Open Font License places no restriction on documents
  and artwork made with a font.
* **Text in generated images.** The social cards and README banners in
  `design/assets/icons/` and the PNG copies of the wordmarks are drawn from the same
  outlines.
* **The brand kit.** `design/dist/qubiqoin-brand-kit.zip` (a build output, not tracked)
  bundles the five Latin font files used by its `brand-guide.html` together with the three
  license texts, as the license requires when the fonts are redistributed.

The license texts must stay next to the font files wherever the files are copied, including
the wallet's bundle and the deployed websites.

## Q-ID cards, country flags and founder portrait

* `website/shared/qrcode.js` uses the matrix encoder from
  [qrcode-generator 2.0.4](https://github.com/kazuhikoarase/qrcode-generator),
  copyright 2009 Kazuhiko Arase. MIT terms are in `website/shared/qrcode-license.txt`.
  The source is the npm distribution's `dist/qrcode.mjs` with the legacy encoding
  and rendering helpers removed and a local ASCII matrix adapter.
* `website/shared/flags.woff2` is the unmodified Twemoji Country Flags font from
  [country-flag-emoji-polyfill 0.1.10](https://github.com/talkjs/country-flag-emoji-polyfill).
  The Twemoji art by Twitter, Inc. and contributors is distributed under
  [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). See `website/shared/flags-license.txt`.
* `website/shared/img/zarazi.webp` is Genoryn Krypton's
  [Zarazi avatar](https://github.com/genoryn/genoryn/blob/fe3748300b4f80e9ab0d369c65218b70843aac4c/website/assets/author/zarazi-avatar-320.webp),
  copyright 2026 Genoryn Krypton contributors. The asset is unmodified, displayed with
  the site's colour treatment. See `website/shared/img/zarazi-license.txt` for the MIT terms.

## Upstream project: Genoryn Krypton

QUBIQOIN is derived from Genoryn Krypton (see `NOTICE` and `docs/source-baseline.md`), which
is licensed under Apache-2.0 or MIT at the user's option (`LICENSE-APACHE`, `LICENSE-MIT`).
In the design system the following files are adapted from files of that project and stay
under the same terms:

| File here | Adapted from (upstream `design/assets/`) | What was kept |
|---|---|---|
| `design/assets/tokens.css` | `tokens.css` | The token names and the file's structure; the `@font-face` rules, rewritten to one rule per weight. All colour values are new. |
| `design/assets/fx.css` | `fx.css` | The class names and the structure of surfaces, controls, charts and the search panel. |
| `design/assets/fx.js` | `fx.js` | The background layer, the scroll reveal and the cursor light. |
| `design/assets/theme-init.js` | `theme-init.js` | The idea and the weak-device rule; the script was rewritten. |

Nothing of the upstream logo is used: the QUBIQOIN mark, tiles, wordmark, loader, social
images and the grain tile (`design/assets/noise.png`, generated from a fixed random seed)
are original QUBIQOIN work.

## Fonts embedded in the Windows installer

The setup window (`apps/qubiqoin-setup`) is drawn with egui, whose crate
`epaint_default_fonts` 0.29.1 compiles four font files into the installer. They are not the
project's own fonts (the section above) and they are not in this repository; they come with
the crate from crates.io. The crate declares
`(MIT OR Apache-2.0) AND OFL-1.1 AND LicenseRef-UFL-1.0`.

| Font file in the installer | Version and copyright, as stated in the file | License | License text here |
|---|---|---|---|
| `Ubuntu-Light.ttf` | 0.83. Copyright 2011 Canonical Ltd. | Ubuntu Font Licence 1.0 | `docs/third-party/installer-fonts/Ubuntu-UFL-1.0.txt` |
| `NotoEmoji-Regular.ttf` | 1.05. Copyright 2013 Google Inc. | SIL Open Font License 1.1 | `docs/third-party/installer-fonts/NotoEmoji-OFL-1.1.txt` |
| `Hack-Regular.ttf` | 3.003. Copyright (c) 2018 Source Foundry Authors / Copyright (c) 2003 by Bitstream, Inc. | MIT, and the Bitstream Vera License for the Vera part | `docs/third-party/installer-fonts/Hack-LICENSE.txt` |
| `emoji-icon-font.ttf` | 1.1. Copyright (c) 2014 John Slegers (from the license text; the file carries no copyright string) | MIT | `docs/third-party/installer-fonts/emoji-icon-font-MIT.txt` |

The four texts are byte-identical copies of the files in the crate's `fonts/` folder. The
Ubuntu Font Licence and the Open Font License both allow a font to be embedded in a program
and redistributed with it, and both require that the licence stays with the font: the four
texts therefore have to be shipped with every installer, in the payload's folder
`licenses/installer-fonts/`, next to the license texts of the project's own fonts. Putting
them there is a step of packaging (`deploy/packaging`), which does not do it yet. The Ubuntu Font Licence does not allow
the font to be released under another licence and reserves the name "Ubuntu" for unmodified
versions; the installer uses the file unmodified.

`cargo deny` allows these two font licences for this one crate only (`deny.toml`,
`[licenses] exceptions`).

## Country table of the DNA Map (DB-IP IP to Country Lite)

The release packages carry a table of IP address ranges by country, with which the DNA counts
the DNAs it observes per country on its network map (`apps/qubiqoind/src/geo.rs`,
`docs/spec/api.md` section 8). It is **not in this repository**: the release build fetches it
(`tools/dev/launch/geo-table.ps1`) and the release notes name its month and SHA-256.

| | |
|---|---|
| Data | DB-IP "IP to Country Lite" database, CSV, the release of the month the package was built (`dbip-country-lite-YYYY-MM.csv`) |
| In the packages | Windows installer and portable archive: `geo\dbip-country-lite.csv` next to the programs. Linux: `/usr/share/qubiqoin/geo/dbip-country-lite.csv` in the `.deb`, `geo/dbip-country-lite.csv` in the `.tar.gz` |
| Copyright | DB-IP.com (Eris Networks S.A.S., France), https://db-ip.com |
| License | Creative Commons Attribution 4.0 International (CC BY 4.0), https://creativecommons.org/licenses/by/4.0/ (legal code: https://creativecommons.org/licenses/by/4.0/legalcode) |
| Attribution | **IP Geolocation by DB-IP** (https://db-ip.com) |
| Source | https://db-ip.com/db/download/ip-to-country-lite, downloaded from `https://download.db-ip.com/free/dbip-country-lite-YYYY-MM.csv.gz` |
| Changes | None. The file is distributed unmodified: it is only unzipped from the published `.csv.gz`, and its MD5 and SHA-1 are the ones DB-IP publishes for the CSV |

DB-IP asks for attribution, with a link to DB-IP.com, wherever results from the database are
displayed or used. The desktop wallet shows the line above under its DNA Map, and every DNA
started with the table reports it as `geography_attribution` of `GET /v1/netmap` (the wallet
starts its DNA with `--geo-attribution "IP Geolocation by DB-IP (https://db-ip.com)"`). The
licence comes with no warranty: the data is approximate, and a country may be wrong.

## Rust crates

Every QUBIQOIN program is a Rust program and contains code of crates from crates.io. The
table below lists the crates that are linked into the programs of the workspace: the normal
dependencies of every workspace crate on 64-bit Windows and 64-bit Linux, as `Cargo.lock`
resolves them. Crates that are used only by tests, only by build scripts, or that are
procedural macros (they run inside the compiler) are not in any program and are not listed.

The table is generated from `Cargo.lock`. To regenerate it after the lock file changed:

```text
python tools/dev/third-party-crates.py --write
```

CI fails when the table does not match the lock file (`--check`). `cargo deny check` (the
file `deny.toml`) is what refuses a crate whose licence is not on the allowed list; the table
is the record of what is shipped.

All licences in the table are permissive. Those that offer MIT or Apache-2.0 are covered by
the project's own `LICENSE-MIT`, `LICENSE-APACHE` and `NOTICE`. The others are listed
separately below the summary: a binary distribution has to carry their notices. The license
text of every crate is in the crate's source, which cargo keeps under
`~/.cargo/registry/src/`. Collecting those texts into the payload's `licenses/` folder is a
step of packaging that does not exist yet; until it does, a binary distribution is not
complete in this respect.

<!-- rust-crates:begin (generated by tools/dev/third-party-crates.py; do not edit by hand) -->

349 crates from crates.io are linked into the programs of the workspace.

| Licence expression | Crates |
|---|---|
| MIT OR Apache-2.0 | 165 |
| MIT | 70 |
| Apache-2.0 | 18 |
| Apache-2.0 OR MIT | 18 |
| Unicode-3.0 | 15 |
| CC0-1.0 | 12 |
| MIT OR Apache-2.0 OR Zlib | 5 |
| MIT/Apache-2.0 | 5 |
| Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | 4 |
| ISC | 4 |
| Unlicense OR MIT | 4 |
| BSD-3-Clause | 3 |
| CC0-1.0 OR MIT-0 OR Apache-2.0 | 3 |
| Apache-2.0 OR ISC OR MIT | 2 |
| BSD-3-Clause OR Apache-2.0 | 2 |
| BSL-1.0 | 2 |
| MIT OR Zlib OR Apache-2.0 | 2 |
| Zlib OR Apache-2.0 OR MIT | 2 |
| (MIT OR Apache-2.0) AND OFL-1.1 AND LicenseRef-UFL-1.0 | 1 |
| (MIT OR Apache-2.0) AND Unicode-3.0 | 1 |
| 0BSD OR MIT OR Apache-2.0 | 1 |
| Apache-2.0 / MIT | 1 |
| Apache-2.0 AND ISC | 1 |
| Apache-2.0 AND MIT | 1 |
| Apache-2.0 OR BSL-1.0 | 1 |
| BSD-2-Clause OR Apache-2.0 OR MIT | 1 |
| CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception | 1 |
| CDLA-Permissive-2.0 | 1 |
| MIT AND BSD-3-Clause | 1 |
| MITNFA | 1 |
| Zlib | 1 |

Crates that cannot be used under MIT or Apache-2.0 alone, so that their own licence
notice has to be shipped with every program that contains them (42):

`base58ck` (CC0-1.0), `bip39` (CC0-1.0), `bitcoin-consensus-encoding` (CC0-1.0), `bitcoin-internals` (CC0-1.0), `bitcoin-io` (CC0-1.0), `bitcoin-units` (CC0-1.0), `bitcoin_hashes` (CC0-1.0), `bitcoin` (CC0-1.0), `clipboard-win` (BSL-1.0), `curve25519-dalek` (BSD-3-Clause), `dpi` (Apache-2.0 AND MIT), `epaint_default_fonts` ((MIT OR Apache-2.0) AND OFL-1.1 AND LicenseRef-UFL-1.0), `error-code` (BSL-1.0), `hex-conservative` (CC0-1.0), `hex_lit` (MITNFA), `icu_collections` (Unicode-3.0), `icu_locale_core` (Unicode-3.0), `icu_normalizer_data` (Unicode-3.0), `icu_normalizer` (Unicode-3.0), `icu_properties_data` (Unicode-3.0), `icu_properties` (Unicode-3.0), `icu_provider` (Unicode-3.0), `libloading` (ISC), `litemap` (Unicode-3.0), `matchit` (MIT AND BSD-3-Clause), `potential_utf` (Unicode-3.0), `ring` (Apache-2.0 AND ISC), `rustls-webpki` (ISC), `secp256k1-sys` (CC0-1.0), `secp256k1` (CC0-1.0), `subtle` (BSD-3-Clause), `tinystr` (Unicode-3.0), `unicode-normalization` ((MIT OR Apache-2.0) AND Unicode-3.0), `untrusted` (ISC), `webpki-roots` (CDLA-Permissive-2.0), `writeable` (Unicode-3.0), `x25519-dalek` (BSD-3-Clause), `yoke` (Unicode-3.0), `zerofrom` (Unicode-3.0), `zerotrie` (Unicode-3.0), `zerovec` (Unicode-3.0), `zlib-rs` (Zlib).

| Crate | Version | Licence | Linked on |
|---|---|---|---|
| `ab_glyph` | 0.2.33 | Apache-2.0 | both |
| `ab_glyph_rasterizer` | 0.1.10 | Apache-2.0 | both |
| `adler2` | 2.0.1 | 0BSD OR MIT OR Apache-2.0 | both |
| `aead` | 0.5.2 | MIT OR Apache-2.0 | both |
| `ahash` | 0.8.15 | MIT OR Apache-2.0 | both |
| `aho-corasick` | 1.1.5 | Unlicense OR MIT | both |
| `anstream` | 1.0.1 | MIT OR Apache-2.0 | both |
| `anstyle` | 1.0.15 | MIT OR Apache-2.0 | both |
| `anstyle-parse` | 1.0.1 | MIT OR Apache-2.0 | both |
| `anstyle-query` | 1.1.6 | MIT OR Apache-2.0 | both |
| `anstyle-wincon` | 3.0.12 | MIT OR Apache-2.0 | Windows |
| `anyhow` | 1.0.105 | MIT OR Apache-2.0 | both |
| `arboard` | 3.7.0 | MIT OR Apache-2.0 | both |
| `argon2` | 0.5.3 | MIT OR Apache-2.0 | both |
| `arrayvec` | 0.7.8 | MIT OR Apache-2.0 | both |
| `as-raw-xcb-connection` | 1.0.1 | MIT OR Apache-2.0 | Linux |
| `atomic-waker` | 1.1.2 | Apache-2.0 OR MIT | both |
| `axum` | 0.8.9 | MIT | both |
| `axum-core` | 0.5.6 | MIT | both |
| `base58ck` | 0.1.101 | CC0-1.0 | both |
| `base64` | 0.22.1 | MIT OR Apache-2.0 | both |
| `base64` | 0.23.1 | MIT OR Apache-2.0 | both |
| `base64ct` | 1.8.3 | Apache-2.0 OR MIT | both |
| `bech32` | 0.11.1 | MIT | both |
| `bip39` | 2.2.2 | CC0-1.0 | both |
| `bitcoin` | 0.32.102 | CC0-1.0 | both |
| `bitcoin-consensus-encoding` | 1.3.0 | CC0-1.0 | both |
| `bitcoin-internals` | 0.7.0 | CC0-1.0 | both |
| `bitcoin-io` | 0.1.101 | CC0-1.0 | both |
| `bitcoin-units` | 0.1.101 | CC0-1.0 | both |
| `bitcoin_hashes` | 0.14.101 | CC0-1.0 | both |
| `bitcoinconsensus` | 0.105.0+25.1 | Apache-2.0 | both |
| `bitflags` | 1.3.2 | MIT/Apache-2.0 | both |
| `bitflags` | 2.13.2 | MIT OR Apache-2.0 | both |
| `blake2` | 0.10.6 | MIT OR Apache-2.0 | both |
| `blake3` | 1.8.7 | CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception | both |
| `block-buffer` | 0.10.4 | MIT OR Apache-2.0 | both |
| `bumpalo` | 3.20.4 | MIT OR Apache-2.0 | both |
| `bytemuck` | 1.25.2 | Zlib OR Apache-2.0 OR MIT | both |
| `byteorder` | 1.5.1 | Unlicense OR MIT | Windows |
| `byteorder-lite` | 0.1.0 | Unlicense OR MIT | both |
| `bytes` | 1.12.2 | MIT | both |
| `calloop` | 0.13.0 | MIT | Linux |
| `calloop` | 0.14.5 | MIT | Linux |
| `calloop-wayland-source` | 0.3.0 | MIT | Linux |
| `calloop-wayland-source` | 0.4.1 | MIT | Linux |
| `cfg-if` | 1.0.5 | MIT OR Apache-2.0 | both |
| `chacha20` | 0.10.2 | MIT OR Apache-2.0 | both |
| `chacha20` | 0.9.1 | Apache-2.0 OR MIT | both |
| `chacha20poly1305` | 0.10.1 | Apache-2.0 OR MIT | both |
| `cipher` | 0.4.4 | MIT OR Apache-2.0 | both |
| `cl3` | 0.13.2 | Apache-2.0 | both |
| `clap` | 4.6.7 | MIT OR Apache-2.0 | both |
| `clap_builder` | 4.6.7 | MIT OR Apache-2.0 | both |
| `clap_lex` | 1.1.2 | MIT OR Apache-2.0 | both |
| `clipboard-win` | 5.4.3 | BSL-1.0 | Windows |
| `colorchoice` | 1.0.6 | MIT OR Apache-2.0 | both |
| `constant_time_eq` | 0.4.2 | CC0-1.0 OR MIT-0 OR Apache-2.0 | both |
| `constant_time_eq` | 0.6.2 | CC0-1.0 OR MIT-0 OR Apache-2.0 | both |
| `cookie` | 0.18.3 | MIT OR Apache-2.0 | Windows |
| `cpufeatures` | 0.2.17 | MIT OR Apache-2.0 | both |
| `cpufeatures` | 0.3.1 | MIT OR Apache-2.0 | both |
| `crc32fast` | 1.5.6 | MIT OR Apache-2.0 | both |
| `crossbeam-channel` | 0.5.17 | MIT OR Apache-2.0 | Windows |
| `crossbeam-deque` | 0.8.8 | MIT OR Apache-2.0 | both |
| `crossbeam-epoch` | 0.9.21 | MIT OR Apache-2.0 | both |
| `crossbeam-utils` | 0.8.23 | MIT OR Apache-2.0 | both |
| `crypto-common` | 0.1.7 | MIT OR Apache-2.0 | both |
| `cudarc` | 0.19.10 | MIT OR Apache-2.0 | both |
| `cursor-icon` | 1.2.0 | MIT OR Apache-2.0 OR Zlib | both |
| `curve25519-dalek` | 4.1.3 | BSD-3-Clause | both |
| `data-encoding` | 2.11.1 | MIT | both |
| `deranged` | 0.5.9 | MIT OR Apache-2.0 | Windows |
| `digest` | 0.10.7 | MIT OR Apache-2.0 | both |
| `dlib` | 0.5.3 | MIT | Linux |
| `dlopen2` | 0.9.0 | MIT | both |
| `downcast-rs` | 1.2.1 | MIT/Apache-2.0 | Linux |
| `dpi` | 0.1.2 | Apache-2.0 AND MIT | both |
| `dunce` | 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 | Windows |
| `ecolor` | 0.29.1 | MIT OR Apache-2.0 | both |
| `eframe` | 0.29.1 | MIT OR Apache-2.0 | both |
| `egui` | 0.29.1 | MIT OR Apache-2.0 | both |
| `egui-winit` | 0.29.1 | MIT OR Apache-2.0 | both |
| `egui_glow` | 0.29.1 | MIT OR Apache-2.0 | both |
| `either` | 1.19.0 | MIT OR Apache-2.0 | both |
| `emath` | 0.29.1 | MIT OR Apache-2.0 | both |
| `epaint` | 0.29.1 | MIT OR Apache-2.0 | both |
| `epaint_default_fonts` | 0.29.1 | (MIT OR Apache-2.0) AND OFL-1.1 AND LicenseRef-UFL-1.0 | both |
| `equivalent` | 1.0.3 | Apache-2.0 OR MIT | both |
| `errno` | 0.3.15 | MIT OR Apache-2.0 | Linux |
| `error-code` | 3.4.0 | BSL-1.0 | Windows |
| `fdeflate` | 0.3.7 | MIT OR Apache-2.0 | both |
| `fips203` | 0.4.3 | MIT OR Apache-2.0 | both |
| `fips204` | 0.4.6 | MIT OR Apache-2.0 | both |
| `fips205` | 0.4.1 | MIT OR Apache-2.0 | both |
| `flate2` | 1.1.11 | MIT OR Apache-2.0 | both |
| `fnv` | 1.0.7 | Apache-2.0 / MIT | both |
| `form_urlencoded` | 1.2.3 | MIT OR Apache-2.0 | both |
| `fs4` | 1.1.1 | MIT OR Apache-2.0 | both |
| `futures` | 0.3.34 | MIT OR Apache-2.0 | both |
| `futures-channel` | 0.3.34 | MIT OR Apache-2.0 | both |
| `futures-core` | 0.3.34 | MIT OR Apache-2.0 | both |
| `futures-executor` | 0.3.34 | MIT OR Apache-2.0 | both |
| `futures-io` | 0.3.34 | MIT OR Apache-2.0 | both |
| `futures-sink` | 0.3.34 | MIT OR Apache-2.0 | both |
| `futures-task` | 0.3.34 | MIT OR Apache-2.0 | both |
| `futures-util` | 0.3.34 | MIT OR Apache-2.0 | both |
| `generic-array` | 0.14.7 | MIT | both |
| `gethostname` | 1.1.0 | Apache-2.0 | Linux |
| `getrandom` | 0.2.17 | MIT OR Apache-2.0 | both |
| `getrandom` | 0.3.4 | MIT OR Apache-2.0 | both |
| `getrandom` | 0.4.3 | MIT OR Apache-2.0 | both |
| `glow` | 0.14.2 | MIT OR Apache-2.0 OR Zlib | both |
| `glutin` | 0.32.3 | Apache-2.0 | both |
| `glutin-winit` | 0.5.0 | MIT | both |
| `glutin_egl_sys` | 0.7.1 | Apache-2.0 | both |
| `glutin_glx_sys` | 0.6.1 | Apache-2.0 | Linux |
| `glutin_wgl_sys` | 0.6.1 | Apache-2.0 | Windows |
| `h2` | 0.4.21 | MIT | both |
| `hashbrown` | 0.17.2 | MIT OR Apache-2.0 | both |
| `hex` | 0.4.3 | MIT OR Apache-2.0 | both |
| `hex-conservative` | 0.2.3 | CC0-1.0 | both |
| `hex-conservative` | 1.3.0 | CC0-1.0 | both |
| `hex_lit` | 0.1.1 | MITNFA | both |
| `http` | 1.6.0 | MIT OR Apache-2.0 | both |
| `http-body` | 1.1.0 | MIT | both |
| `http-body-util` | 0.1.5 | MIT | both |
| `httparse` | 1.10.1 | MIT OR Apache-2.0 | both |
| `httpdate` | 1.0.3 | MIT OR Apache-2.0 | both |
| `hyper` | 1.13.0 | MIT | both |
| `hyper-rustls` | 0.27.10 | Apache-2.0 OR ISC OR MIT | both |
| `hyper-util` | 0.1.21 | MIT | both |
| `icu_collections` | 2.4.0 | Unicode-3.0 | both |
| `icu_locale_core` | 2.4.0 | Unicode-3.0 | both |
| `icu_normalizer` | 2.4.0 | Unicode-3.0 | both |
| `icu_normalizer_data` | 2.4.0 | Unicode-3.0 | both |
| `icu_properties` | 2.4.0 | Unicode-3.0 | both |
| `icu_properties_data` | 2.4.0 | Unicode-3.0 | both |
| `icu_provider` | 2.4.0 | Unicode-3.0 | both |
| `idna` | 1.1.0 | MIT OR Apache-2.0 | both |
| `idna_adapter` | 1.2.2 | Apache-2.0 OR MIT | both |
| `igd-next` | 0.18.0 | MIT | both |
| `image` | 0.25.10 | MIT OR Apache-2.0 | both |
| `indexmap` | 2.14.2 | Apache-2.0 OR MIT | both |
| `inout` | 0.1.4 | MIT OR Apache-2.0 | both |
| `ipnet` | 2.12.3 | MIT OR Apache-2.0 | both |
| `is_terminal_polyfill` | 1.70.2 | MIT OR Apache-2.0 | both |
| `itoa` | 1.0.18 | MIT OR Apache-2.0 | both |
| `keccak` | 0.1.6 | Apache-2.0 OR MIT | both |
| `lazy_static` | 1.5.1 | MIT OR Apache-2.0 | both |
| `libc` | 0.2.191 | MIT OR Apache-2.0 | both |
| `libloading` | 0.8.9 | ISC | both |
| `libloading` | 0.9.0 | ISC | both |
| `linux-raw-sys` | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Linux |
| `linux-raw-sys` | 0.4.15 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Linux |
| `litemap` | 0.8.3 | Unicode-3.0 | both |
| `lock_api` | 0.4.14 | MIT OR Apache-2.0 | both |
| `log` | 0.4.35 | MIT OR Apache-2.0 | both |
| `lru-slab` | 0.1.3 | MIT OR Apache-2.0 OR Zlib | both |
| `mac-addr` | 0.3.0 | MIT | both |
| `matchers` | 0.2.0 | MIT | both |
| `matchit` | 0.8.4 | MIT AND BSD-3-Clause | both |
| `memchr` | 2.8.3 | Unlicense OR MIT | both |
| `memmap2` | 0.9.12 | MIT OR Apache-2.0 | Linux |
| `memoffset` | 0.9.1 | MIT | both |
| `mime` | 0.3.18 | MIT OR Apache-2.0 | both |
| `miniz_oxide` | 0.8.9 | MIT OR Zlib OR Apache-2.0 | both |
| `miniz_oxide` | 0.9.1 | MIT OR Zlib OR Apache-2.0 | both |
| `mio` | 1.2.5 | MIT | both |
| `moxcms` | 0.8.1 | BSD-3-Clause OR Apache-2.0 | both |
| `mslnk` | 0.1.8 | MIT | Windows |
| `netdev` | 0.48.1 | MIT | both |
| `netlink-packet-core` | 0.9.0 | MIT | Linux |
| `netlink-packet-route` | 0.33.0 | MIT | Linux |
| `netlink-sys` | 0.9.0 | MIT | Linux |
| `nohash-hasher` | 0.2.0 | Apache-2.0 OR MIT | both |
| `nu-ansi-term` | 0.50.3 | MIT | both |
| `num-conv` | 0.2.2 | MIT OR Apache-2.0 | Windows |
| `num-traits` | 0.2.19 | MIT OR Apache-2.0 | both |
| `num_cpus` | 1.17.0 | MIT OR Apache-2.0 | both |
| `once_cell` | 1.21.4 | MIT OR Apache-2.0 | both |
| `once_cell_polyfill` | 1.70.2 | MIT OR Apache-2.0 | Windows |
| `opaque-debug` | 0.3.1 | MIT OR Apache-2.0 | both |
| `opencl-sys` | 0.6.5 | Apache-2.0 | both |
| `opencl3` | 0.12.4 | Apache-2.0 | both |
| `owned_ttf_parser` | 0.25.3 | Apache-2.0 | both |
| `parking_lot` | 0.12.5 | MIT OR Apache-2.0 | both |
| `parking_lot_core` | 0.9.12 | MIT OR Apache-2.0 | both |
| `password-hash` | 0.5.0 | MIT OR Apache-2.0 | both |
| `percent-encoding` | 2.3.2 | MIT OR Apache-2.0 | both |
| `pin-project-lite` | 0.2.19 | Apache-2.0 OR MIT | both |
| `png` | 0.17.16 | MIT OR Apache-2.0 | both |
| `png` | 0.18.1 | MIT OR Apache-2.0 | both |
| `polling` | 3.12.0 | Apache-2.0 OR MIT | Linux |
| `poly1305` | 0.8.0 | Apache-2.0 OR MIT | both |
| `potential_utf` | 0.1.6 | Unicode-3.0 | both |
| `powerfmt` | 0.2.1 | MIT OR Apache-2.0 | Windows |
| `ppv-lite86` | 0.2.21 | MIT OR Apache-2.0 | both |
| `pxfm` | 0.1.30 | BSD-3-Clause OR Apache-2.0 | both |
| `qrcode` | 0.14.1 | MIT OR Apache-2.0 | both |
| `quinn` | 0.11.12 | MIT OR Apache-2.0 | both |
| `quinn-proto` | 0.11.19 | MIT OR Apache-2.0 | both |
| `quinn-udp` | 0.5.16 | MIT OR Apache-2.0 | both |
| `rand` | 0.10.4 | MIT OR Apache-2.0 | both |
| `rand` | 0.8.8 | MIT OR Apache-2.0 | both |
| `rand` | 0.9.5 | MIT OR Apache-2.0 | both |
| `rand_chacha` | 0.3.1 | MIT OR Apache-2.0 | both |
| `rand_chacha` | 0.9.0 | MIT OR Apache-2.0 | both |
| `rand_core` | 0.10.1 | MIT OR Apache-2.0 | both |
| `rand_core` | 0.6.4 | MIT OR Apache-2.0 | both |
| `rand_core` | 0.9.5 | MIT OR Apache-2.0 | both |
| `rand_pcg` | 0.10.3 | MIT OR Apache-2.0 | both |
| `raw-window-handle` | 0.6.2 | MIT OR Apache-2.0 OR Zlib | both |
| `rayon` | 1.12.0 | MIT OR Apache-2.0 | both |
| `rayon-core` | 1.13.0 | MIT OR Apache-2.0 | both |
| `redb` | 2.6.4 | MIT OR Apache-2.0 | both |
| `regex-automata` | 0.4.19 | MIT OR Apache-2.0 | both |
| `regex-syntax` | 0.8.12 | MIT OR Apache-2.0 | both |
| `reqwest` | 0.12.28 | MIT OR Apache-2.0 | both |
| `ring` | 0.17.14 | Apache-2.0 AND ISC | both |
| `rpassword` | 7.5.5 | Apache-2.0 | both |
| `rtoolbox` | 0.0.6 | Apache-2.0 | both |
| `rustc-hash` | 2.1.3 | Apache-2.0 OR MIT | both |
| `rustix` | 0.38.44 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Linux |
| `rustix` | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Linux |
| `rustls` | 0.23.48 | Apache-2.0 OR ISC OR MIT | both |
| `rustls-pki-types` | 1.16.0 | MIT OR Apache-2.0 | both |
| `rustls-webpki` | 0.103.17 | ISC | both |
| `ryu` | 1.0.23 | Apache-2.0 OR BSL-1.0 | both |
| `scoped-tls` | 1.0.1 | MIT/Apache-2.0 | Linux |
| `scopeguard` | 1.2.0 | MIT OR Apache-2.0 | both |
| `secp256k1` | 0.29.1 | CC0-1.0 | both |
| `secp256k1-sys` | 0.10.1 | CC0-1.0 | both |
| `serde` | 1.0.230 | MIT OR Apache-2.0 | both |
| `serde_core` | 1.0.230 | MIT OR Apache-2.0 | both |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | both |
| `serde_path_to_error` | 0.1.20 | MIT OR Apache-2.0 | both |
| `serde_urlencoded` | 0.7.1 | MIT/Apache-2.0 | both |
| `sha1` | 0.10.7 | MIT OR Apache-2.0 | both |
| `sha2` | 0.10.9 | MIT OR Apache-2.0 | both |
| `sha3` | 0.10.9 | MIT OR Apache-2.0 | both |
| `sharded-slab` | 0.1.7 | MIT | both |
| `signal-hook-registry` | 1.4.8 | MIT OR Apache-2.0 | Linux |
| `simd-adler32` | 0.3.10 | MIT | both |
| `slab` | 0.4.12 | MIT | both |
| `smallvec` | 1.16.4 | MIT OR Apache-2.0 | both |
| `smithay-client-toolkit` | 0.19.2 | MIT | Linux |
| `smithay-client-toolkit` | 0.20.0 | MIT | Linux |
| `smithay-clipboard` | 0.7.3 | MIT | Linux |
| `smol_str` | 0.2.2 | MIT OR Apache-2.0 | both |
| `socket2` | 0.6.5 | MIT OR Apache-2.0 | both |
| `stable_deref_trait` | 1.2.1 | MIT OR Apache-2.0 | both |
| `static_assertions` | 1.1.0 | MIT OR Apache-2.0 | both |
| `strsim` | 0.11.1 | MIT | both |
| `subtle` | 2.6.1 | BSD-3-Clause | both |
| `sync_wrapper` | 1.0.2 | Apache-2.0 | both |
| `tao` | 0.37.3 | Apache-2.0 | Windows |
| `thiserror` | 1.0.69 | MIT OR Apache-2.0 | Linux |
| `thiserror` | 2.0.21 | MIT OR Apache-2.0 | both |
| `thread_local` | 1.1.10 | MIT OR Apache-2.0 | both |
| `time` | 0.3.55 | MIT OR Apache-2.0 | Windows |
| `time-core` | 0.1.9 | MIT OR Apache-2.0 | Windows |
| `tinystr` | 0.8.5 | Unicode-3.0 | both |
| `tinyvec` | 1.13.3 | Zlib OR Apache-2.0 OR MIT | both |
| `tokio` | 1.54.1 | MIT | both |
| `tokio-rustls` | 0.26.6 | MIT OR Apache-2.0 | both |
| `tokio-tungstenite` | 0.29.0 | MIT | both |
| `tokio-util` | 0.7.20 | MIT | both |
| `tower` | 0.5.3 | MIT | both |
| `tower-http` | 0.6.11 | MIT | both |
| `tower-layer` | 0.3.3 | MIT | both |
| `tower-service` | 0.3.3 | MIT | both |
| `tracing` | 0.1.44 | MIT | both |
| `tracing-core` | 0.1.36 | MIT | both |
| `tracing-log` | 0.2.0 | MIT | both |
| `tracing-subscriber` | 0.3.23 | MIT | both |
| `trash` | 5.4.0 | MIT | Windows |
| `try-lock` | 0.2.5 | MIT | both |
| `ttf-parser` | 0.25.1 | MIT OR Apache-2.0 | both |
| `tungstenite` | 0.29.0 | MIT OR Apache-2.0 | both |
| `typed-path` | 0.13.0 | MIT OR Apache-2.0 | both |
| `typenum` | 1.20.1 | MIT OR Apache-2.0 | both |
| `unicode-normalization` | 0.1.26 | (MIT OR Apache-2.0) AND Unicode-3.0 | both |
| `unicode-segmentation` | 1.13.3 | MIT OR Apache-2.0 | Windows |
| `universal-hash` | 0.5.1 | MIT OR Apache-2.0 | both |
| `untrusted` | 0.9.0 | ISC | both |
| `url` | 2.5.9 | MIT OR Apache-2.0 | both |
| `utf8_iter` | 1.1.0 | Apache-2.0 OR MIT | both |
| `utf8parse` | 0.2.2 | Apache-2.0 OR MIT | both |
| `utf_types` | 1.0.0 | Apache-2.0 OR MIT | both |
| `want` | 0.3.2 | MIT | both |
| `wayland-backend` | 0.3.17 | MIT | Linux |
| `wayland-client` | 0.31.15 | MIT | Linux |
| `wayland-csd-frame` | 0.3.0 | MIT | Linux |
| `wayland-cursor` | 0.31.14 | MIT | Linux |
| `wayland-protocols` | 0.32.13 | MIT | Linux |
| `wayland-protocols-experimental` | 20250721.0.1 | MIT | Linux |
| `wayland-protocols-misc` | 0.3.12 | MIT | Linux |
| `wayland-protocols-plasma` | 0.3.12 | MIT | Linux |
| `wayland-protocols-wlr` | 0.3.12 | MIT | Linux |
| `wayland-sys` | 0.31.11 | MIT | Linux |
| `web-time` | 1.1.0 | MIT OR Apache-2.0 | both |
| `webbrowser` | 1.2.8 | MIT OR Apache-2.0 | both |
| `webpki-roots` | 1.0.12 | CDLA-Permissive-2.0 | both |
| `webview2-com` | 0.39.1 | MIT | Windows |
| `webview2-com-sys` | 0.39.1 | MIT | Windows |
| `winapi` | 0.3.9 | MIT/Apache-2.0 | Windows |
| `windows` | 0.62.2 | MIT OR Apache-2.0 | Windows |
| `windows-collections` | 0.3.2 | MIT OR Apache-2.0 | Windows |
| `windows-core` | 0.62.2 | MIT OR Apache-2.0 | Windows |
| `windows-future` | 0.3.2 | MIT OR Apache-2.0 | Windows |
| `windows-link` | 0.101.0 | MIT OR Apache-2.0 | Windows |
| `windows-link` | 0.2.1 | MIT OR Apache-2.0 | Windows |
| `windows-numerics` | 0.3.1 | MIT OR Apache-2.0 | Windows |
| `windows-result` | 0.4.1 | MIT OR Apache-2.0 | Windows |
| `windows-strings` | 0.5.1 | MIT OR Apache-2.0 | Windows |
| `windows-sys` | 0.101.0 | MIT OR Apache-2.0 | Windows |
| `windows-sys` | 0.48.0 | MIT OR Apache-2.0 | Windows |
| `windows-sys` | 0.52.0 | MIT OR Apache-2.0 | Windows |
| `windows-sys` | 0.61.2 | MIT OR Apache-2.0 | Windows |
| `windows-targets` | 0.48.5 | MIT OR Apache-2.0 | Windows |
| `windows-targets` | 0.52.6 | MIT OR Apache-2.0 | Windows |
| `windows-threading` | 0.2.1 | MIT OR Apache-2.0 | Windows |
| `windows-version` | 0.1.7 | MIT OR Apache-2.0 | Windows |
| `windows_x86_64_msvc` | 0.48.5 | MIT OR Apache-2.0 | Windows |
| `windows_x86_64_msvc` | 0.52.6 | MIT OR Apache-2.0 | Windows |
| `winit` | 0.30.13 | Apache-2.0 | both |
| `winreg` | 0.52.0 | MIT | Windows |
| `writeable` | 0.6.4 | Unicode-3.0 | both |
| `wry` | 0.57.4 | Apache-2.0 OR MIT | Windows |
| `x11-dl` | 2.21.0 | MIT | Linux |
| `x11rb` | 0.13.2 | MIT OR Apache-2.0 | Linux |
| `x11rb-protocol` | 0.13.2 | MIT OR Apache-2.0 | Linux |
| `x25519-dalek` | 2.0.1 | BSD-3-Clause | both |
| `xcursor` | 0.3.12 | MIT | Linux |
| `xkbcommon-dl` | 0.4.2 | MIT | Linux |
| `xkeysym` | 0.2.1 | MIT OR Apache-2.0 OR Zlib | Linux |
| `xml-rs` | 0.8.29 | MIT | both |
| `xmltree` | 0.10.3 | MIT | both |
| `yoke` | 0.8.4 | Unicode-3.0 | both |
| `zerocopy` | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT | both |
| `zerofrom` | 0.1.8 | Unicode-3.0 | both |
| `zeroize` | 1.9.1 | Apache-2.0 OR MIT | both |
| `zerotrie` | 0.2.5 | Unicode-3.0 | both |
| `zerovec` | 0.11.9 | Unicode-3.0 | both |
| `zip` | 9.9.0 | MIT | both |
| `zlib-rs` | 0.6.9 | Zlib | both |
| `zmij` | 1.0.23 | MIT | both |
| `zopfli` | 0.8.4 | Apache-2.0 | both |

<!-- rust-crates:end -->

## Build-time tools

Not shipped with QUBIQOIN, only used to build the design assets: Python with Pillow
(MIT-CMU), numpy (BSD-3-Clause), fontTools (MIT) and brotli (MIT); Node.js; and a locally
installed Chromium browser (Microsoft Edge) for the preview screenshots.
