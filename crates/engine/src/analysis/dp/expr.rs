use smallvec::SmallVec;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub enum ArrayValue {
    Scalar(i64),
    Array(Vec<ArrayValue>),
    Unknown,
}
pub type ArrayEnv = HashMap<String, ArrayValue>;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Num(i64),
    Ident(String),
    Op(char),
}

pub fn eval_expr(src: &str, env: &HashMap<String, i64>) -> Option<i64> {
    eval_index_expr(src, env, &ArrayEnv::new())
}

/// What the names in an expression stand for.
pub trait Names {
    fn int(&self, name: &str) -> Option<i64>;
    /// The number at `name[path[0]][path[1]]…`.
    fn element(&self, name: &str, path: &[i64]) -> Option<i64>;
}
pub(super) struct Maps<'a>(pub(super) &'a HashMap<String, i64>, pub(super) &'a ArrayEnv);
impl Names for Maps<'_> {
    fn int(&self, name: &str) -> Option<i64> {
        self.0.get(name).copied()
    }
    fn element(&self, name: &str, path: &[i64]) -> Option<i64> {
        let mut v = self.1.get(name)?;
        for &i in path {
            v = match v {
                ArrayValue::Array(a) => a.get(usize::try_from(i).ok()?)?,
                _ => return None,
            };
        }
        match v {
            ArrayValue::Scalar(n) => Some(*n),
            _ => None,
        }
    }
}

pub fn eval_index_expr(src: &str, env: &HashMap<String, i64>, arrays: &ArrayEnv) -> Option<i64> {
    eval_with(src, &Maps(env, arrays))
}

pub(super) fn eval_with(src: &str, names: &dyn Names) -> Option<i64> {
    let tokens = tokenize(src)?;
    let mut p = Parser {
        tokens,
        pos: 0,
        names,
    };
    let value = p.expr()?;
    (p.pos == p.tokens.len()).then_some(value)
}

fn tokenize(src: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            out.push(Token::Num(
                src[chars[..start].iter().map(|c| c.len_utf8()).sum::<usize>()
                    ..chars[..i].iter().map(|c| c.len_utf8()).sum::<usize>()]
                    .parse()
                    .ok()?,
            ));
        } else if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let start = i;
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(Token::Ident(chars[start..i].iter().collect()));
        } else if "+-*/%()[]".contains(chars[i]) {
            out.push(Token::Op(chars[i]));
            i += 1;
        } else {
            return None;
        }
    }
    (!out.is_empty()).then_some(out)
}

struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    names: &'a dyn Names,
}
impl Parser<'_> {
    fn expr(&mut self) -> Option<i64> {
        let mut v = self.term()?;
        while let Some(op @ ('+' | '-')) = self.peek() {
            self.pos += 1;
            let r = self.term()?;
            v = if op == '+' {
                v.checked_add(r)?
            } else {
                v.checked_sub(r)?
            };
        }
        Some(v)
    }
    fn term(&mut self) -> Option<i64> {
        let mut v = self.unary()?;
        while let Some(op @ ('*' | '/' | '%')) = self.peek() {
            self.pos += 1;
            let r = self.unary()?;
            v = match op {
                '*' => v.checked_mul(r)?,
                '/' => v.checked_div(r)?,
                '%' => v.checked_rem(r)?,
                _ => unreachable!(),
            };
        }
        Some(v)
    }
    fn unary(&mut self) -> Option<i64> {
        if self.peek() == Some('-') {
            self.pos += 1;
            self.unary()?.checked_neg()
        } else {
            self.primary()
        }
    }
    fn primary(&mut self) -> Option<i64> {
        match self.tokens.get(self.pos)?.clone() {
            Token::Num(n) => {
                self.pos += 1;
                Some(n)
            }
            Token::Ident(name) => {
                self.pos += 1;
                if self.peek() == Some('[') {
                    self.subscript(&name)
                } else {
                    self.names.int(&name)
                }
            }
            Token::Op('(') => {
                self.pos += 1;
                let v = self.expr()?;
                if self.peek() != Some(')') {
                    return None;
                }
                self.pos += 1;
                Some(v)
            }
            _ => None,
        }
    }
    fn subscript(&mut self, name: &str) -> Option<i64> {
        let mut path = SmallVec::<[i64; 4]>::new();
        while self.peek() == Some('[') {
            self.pos += 1;
            path.push(self.expr()?);
            if self.peek() != Some(']') {
                return None;
            }
            self.pos += 1;
        }
        self.names.element(name, &path)
    }
    fn peek(&self) -> Option<char> {
        match self.tokens.get(self.pos) {
            Some(Token::Op(c)) => Some(*c),
            _ => None,
        }
    }
}
