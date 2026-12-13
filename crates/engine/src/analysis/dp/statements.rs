const MAX_LINES: usize = 8;

pub fn reassemble_statements(lines: &[String]) -> Vec<String> {
    (0..lines.len()).map(|i| join_from(lines, i)).collect()
}

pub fn statement_at_exec_line(lines: &[String], statements: &[String], line: i32) -> String {
    let Some(idx) = usize::try_from(line.saturating_sub(1))
        .ok()
        .filter(|&i| i < lines.len())
    else {
        return String::new();
    };
    let start = idx.saturating_sub(MAX_LINES - 1);
    for s in start..idx {
        if open_end_line(lines, s) == idx {
            return statements.get(s).cloned().unwrap_or_default();
        }
    }
    statements.get(idx).cloned().unwrap_or_default()
}

fn join_from(lines: &[String], start: usize) -> String {
    let mut text = String::new();
    let mut depth = 0i32;
    for line in lines.iter().skip(start).take(MAX_LINES) {
        let line = strip_comment(line).trim();
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(line);
        depth += net_depth(line);
        if depth <= 0 && (text.ends_with(';') || text.ends_with('{')) {
            break;
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn open_end_line(lines: &[String], start: usize) -> usize {
    let mut text = String::new();
    let mut depth = 0i32;
    for i in start..lines.len().min(start + MAX_LINES) {
        let line = strip_comment(&lines[i]).trim();
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(line);
        depth += net_depth(line);
        if depth <= 0 && (text.ends_with(';') || text.ends_with('{')) {
            return i;
        }
        if depth <= 0 {
            let next = lines
                .get(i + 1)
                .map(|s| strip_comment(s).trim())
                .unwrap_or("");
            if !next.starts_with([
                '-', '+', '*', '/', '%', '<', '>', '=', '!', '&', '|', '^', '?', ':', ',',
            ]) {
                return i;
            }
        }
    }
    (start + MAX_LINES).min(lines.len()).saturating_sub(1)
}

fn strip_comment(line: &str) -> &str {
    let b = line.as_bytes();
    let mut quote = None;
    let mut i = 0;
    while i + 1 < b.len() {
        let c = b[i];
        if let Some(q) = quote {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
        } else if c == b'"' || c == b'\'' {
            quote = Some(c);
        } else if c == b'/' && b[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn net_depth(line: &str) -> i32 {
    let mut depth = 0;
    let mut quote = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == '\\' {
                chars.next();
            } else if c == q {
                quote = None;
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
        } else if c == '(' || c == '[' {
            depth += 1;
        } else if c == ')' || c == ']' {
            depth -= 1;
        }
    }
    depth
}
