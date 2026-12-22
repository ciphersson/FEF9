use std::env;
use std::fs;

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    record_count: i64,
    amount_sum: i64,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\n' | b'\r' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn parse_string_slice(&mut self) -> Result<&'a [u8], &'static str> {
        self.skip_ws();
        if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'"' {
            return Err("expected quote");
        }
        self.pos += 1;
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let c = self.bytes[self.pos];
            self.pos += 1;
            if c == b'"' {
                return Ok(&self.bytes[start..self.pos - 1]);
            }
            if c == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err("truncated escape");
                }
                let esc = self.bytes[self.pos];
                self.pos += if esc == b'u' { 5 } else { 1 };
                if self.pos > self.bytes.len() {
                    return Err("truncated unicode escape");
                }
            }
        }
        Err("unterminated string")
    }

    fn parse_number(&mut self) -> Result<(i64, bool), &'static str> {
        self.skip_ws();
        let mut is_int = true;
        let mut neg = false;
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'-' {
            neg = true;
            self.pos += 1;
        }
        if self.pos >= self.bytes.len() {
            return Err("expected digit");
        }
        let mut v: i64 = 0;
        if self.bytes[self.pos] == b'0' {
            self.pos += 1;
        } else if self.bytes[self.pos].is_ascii_digit() {
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                v = v * 10 + (self.bytes[self.pos] - b'0') as i64;
                self.pos += 1;
            }
        } else {
            return Err("invalid number");
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            is_int = false;
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'e' | b'E') {
            is_int = false;
            self.pos += 1;
            if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
                self.pos += 1;
            }
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        Ok((if neg { -v } else { v }, is_int))
    }

    fn match_lit(&mut self, lit: &[u8]) -> Result<(), &'static str> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err("invalid literal")
        }
    }

    fn parse_value(&mut self, depth: usize, in_meta: bool, in_nested: bool, key: &[u8]) -> Result<(), &'static str> {
        self.skip_ws();
        if self.pos >= self.bytes.len() {
            return Err("unexpected eof");
        }
        match self.bytes[self.pos] {
            b'{' => {
                self.pos += 1;
                self.skip_ws();
                if self.pos < self.bytes.len() && self.bytes[self.pos] == b'}' {
                    self.pos += 1;
                    return Ok(());
                }
                loop {
                    let k = self.parse_string_slice()?;
                    self.skip_ws();
                    if self.pos >= self.bytes.len() || self.bytes[self.pos] != b':' {
                        return Err("expected colon");
                    }
                    self.pos += 1;
                    let cm = (depth == 1 && k == b"meta") || (depth >= 2 && in_meta);
                    let cn = (depth == 2 && in_meta && k == b"nested") || (depth >= 3 && in_nested);
                    self.parse_value(depth + 1, cm, cn, k)?;
                    self.skip_ws();
                    if self.pos >= self.bytes.len() {
                        return Err("unterminated object");
                    }
                    match self.bytes[self.pos] {
                        b',' => self.pos += 1,
                        b'}' => {
                            self.pos += 1;
                            return Ok(());
                        }
                        _ => return Err("expected comma or }"),
                    }
                }
            }
            b'[' => {
                self.pos += 1;
                self.skip_ws();
                if self.pos < self.bytes.len() && self.bytes[self.pos] == b']' {
                    self.pos += 1;
                    return Ok(());
                }
                loop {
                    if depth == 0 {
                        self.record_count += 1;
                    }
                    self.parse_value(depth + 1, false, false, b"")?;
                    self.skip_ws();
                    if self.pos >= self.bytes.len() {
                        return Err("unterminated array");
                    }
                    match self.bytes[self.pos] {
                        b',' => self.pos += 1,
                        b']' => {
                            self.pos += 1;
                            return Ok(());
                        }
                        _ => return Err("expected comma or ]"),
                    }
                }
            }
            b'"' => {
                self.parse_string_slice()?;
                Ok(())
            }
            b't' => self.match_lit(b"true"),
            b'f' => self.match_lit(b"false"),
            b'n' => self.match_lit(b"null"),
            b'-' | b'0'..=b'9' => {
                let (val, is_int) = self.parse_number()?;
                if depth == 4 && in_meta && in_nested && key == b"amount" && is_int {
                    self.amount_sum += val;
                }
                Ok(())
            }
            _ => Err("unexpected byte"),
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let path = args.get(1).map(String::as_str).unwrap_or("json_50mb.json");
    let data = fs::read(path).expect("Failed to read JSON file");
    let mut parser = Parser {
        bytes: &data,
        pos: 0,
        record_count: 0,
        amount_sum: 0,
    };
    parser.parse_value(0, false, false, b"").expect("JSON parse error");
    println!("count={}", parser.record_count);
    println!("sum={}", parser.amount_sum);
}
