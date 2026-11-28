//! Inline scientific calculator and unit converter for `Super+Space` launcher.
//!
//! Supports:
//! - Arithmetic `+`, `-`, `*`, `/`, `%`, right-associative `^`, unary `+/-`, parentheses
//! - Hex (`0xff`) and binary (`0b1010`) integer literals
//! - Constants: `pi`, `tau`, `e`
//! - Functions: `sin`, `cos`, `tan`, `sqrt`, `abs`, `ln`, `log10`, `exp`, `floor`, `ceil`, `round`, `pow(a,b)`, `min(a,b)`, `max(a,b)`
//! - Unit conversions: `<value> <from> to <to>` (length, mass, temp, data storage)

/// Formatted result of a calculator or unit conversion query.
#[derive(Debug, Clone, PartialEq)]
pub struct CalcResult {
    pub value: f64,
    pub display: String,
    pub unit: Option<String>,
}

/// Evaluates either a unit conversion query (`100 km to mi`) or a math expression.
pub fn evaluate_query(raw: &str) -> Option<CalcResult> {
    let trimmed = raw.trim().strip_prefix('=').unwrap_or(raw).trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(conv) = eval_unit_conversion(trimmed) {
        return Some(conv);
    }
    let val = eval_expr(trimmed)?;
    Some(CalcResult {
        value: val,
        display: format_number(val),
        unit: None,
    })
}

/// Evaluates a scientific math expression string.
pub fn eval_expr(input: &str) -> Option<f64> {
    let tokens = tokenize(input)?;
    if tokens.is_empty() {
        return None;
    }
    let mut parser = Parser { tokens: &tokens, pos: 0 };
    let val = parser.parse_add_sub()?;
    if parser.pos == tokens.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

/// Formats numbers cleanly without trailing `.000000` noise.
pub fn format_number(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e15 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Num(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
    Comma,
}

fn tokenize(input: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '+' => { out.push(Token::Plus); i += 1; }
            '-' => { out.push(Token::Minus); i += 1; }
            '*' => { out.push(Token::Star); i += 1; }
            '/' => { out.push(Token::Slash); i += 1; }
            '%' => { out.push(Token::Percent); i += 1; }
            '^' => { out.push(Token::Caret); i += 1; }
            '(' => { out.push(Token::LParen); i += 1; }
            ')' => { out.push(Token::RParen); i += 1; }
            ',' => { out.push(Token::Comma); i += 1; }
            '0' if i + 2 < chars.len() && (chars[i + 1] == 'x' || chars[i + 1] == 'X') => {
                i += 2;
                let start = i;
                while i < chars.len() && chars[i].is_ascii_hexdigit() {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                let n = i64::from_str_radix(&s, 16).ok()?;
                out.push(Token::Num(n as f64));
            }
            '0' if i + 2 < chars.len() && (chars[i + 1] == 'b' || chars[i + 1] == 'B') => {
                i += 2;
                let start = i;
                while i < chars.len() && (chars[i] == '0' || chars[i] == '1') {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                let n = i64::from_str_radix(&s, 2).ok()?;
                out.push(Token::Num(n as f64));
            }
            c if c.is_ascii_digit() || c == '.' => {
                let start = i;
                let mut seen_dot = c == '.';
                i += 1;
                while i < chars.len() {
                    if chars[i].is_ascii_digit() {
                        i += 1;
                    } else if chars[i] == '.' && !seen_dot {
                        seen_dot = true;
                        i += 1;
                    } else {
                        break;
                    }
                }
                let s: String = chars[start..i].iter().collect();
                out.push(Token::Num(s.parse::<f64>().ok()?));
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let start = i;
                i += 1;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                out.push(Token::Ident(s.to_ascii_lowercase()));
            }
            _ => return None,
        }
    }
    Some(out)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn parse_add_sub(&mut self) -> Option<f64> {
        let mut lhs = self.parse_mul_div()?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Plus => {
                    self.pos += 1;
                    lhs += self.parse_mul_div()?;
                }
                Token::Minus => {
                    self.pos += 1;
                    lhs -= self.parse_mul_div()?;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_mul_div(&mut self) -> Option<f64> {
        let mut lhs = self.parse_power()?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Star => {
                    self.pos += 1;
                    lhs *= self.parse_power()?;
                }
                Token::Slash => {
                    self.pos += 1;
                    let rhs = self.parse_power()?;
                    if rhs.abs() < 1e-15 {
                        return None;
                    }
                    lhs /= rhs;
                }
                Token::Percent => {
                    self.pos += 1;
                    let rhs = self.parse_power()?;
                    if rhs.abs() < 1e-15 {
                        return None;
                    }
                    lhs %= rhs;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.pos += 1;
            let exp = self.parse_power()?;
            Some(base.powf(exp))
        } else {
            Some(base)
        }
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(Token::Plus) => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(Token::Minus) => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.peek()?.clone() {
            Token::Num(n) => {
                self.pos += 1;
                Some(n)
            }
            Token::LParen => {
                self.pos += 1;
                let v = self.parse_add_sub()?;
                if !matches!(self.peek(), Some(Token::RParen)) {
                    return None;
                }
                self.pos += 1;
                Some(v)
            }
            Token::Ident(name) => {
                self.pos += 1;
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.pos += 1;
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Token::RParen)) {
                        loop {
                            args.push(self.parse_add_sub()?);
                            if matches!(self.peek(), Some(Token::Comma)) {
                                self.pos += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    if !matches!(self.peek(), Some(Token::RParen)) {
                        return None;
                    }
                    self.pos += 1;
                    eval_fn(&name, &args)
                } else {
                    match name.as_str() {
                        "pi" => Some(std::f64::consts::PI),
                        "tau" => Some(std::f64::consts::TAU),
                        "e" => Some(std::f64::consts::E),
                        _ => None,
                    }
                }
            }
            _ => None,
        }
    }
}

fn eval_fn(name: &str, args: &[f64]) -> Option<f64> {
    match (name, args) {
        ("sin", [x]) => Some(x.sin()),
        ("cos", [x]) => Some(x.cos()),
        ("tan", [x]) => Some(x.tan()),
        ("sqrt", [x]) if *x >= 0.0 => Some(x.sqrt()),
        ("abs", [x]) => Some(x.abs()),
        ("ln", [x]) if *x > 0.0 => Some(x.ln()),
        ("log10", [x]) if *x > 0.0 => Some(x.log10()),
        ("exp", [x]) => Some(x.exp()),
        ("floor", [x]) => Some(x.floor()),
        ("ceil", [x]) => Some(x.ceil()),
        ("round", [x]) => Some(x.round()),
        ("pow", [a, b]) => Some(a.powf(*b)),
        ("min", [a, b]) => Some(a.min(*b)),
        ("max", [a, b]) => Some(a.max(*b)),
        _ => None,
    }
}

/// Evaluates simple unit conversion expressions like `100 km to mi`, `32 c in f`, `16 gib to mb`.
pub fn eval_unit_conversion(input: &str) -> Option<CalcResult> {
    let lower = input.to_ascii_lowercase();
    let (lhs, to_unit) = lower
        .split_once(" to ")
        .or_else(|| lower.split_once(" in "))
        .or_else(|| lower.split_once("->"))?;
    let to_unit = to_unit.trim();
    let mut parts = lhs.split_whitespace();
    let num_str = parts.next()?;
    let from_unit = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let val: f64 = num_str.parse().ok()?;

    // Temperature
    if let Some(res) = convert_temp(val, from_unit, to_unit) {
        return Some(CalcResult {
            value: res,
            display: format!("{} {}", format_number(res), to_unit),
            unit: Some(to_unit.to_string()),
        });
    }

    // Length (meters base)
    if let (Some(f), Some(t)) = (length_to_m(from_unit), length_to_m(to_unit)) {
        let res = val * f / t;
        return Some(CalcResult {
            value: res,
            display: format!("{} {}", format_number(res), to_unit),
            unit: Some(to_unit.to_string()),
        });
    }

    // Mass (grams base)
    if let (Some(f), Some(t)) = (mass_to_g(from_unit), mass_to_g(to_unit)) {
        let res = val * f / t;
        return Some(CalcResult {
            value: res,
            display: format!("{} {}", format_number(res), to_unit),
            unit: Some(to_unit.to_string()),
        });
    }

    // Storage (bytes base)
    if let (Some(f), Some(t)) = (data_to_bytes(from_unit), data_to_bytes(to_unit)) {
        let res = val * f / t;
        return Some(CalcResult {
            value: res,
            display: format!("{} {}", format_number(res), to_unit),
            unit: Some(to_unit.to_string()),
        });
    }

    None
}

fn convert_temp(v: f64, from: &str, to: &str) -> Option<f64> {
    let c = match from {
        "c" | "celsius" => v,
        "f" | "fahrenheit" => (v - 32.0) * 5.0 / 9.0,
        "k" | "kelvin" => v - 273.15,
        _ => return None,
    };
    match to {
        "c" | "celsius" => Some(c),
        "f" | "fahrenheit" => Some(c * 9.0 / 5.0 + 32.0),
        "k" | "kelvin" => Some(c + 273.15),
        _ => None,
    }
}

fn length_to_m(u: &str) -> Option<f64> {
    match u {
        "mm" => Some(0.001),
        "cm" => Some(0.01),
        "m" => Some(1.0),
        "km" => Some(1000.0),
        "in" | "inch" => Some(0.0254),
        "ft" | "feet" => Some(0.3048),
        "mi" | "mile" | "miles" => Some(1609.344),
        _ => None,
    }
}

fn mass_to_g(u: &str) -> Option<f64> {
    match u {
        "mg" => Some(0.001),
        "g" => Some(1.0),
        "kg" => Some(1000.0),
        "oz" => Some(28.349523125),
        "lb" | "lbs" => Some(453.59237),
        _ => None,
    }
}

fn data_to_bytes(u: &str) -> Option<f64> {
    match u {
        "b" | "bytes" => Some(1.0),
        "kb" => Some(1e3),
        "mb" => Some(1e6),
        "gb" => Some(1e9),
        "tb" => Some(1e12),
        "kib" => Some(1024.0),
        "mib" => Some(1024.0 * 1024.0),
        "gib" => Some(1024.0 * 1024.0 * 1024.0),
        "tib" => Some(1024.0_f64.powi(4)),
        _ => None,
    }
}
