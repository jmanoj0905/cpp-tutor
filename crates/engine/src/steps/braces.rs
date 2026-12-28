//! Where the bodies of functions end in the source.

/// For each line (from 0), whether it starts with the brace that ends a
/// function. A block inside a function never does.
pub(super) fn function_ends(source: &str) -> Vec<bool> {
    let mut ends = vec![false; source.split('\n').count()];
    let b = source.as_bytes();
    // What each open brace opened: a function, or what may hold functions.
    let mut open: Vec<bool> = Vec::new();
    let (mut i, mut line, mut blank) = (0, 0, true);
    // Where the text before the next brace starts.
    let mut head = 0;
    while i < b.len() {
        match b[i] {
            b'\n' => {
                line += 1;
                blank = true;
                i += 1;
                continue;
            }
            c if c.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                i += b[i..]
                    .iter()
                    .position(|&c| c == b'\n')
                    .unwrap_or(b.len() - i);
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let n = source[i..].find("*/").map_or(b.len() - i, |n| n + 2);
                line += b[i..i + n].iter().filter(|&&c| c == b'\n').count();
                i += n;
                continue;
            }
            // `R"x(...)x"`: nothing in it is escaped.
            b'R' if b.get(i + 1) == Some(&b'"') => {
                let rest = &source[i + 2..];
                let n = rest.find('(').and_then(|at| {
                    let end = format!("){}\"", &rest[..at]);
                    rest.find(&end).map(|n| 2 + n + end.len())
                });
                let n = n.unwrap_or(1);
                line += b[i..i + n].iter().filter(|&&c| c == b'\n').count();
                i += n;
            }
            // Not the `'` of 1'000.
            q @ (b'"' | b'\'') if q == b'"' || i == 0 || !b[i - 1].is_ascii_alphanumeric() => {
                i += 1;
                while i < b.len() && b[i] != q && b[i] != b'\n' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i += usize::from(b.get(i) == Some(&q));
            }
            b'{' => {
                let inside = open.last() == Some(&true);
                open.push(inside || !holds_functions(&source[head..i]));
                i += 1;
                head = i;
            }
            b'}' => {
                let function = open.pop() == Some(true) && open.last() != Some(&true);
                if let Some(end) = ends.get_mut(line) {
                    *end |= blank && function
                }
                i += 1;
                head = i;
            }
            c => {
                i += 1;
                if c == b';' {
                    head = i
                }
            }
        }
        blank = false;
    }
    ends
}

/// Whether the brace after `head` opens a class or a namespace.
fn holds_functions(head: &str) -> bool {
    // `struct Node *build(int n) {` is a function all the same.
    !head.contains('(')
        && head
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|w| matches!(w, "class" | "struct" | "union" | "namespace" | "extern"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_last_brace_of_a_function_ends_it() {
        let source = "\
namespace a {
struct S : public B {
  int x = 1'000;
  S() : x{1} {
  }
  const char *f() const {
    if (x) {
    }
    return \"}\"; // }
  }
};
}
struct Node *build() {
  auto g = [] {
  };
  char c = '}'; /* {
  } */
  puts(R\"x(
}
)x\");
}
int v[] = {
  1
};
int main() { return 0; }";
        let ends = super::function_ends(source);
        let lines: Vec<_> = (1..=ends.len()).filter(|&i| ends[i - 1]).collect();
        // A brace that opens a list outside a function is harmless: no step
        // is there.
        assert_eq!(lines, [5, 10, 21, 24]);
    }
}
