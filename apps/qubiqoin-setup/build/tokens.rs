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
    [0xf8, 0xf8, 0xfa], // --bg-app: #f8f8fa
    [0xff, 0xff, 0xff], // --bg-card: #ffffff
    [0xff, 0xff, 0xff], // --bg-field: #ffffff
    [0xed, 0xee, 0xf1], // --bg-disabled: #edeef1
    [0xeb, 0xeb, 0xed], // --line-solid: #ebebed
    [0x70, 0x84, 0x7e], // --line-strong: #70847e
    [0x12, 0x12, 0x15], // --text-primary: #121215
    [0x44, 0x44, 0x4d], // --text-secondary: #44444d
    [0x5c, 0x5d, 0x68], // --text-tertiary: #5c5d68
    [0xd9, 0x09, 0x27], // --btn-primary-bg: #d90927
    [0xb7, 0x08, 0x23], // --btn-primary-bg-hover: #b70823
    [0xff, 0xff, 0xff], // --btn-primary-text: #ffffff
    [0xd9, 0x09, 0x27], // --accent: #d90927
    [0x04, 0x78, 0x57], // --status-success: #047857
    [0xb9, 0x1c, 0x1c], // --status-error: #b91c1c
];

/// Mirror of the dark theme values in `design/assets/tokens.css`
/// (block `[data-theme="dark"]`). Same order as [`TOKENS`].
pub const MIRROR_DARK: [[u8; 3]; 15] = [
    [0x0b, 0x0b, 0x0d], // --bg-app: #0b0b0d
    [0x16, 0x16, 0x18], // --bg-card: #161618
    [0x10, 0x10, 0x12], // --bg-field: #101012
    [0x1c, 0x1c, 0x1f], // --bg-disabled: #1c1c1f
    [0x30, 0x30, 0x34], // --line-solid: #303034
    [0x78, 0x7c, 0x86], // --line-strong: #787c86
    [0xf3, 0xf4, 0xf6], // --text-primary: #f3f4f6
    [0xc8, 0xca, 0xd1], // --text-secondary: #c8cad1
    [0xa6, 0xa9, 0xb1], // --text-tertiary: #a6a9b1
    [0xd9, 0x09, 0x27], // --btn-primary-bg: #d90927
    [0xc0, 0x07, 0x23], // --btn-primary-bg-hover: #c00723
    [0xff, 0xff, 0xff], // --btn-primary-text: #ffffff
    [0xff, 0x30, 0x46], // --accent: #ff3046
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
