// Reads the QUBIQOIN colour tokens from `design/assets/tokens.css`.
//
// This file is compiled twice: by the build script, which turns the tokens
// into the installer's palette, and by the unit tests of the installer, which
// check the reader. It uses nothing outside the standard library.

/// The tokens the installer uses, in the order of the palette fields. Every one
/// of them is a plain `#rrggbb` colour in both themes.
pub const TOKENS: [&str; 15] = [
    "bg-app",
    "bg-card",
    "bg-field",
    "bg-disabled",
    "line-solid",
    "line-strong",
    "text-primary",
    "text-secondary",
    "text-tertiary",
    "btn-primary-bg",
    "btn-primary-bg-hover",
    "btn-primary-text",
    "accent",
    "status-success",
    "status-error",
];

/// First line of the light theme block in tokens.css.
pub const LIGHT_SELECTOR: &str = ":root, [data-theme=\"light\"] {";
/// First line of the dark theme block in tokens.css.
pub const DARK_SELECTOR: &str = "[data-theme=\"dark\"] {";

/// Mirror of the light theme values in `design/assets/tokens.css`
/// (block `:root, [data-theme="light"]`), used when that file is not there at
/// build time. Same order as [`TOKENS`].
pub const MIRROR_LIGHT: [[u8; 3]; 15] = [
    [0xf8, 0xfb, 0xfa], // --bg-app: #f8fbfa
    [0xff, 0xff, 0xff], // --bg-card: #ffffff
    [0xff, 0xff, 0xff], // --bg-field: #ffffff
    [0xec, 0xf0, 0xef], // --bg-disabled: #ecf0ef
    [0xe7, 0xec, 0xeb], // --line-solid: #e7eceb
    [0x70, 0x84, 0x7e], // --line-strong: #70847e
    [0x0b, 0x21, 0x1d], // --text-primary: #0b211d
    [0x35, 0x4e, 0x46], // --text-secondary: #354e46
    [0x4e, 0x64, 0x5e], // --text-tertiary: #4e645e
    [0x00, 0x6d, 0x60], // --btn-primary-bg: #006d60
    [0x00, 0x5c, 0x51], // --btn-primary-bg-hover: #005c51
    [0xff, 0xff, 0xff], // --btn-primary-text: #ffffff
    [0x00, 0x6d, 0x60], // --accent: #006d60
    [0x04, 0x78, 0x57], // --status-success: #047857
    [0xb9, 0x1c, 0x1c], // --status-error: #b91c1c
];

/// Mirror of the dark theme values in `design/assets/tokens.css`
/// (block `[data-theme="dark"]`). Same order as [`TOKENS`].
pub const MIRROR_DARK: [[u8; 3]; 15] = [
    [0x00, 0x00, 0x00], // --bg-app: #000000
    [0x08, 0x14, 0x10], // --bg-card: #081410
    [0x03, 0x0b, 0x09], // --bg-field: #030b09
    [0x15, 0x1f, 0x1c], // --bg-disabled: #151f1c
    [0x19, 0x26, 0x22], // --line-solid: #192622
    [0x5a, 0x74, 0x6d], // --line-strong: #5a746d
    [0xff, 0xff, 0xff], // --text-primary: #ffffff
    [0xb0, 0xc6, 0xbf], // --text-secondary: #b0c6bf
    [0x91, 0xa9, 0xa1], // --text-tertiary: #91a9a1
    [0x00, 0x6d, 0x60], // --btn-primary-bg: #006d60
    [0x00, 0x5c, 0x51], // --btn-primary-bg-hover: #005c51
    [0xff, 0xff, 0xff], // --btn-primary-text: #ffffff
    [0x5c, 0xe8, 0xd6], // --accent: #5ce8d6
    [0x34, 0xd3, 0x99], // --status-success: #34d399
    [0xf8, 0x71, 0x71], // --status-error: #f87171
];

/// The body of the rule whose first line is exactly `selector`: everything up
/// to the closing brace at the start of a line.
pub fn block<'a>(css: &'a str, selector: &str) -> Option<&'a str> {
    let mut offset = 0;
    for line in css.split_inclusive('\n') {
        offset += line.len();
        if line.trim_end() == selector {
            let body = &css[offset..];
            let end = body
                .split_inclusive('\n')
                .scan(0, |at, l| {
                    let start = *at;
                    *at += l.len();
                    Some((start, l))
                })
                .find(|(_, l)| l.starts_with('}'))
                .map(|(start, _)| start)?;
            return Some(&body[..end]);
        }
    }
    None
}

/// The value of `--name` in a rule body, if it is a `#rgb` or `#rrggbb` colour.
pub fn hex_token(body: &str, name: &str) -> Option<[u8; 3]> {
    let key = format!("--{name}:");
    let value = body.lines().find_map(|line| {
        let rest = line.trim_start().strip_prefix(&key)?;
        Some(rest.split(';').next()?.trim())
    })?;
    let digits = value.strip_prefix('#')?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |text: &str| u8::from_str_radix(text, 16).ok();
    match digits.len() {
        6 => Some([
            channel(&digits[0..2])?,
            channel(&digits[2..4])?,
            channel(&digits[4..6])?,
        ]),
        3 => {
            let double = |i: usize| channel(&digits[i..i + 1]).map(|v| v * 17);
            Some([double(0)?, double(1)?, double(2)?])
        }
        _ => None,
    }
}

/// All of [`TOKENS`] from the rule that starts with `selector`, or `None` if
/// the rule or any of the tokens is missing or is not a plain colour.
pub fn palette(css: &str, selector: &str) -> Option<[[u8; 3]; 15]> {
    let body = block(css, selector)?;
    let mut out = [[0u8; 3]; 15];
    for (slot, name) in out.iter_mut().zip(TOKENS) {
        *slot = hex_token(body, name)?;
    }
    Some(out)
}
