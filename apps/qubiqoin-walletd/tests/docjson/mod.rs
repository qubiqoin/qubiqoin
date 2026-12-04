//! Re-indents JSON for the generated examples without changing a single
//! token: every number is printed with the characters the daemon wrote
//! (amounts keep their eight fractional digits), every string with its
//! original escapes. Two things are shortened, and marked: strings longer
//! than 96 characters without a space (transactions, PSQTs) and arrays
//! longer than three entries.

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    /// A number, `true`, `false` or `null`, as written.
    Plain(String),
    /// A string without its quotes, escapes as written.
    Str(String),
    Arr(Vec<Token>),
    Obj(Vec<(String, Token)>),
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn skip_space(&mut self) {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn string(&mut self) -> Option<String> {
        if self.bytes.get(self.at) != Some(&b'"') {
            return None;
        }
        self.at += 1;
        let start = self.at;
        loop {
            match self.bytes.get(self.at)? {
                b'\\' => self.at += 2,
                b'"' => break,
                _ => self.at += 1,
            }
        }
        let text = std::str::from_utf8(self.bytes.get(start..self.at)?).ok()?;
        self.at += 1;
        Some(text.to_string())
    }

    fn value(&mut self) -> Option<Token> {
        self.skip_space();
        match self.bytes.get(self.at)? {
            b'"' => self.string().map(Token::Str),
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_space();
                    if self.bytes.get(self.at) == Some(&b']') {
                        self.at += 1;
                        return Some(Token::Arr(items));
                    }
                    items.push(self.value()?);
                    self.skip_space();
                    if self.bytes.get(self.at) == Some(&b',') {
                        self.at += 1;
                    }
                }
            }
            b'{' => {
                self.at += 1;
                let mut fields = Vec::new();
                loop {
                    self.skip_space();
                    if self.bytes.get(self.at) == Some(&b'}') {
                        self.at += 1;
                        return Some(Token::Obj(fields));
                    }
                    let key = self.string()?;
                    self.skip_space();
                    if self.bytes.get(self.at) != Some(&b':') {
                        return None;
                    }
                    self.at += 1;
                    fields.push((key, self.value()?));
                    self.skip_space();
                    if self.bytes.get(self.at) == Some(&b',') {
                        self.at += 1;
                    }
                }
            }
            _ => {
                let start = self.at;
                while self
                    .bytes
                    .get(self.at)
                    .is_some_and(|b| !matches!(b, b',' | b']' | b'}') && !b.is_ascii_whitespace())
                {
                    self.at += 1;
                }
                let text = std::str::from_utf8(self.bytes.get(start..self.at)?).ok()?;
                (!text.is_empty()).then(|| Token::Plain(text.to_string()))
            }
        }
    }
}

pub fn parse(text: &str) -> Option<Token> {
    let mut p = Parser {
        bytes: text.as_bytes(),
        at: 0,
    };
    let v = p.value()?;
    p.skip_space();
    (p.at == text.len()).then_some(v)
}

pub fn shorten(t: Token) -> Token {
    match t {
        Token::Str(s) if s.len() > 96 && !s.contains(' ') => Token::Str(format!(
            "{}... ({} characters)",
            s.chars().take(64).collect::<String>(),
            s.len()
        )),
        Token::Arr(items) => {
            let total = items.len();
            let mut out: Vec<Token> = items.into_iter().take(3).map(shorten).collect();
            if total > 3 {
                out.push(Token::Str(format!("... ({total} entries in all)")));
            }
            Token::Arr(out)
        }
        Token::Obj(fields) => {
            Token::Obj(fields.into_iter().map(|(k, v)| (k, shorten(v))).collect())
        }
        other => other,
    }
}

fn write(t: &Token, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth + 1);
    let end = "  ".repeat(depth);
    match t {
        Token::Plain(s) => out.push_str(s),
        Token::Str(s) => {
            out.push('"');
            out.push_str(s);
            out.push('"');
        }
        Token::Arr(items) if items.is_empty() => out.push_str("[]"),
        Token::Arr(items) => {
            out.push_str("[\n");
            for (i, item) in items.iter().enumerate() {
                out.push_str(&pad);
                write(item, depth + 1, out);
                out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
            }
            out.push_str(&end);
            out.push(']');
        }
        Token::Obj(fields) if fields.is_empty() => out.push_str("{}"),
        Token::Obj(fields) => {
            out.push_str("{\n");
            for (i, (k, v)) in fields.iter().enumerate() {
                out.push_str(&pad);
                out.push('"');
                out.push_str(k);
                out.push_str("\": ");
                write(v, depth + 1, out);
                out.push_str(if i + 1 < fields.len() { ",\n" } else { "\n" });
            }
            out.push_str(&end);
            out.push('}');
        }
    }
}

/// The text re-indented and shortened; the text itself if it is not JSON
/// (an empty 401 body).
pub fn pretty(text: &str) -> String {
    match parse(text) {
        Some(t) => {
            let mut out = String::new();
            write(&shorten(t), 0, &mut out);
            out
        }
        None => text.to_string(),
    }
}

#[test]
fn numbers_keep_their_digits() {
    let text = r#"{"result":{"amount":0.50000000,"fee":-0.00037250,"n":3,"list":[1,2,3,4,5],"s":"a\"b","e":[],"o":{}},"error":null,"id":1}"#;
    let out = pretty(text);
    assert!(out.contains("\"amount\": 0.50000000"), "{out}");
    assert!(out.contains("\"fee\": -0.00037250"), "{out}");
    assert!(out.contains("\"... (5 entries in all)\""), "{out}");
    assert!(out.contains(r#""s": "a\"b""#), "{out}");
    assert!(
        out.contains("\"e\": []") && out.contains("\"o\": {}"),
        "{out}"
    );
    assert_eq!(pretty("not json"), "not json");
    assert_eq!(pretty(""), "");
    let long = format!("\"{}\"", "ab".repeat(100));
    assert!(pretty(&long).contains("(200 characters)"));
}
