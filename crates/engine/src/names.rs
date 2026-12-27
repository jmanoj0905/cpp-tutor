//! Function names as a learner writes them, from the demangled signatures
//! the symbol table gives (`int add<int, long>(int, long)`,
//! `main::{lambda(int)#1}::operator()(int) const`).

use std::fmt::Write;

const UNNAMED: &str = "(anonymous namespace)";

/// The index just past the bracket that closes the one at `open`.
fn close(s: &str, open: usize) -> Option<usize> {
    let mut depth = 0i32;
    let b = s.as_bytes();
    let mut i = open;
    while i < b.len() {
        if let Some(n) = operator(s, i) {
            i += n;
            continue;
        }
        match b[i] {
            b'(' | b'<' | b'{' | b'[' => depth += 1,
            b'>' if i > 0 && b[i - 1] == b'-' => {}
            b')' | b'>' | b'}' | b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The length of an `operator…` name starting at `i`, its symbol included
/// (a conversion or `new` ends at the word itself).
fn operator(s: &str, i: usize) -> Option<usize> {
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let rest = s.get(i..)?.strip_prefix("operator")?;
    if i > 0 && word(s.as_bytes()[i - 1]) || rest.bytes().next().is_some_and(word) {
        return None;
    }
    let symbol = if rest.starts_with("()") || rest.starts_with("[]") {
        2
    } else {
        rest.bytes()
            .take_while(|c| b"<>=!+-*/%^&|~,".contains(c))
            .count()
    };
    Some("operator".len() + symbol)
}

/// A signature cut into its scopes and its own parameter list.
struct Signature<'a> {
    parts: Vec<&'a str>,
    params: &'a str,
}

fn parse(s: &str) -> Signature<'_> {
    let b = s.as_bytes();
    let (mut parts, mut start, mut i) = (Vec::new(), 0, 0);
    let mut in_operator = false;
    while i < b.len() {
        if let Some(n) = operator(s, i) {
            in_operator = true;
            i += n;
            continue;
        }
        if s[i..].starts_with("::") {
            parts.push(&s[start..i]);
            i += 2;
            start = i;
            in_operator = false;
            continue;
        }
        match b[i] {
            b'(' if !s[i..].starts_with(UNNAMED) => {
                let Some(end) = close(s, i) else { break };
                // `f(int)::{lambda…}`: the list of an enclosing function.
                if s[end..].starts_with("::") || s[end..].starts_with(" const::") {
                    parts.push(&s[start..i]);
                    i = end + s[end..].find("::").unwrap() + 2;
                    start = i;
                    in_operator = false;
                    continue;
                }
                parts.push(&s[start..i]);
                return Signature {
                    parts,
                    params: &s[i + 1..end - 1],
                };
            }
            b'(' | b'<' | b'{' => match close(s, i) {
                Some(end) => {
                    i = end;
                    continue;
                }
                None => break,
            },
            // What came before was the return type.
            b' ' if !in_operator => {
                parts.clear();
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(&s[start..]);
    Signature { parts, params: "" }
}

/// `add`, `Solution::dfs`, `Cmp::operator()`; a lambda is `lambda` with
/// the function it was written in.
fn split(s: &str) -> (String, Option<String>) {
    let mut out = String::new();
    let mut within = None;
    for p in parse(s).parts {
        if p == UNNAMED || p.is_empty() {
            continue;
        }
        if p.starts_with("{lambda") {
            within = Some(std::mem::take(&mut out)).filter(|w| !w.is_empty());
            out.push_str("lambda");
            continue;
        }
        if out == "lambda" && p.starts_with("operator()") {
            continue;
        }
        if !out.is_empty() {
            out.push_str("::");
        }
        let args = match operator(p, 0) {
            Some(n) => p[n..].find('<').map(|k| n + k),
            None => p.find('<'),
        };
        let p = args.filter(|&k| k > 0).map_or(p, |k| &p[..k]);
        // What the compiler adds to the name of a function that returns a
        // string.
        out.push_str(p.split("[abi:").next().unwrap_or(p).trim_end());
    }
    if out.is_empty() {
        out.push_str(s);
    }
    (out, within)
}

/// The function as the source names it, without its parameters.
pub fn name(signature: &str) -> String {
    split(signature).0
}

/// The part of the signature that tells functions apart in a stack: up to
/// the parameters, or a lambda's own number.
pub fn key(signature: &str) -> &str {
    match signature.rfind("}::operator()") {
        Some(i) => &signature[..i + 1],
        None => signature.split_once('(').map_or(signature, |(n, _)| n),
    }
}

/// The function with `params` between its parentheses:
/// `dfs(node, depth)`, `lambda(x) in main()`.
pub fn call(signature: &str, params: &str) -> String {
    let (name, within) = split(signature);
    let mut out = format!("{name}({params})");
    if let Some(w) = within {
        let _ = write!(out, " in {w}()");
    }
    out
}

/// The types of the function's own parameters.
pub fn param_types(signature: &str) -> impl Iterator<Item = &str> {
    let mut depth = 0i32;
    parse(signature)
        .params
        .split(move |c| {
            match c {
                '(' | '<' | '[' | '{' => depth += 1,
                ')' | '>' | ']' | '}' => depth -= 1,
                _ => {}
            }
            c == ',' && depth == 0
        })
        .map(str::trim)
        .filter(|p| !p.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_as_written() {
        for (signature, shown) in [
            ("main", "main()"),
            ("place(int)", "place()"),
            ("Solution::dfs(TreeNode*, int)", "Solution::dfs()"),
            ("int add<int, long>(int, long)", "add()"),
            ("std::vector<int> make<int>(int)", "make()"),
            ("Cmp::operator()(int, int) const", "Cmp::operator()()"),
            ("(anonymous namespace)::helper(int)", "helper()"),
            ("operator<(A const&, A const&)", "operator<()"),
            (
                "std::ostream& operator<< <int>(std::ostream&, Box<int> const&)",
                "operator<<()",
            ),
            ("Box::operator bool() const", "Box::operator bool()"),
            ("Node::operator->()", "Node::operator->()"),
            ("Box<int>::get() const", "Box::get()"),
            ("run(void (*)(int))", "run()"),
            ("Solution::solve[abi:cxx11](int)", "Solution::solve()"),
            ("Box::operator[](int)", "Box::operator[]()"),
            (
                "main::{lambda(int, int)#1}::operator()(int, int) const",
                "lambda() in main()",
            ),
            (
                "solve(std::vector<int>&)::{lambda(int)#2}::operator()(int) const",
                "lambda() in solve()",
            ),
            (
                "auto main::{lambda(auto:1)#1}::operator()<int>(int) const",
                "lambda() in main()",
            ),
        ] {
            assert_eq!(call(signature, ""), shown, "{signature}");
        }
    }

    #[test]
    fn a_lambda_is_not_the_function_it_is_in() {
        assert_eq!(key("solve(int)"), "solve");
        assert_eq!(
            key("solve(int)::{lambda(int)#1}::operator()(int) const"),
            "solve(int)::{lambda(int)#1}"
        );
        assert_eq!(name("std::vector<int> make<int>(int)"), "make");
        assert_eq!(name("Solution::dfs(TreeNode*)"), "Solution::dfs");
    }

    #[test]
    fn a_lambdas_own_list_is_not_its_parameters() {
        let own = |s| param_types(s).collect::<Vec<_>>();
        assert_eq!(
            own("main::{lambda(int&&, int&)#1}::operator()(int&&, int&) const"),
            ["int&&", "int&"]
        );
        assert_eq!(
            own("f(std::map<int, int>&, void (*)(int, int), int&&)"),
            ["std::map<int, int>&", "void (*)(int, int)", "int&&"]
        );
        assert!(own("main").is_empty());
    }
}
