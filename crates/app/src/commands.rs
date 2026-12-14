use crate::settings::{FontSize, LineNumbers, Settings};
#[derive(Debug)]
pub struct Command {
    pub id: &'static str,
    pub title: String,
    pub hint: &'static str,
    pub keywords: &'static str,
    pub group: &'static str,
    pub jump: Option<usize>,
}
pub fn fuzzy(query: &str, text: &str) -> Option<i64> {
    if query.is_empty() {
        return Some(0);
    }
    let text = text.to_lowercase();
    let mut it = text.chars().enumerate();
    let mut first = None;
    let mut prev = None;
    let mut run = 0;
    let mut best = 0;
    for c in query.to_lowercase().chars() {
        let (ix, _) = it.find(|&(_, ch)| ch == c)?;
        first.get_or_insert(ix);
        run = if prev == Some(ix) { run + 1 } else { 1 };
        best = best.max(run);
        prev = Some(ix + 1);
    }
    Some(best * 1000 - first? as i64 * 10 - text.chars().count() as i64)
}
pub fn commands(trace: bool, s: &Settings, query: &str) -> Vec<Command> {
    let mut out = vec![];
    let mut add = |id, title: &str, keywords, hint, group| {
        out.push(Command {
            id,
            title: title.into(),
            keywords,
            hint,
            group,
            jump: None,
        })
    };
    if trace {
        for (id, title, key) in [
            ("show-memory", "Memory", ""),
            ("toggle-tree", "Call tree", "T"),
            ("call-log", "Call log", ""),
            ("show-shapes", "Lists, trees and tries", ""),
            ("show-graph", "Graph and grid", ""),
            ("show-dp", "DP tables", ""),
            ("show-heap", "Priority queue tree", ""),
        ] {
            add(id, title, "", key, "Views");
        }
        add("stop", "Stop trace", "", "Esc", "Actions");
        add("clear-bp", "Clear all breakpoints", "remove", "", "Actions");
        for (id, title, hint) in [
            ("next", "Next step", "Right"),
            ("prev", "Previous step", "Left"),
            ("first", "First step", "Home"),
            ("last", "Last step", "End"),
            ("prev-hit", "Previous breakpoint", "Shift+Left"),
            ("next-hit", "Next breakpoint", "Shift+Right"),
        ] {
            add(id, title, "", hint, "Navigation");
        }
    } else {
        add(
            "visualize",
            "Visualize execution",
            "run",
            "Cmd+Enter",
            "Actions",
        );
    }
    let mark = |b| if b { "✓" } else { "" };
    for (id, title, size) in [
        ("font-S", "Font size · Small", FontSize::S),
        ("font-M", "Font size · Medium", FontSize::M),
        ("font-L", "Font size · Large", FontSize::L),
    ] {
        add(id, title, "text", mark(s.font_size == size), "Settings");
    }
    add(
        "ln-rel",
        "Line numbers · Relative",
        "gutter vim",
        mark(s.line_numbers == LineNumbers::Relative),
        "Settings",
    );
    add(
        "ln-abs",
        "Line numbers · Absolute",
        "gutter",
        mark(s.line_numbers == LineNumbers::Absolute),
        "Settings",
    );
    add(
        "record-ahead",
        "Record ahead while typing",
        "speculate cache",
        mark(s.record_ahead),
        "Settings",
    );
    add("help", "Toggle keyboard help", "shortcuts", "?", "Help");
    let q = query.trim();
    if q.is_empty() {
        out.sort_by_key(|c| {
            s.recent
                .iter()
                .position(|x| x == c.id)
                .unwrap_or(usize::MAX)
        });
        return out;
    }
    let mut candidates: Vec<_> = out
        .into_iter()
        .filter_map(|c| {
            Some((
                std::cmp::Reverse(fuzzy(q, &format!("{} {}", c.title, c.keywords))?),
                c,
            ))
        })
        .collect();
    candidates.sort_by_key(|x| x.0);
    let mut out: Vec<_> = candidates.into_iter().map(|(_, c)| c).collect();
    if trace {
        let mut words = q.split_whitespace();
        let first = words.next().unwrap();
        let digits = if first.eq_ignore_ascii_case("step") {
            words.next().unwrap_or("")
        } else {
            first
        };
        if words.next().is_none() && digits.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(n) = digits.parse::<usize>() {
                out.insert(
                    0,
                    Command {
                        id: "jump-step",
                        title: format!("Jump to step {n}"),
                        hint: "",
                        keywords: "",
                        group: "Navigation",
                        jump: Some(n.saturating_sub(1)),
                    },
                );
            }
        }
    }
    out
}
