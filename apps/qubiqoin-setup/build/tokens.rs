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
    [0xf7, 0xf9, 0xfc], // --bg-app: #f7f9fc
    [0xff, 0xff, 0xff], // --bg-card: #ffffff
    [0xff, 0xff, 0xff], // --bg-field: #ffffff
    [0xe9, 0xed, 0xf3], // --bg-disabled: #e9edf3
    [0xe3, 0xe8, 0xf0], // --line-solid: #e3e8f0
    [0x7b, 0x86, 0x9b], // --line-strong: #7b869b
    [0x0b, 0x12, 0x22], // --text-primary: #0b1222
    [0x41, 0x4d, 0x63], // --text-secondary: #414d63
    [0x5d, 0x68, 0x7c], // --text-tertiary: #5d687c
    [0x25, 0x63, 0xeb], // --btn-primary-bg: #2563eb
    [0x1d, 0x4e, 0xd8], // --btn-primary-bg-hover: #1d4ed8
    [0xff, 0xff, 0xff], // --btn-primary-text: #ffffff
    [0x25, 0x63, 0xeb], // --accent: #2563eb
    [0x04, 0x78, 0x57], // --status-success: #047857
    [0xb9, 0x1c, 0x1c], // --status-error: #b91c1c
];

/// Mirror of the dark theme values in `design/assets/tokens.css`
/// (block `[data-theme="dark"]`). Same order as [`TOKENS`].
pub const MIRROR_DARK: [[u8; 3]; 15] = [
    [0x00, 0x00, 0x00], // --bg-app: #000000
    [0x06, 0x0a, 0x14], // --bg-card: #060a14
    [0x03, 0x06, 0x0d], // --bg-field: #03060d
    [0x0e, 0x15, 0x26], // --bg-disabled: #0e1526
    [0x11, 0x1a, 0x2e], // --line-solid: #111a2e
    [0x5a, 0x6a, 0x8c], // --line-strong: #5a6a8c
    [0xff, 0xff, 0xff], // --text-primary: #ffffff
    [0xa9, 0xb4, 0xc8], // --text-secondary: #a9b4c8
    [0x84, 0x90, 0xa8], // --text-tertiary: #8490a8
    [0x25, 0x63, 0xeb], // --btn-primary-bg: #2563eb
    [0x1d, 0x4e, 0xd8], // --btn-primary-bg-hover: #1d4ed8
    [0xff, 0xff, 0xff], // --btn-primary-text: #ffffff
    [0x7a, 0xa7, 0xff], // --accent: #7aa7ff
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
