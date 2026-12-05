//! QR codes, computed on this computer. The page gets the modules as rows
//! of `0` and `1` and draws them itself; nothing is sent anywhere.

use serde_json::{Value, json};

/// Longest text a code is made for (an address is about 65 characters).
pub const MAX_QR_TEXT: usize = 600;

pub fn matrix(data: &str) -> Result<Value, String> {
    if data.is_empty() {
        return Err("Nothing to show as a QR code.".into());
    }
    if data.len() > MAX_QR_TEXT || !data.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("That text cannot be shown as a QR code.".into());
    }
    let code = qrcode::QrCode::with_error_correction_level(data.as_bytes(), qrcode::EcLevel::M)
        .map_err(|e| format!("The QR code could not be made: {e}."))?;
    let width = code.width();
    let colors = code.to_colors();
    let rows: Vec<String> = colors
        .chunks(width)
        .map(|row| {
            row.iter()
                .map(|c| if *c == qrcode::Color::Dark { '1' } else { '0' })
                .collect()
        })
        .collect();
    Ok(json!({"size": width, "rows": rows}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_becomes_a_square_of_modules() {
        let address = "dqbq1qf4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4xs6x2exk";
        let v = matrix(address).unwrap();
        let size = v["size"].as_u64().unwrap() as usize;
        let rows = v["rows"].as_array().unwrap();
        assert!(size >= 21, "at least version 1");
        assert_eq!(rows.len(), size);
        for r in rows {
            let r = r.as_str().unwrap();
            assert_eq!(r.len(), size);
            assert!(r.bytes().all(|b| b == b'0' || b == b'1'));
        }
        // The finder pattern: the top-left corner is seven dark modules.
        assert!(rows[0].as_str().unwrap().starts_with("1111111"));
        assert!(rows[6].as_str().unwrap().starts_with("1111111"));
        // The same text gives the same code.
        assert_eq!(matrix(address).unwrap(), v);
    }

    #[test]
    fn text_that_is_no_address_is_refused() {
        assert!(matrix("").is_err());
        assert!(matrix("has space").is_err());
        assert!(matrix(&"a".repeat(MAX_QR_TEXT + 1)).is_err());
        assert!(matrix("line\nbreak").is_err());
    }
}
