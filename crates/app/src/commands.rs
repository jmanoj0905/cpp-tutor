use crate::keymap::keys_for;
use crate::settings::{FontSize, LineNumbers, Settings, ThemeChoice};
use runner::Lang;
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
/// The palette's group headers, in the order the site's `CommandPalette`
/// shows them on an empty query.
pub const GROUP_ORDER: [&str; 5] = ["Navigation", "Actions", "View", "Settings", "Help"];
/// [`commands`] as the palette lists them: "Graph and grid" only when the
/// trace has a Graph tab to open.
pub fn palette_commands(
    trace: bool,
    graph: bool,
    s: &Settings,
    lang: Lang,
    query: &str,
) -> Vec<Command> {
    let mut all = commands(trace, s, lang, query);
    all.retain(|c| graph || c.id != "show-graph");
    all
}
/// The palette's commands in the order it shows them: on an empty query,
/// recent commands first within each group and the groups in
/// [`GROUP_ORDER`] (the site's `emptyOrder` then its grouped list); while
/// typing, a flat list ranked by [`fuzzy`], ties in declared order (the
/// site's `rank`). Declared order is the site's `commands.ts`, with the
/// desktop's own commands after the site's in each group.
pub fn commands(trace: bool, s: &Settings, lang: Lang, query: &str) -> Vec<Command> {
    let mut out = vec![];
    let mut add = |id, title: &str, keywords, hint, group| {
        out.push(Command {
            id,
            title: title.into(),
            keywords,
            hint: if hint == "" { keys_for(id) } else { hint },
            group,
            jump: None,
        })
    };
    // The site's mark is ✓, which JetBrains Mono (and egui's fallbacks)
    // lack; ✔ is the nearest glyph the app can draw.
    let check = |b| if b { "✔" } else { "" };
    let edit = !trace;
    // Actions
    if edit {
        add("visualize", "Visualize", "run", "", "Actions");
    }
    if trace {
        add("stop", "Edit code", "stop trace", "", "Actions");
        add("clear-bp", "Clear all breakpoints", "remove", "", "Actions");
    }
    add("open", "Open file…", "file load", "", "Actions");
    add("save", "Save file", "file write", "", "Actions");
    add("save-as", "Save file as…", "file write", "", "Actions");
    if edit {
        add(
            "paste",
            "Replace with the clipboard",
            "paste code",
            "",
            "Actions",
        );
    }
    // Navigation
    if trace {
        for (id, title, keywords) in [
            ("next", "Next step", ""),
            ("prev", "Previous step", ""),
            ("over", "Step over", "call next line"),
            ("out", "Step out", "return finish call"),
            ("first", "First step", ""),
            ("last", "Last step", ""),
            ("prev-hit", "Previous breakpoint", ""),
            ("next-hit", "Next breakpoint", ""),
        ] {
            add(id, title, keywords, "", "Navigation");
        }
    }
    // View
    if trace {
        add(
            "toggle-tree",
            "Toggle Memory / Call Tree",
            "graph calltree",
            "",
            "View",
        );
        // The site's three tabs (and the log sub-tab). Shapes, DP tables
        // and the priority-queue tree are drawn inside Memory, as on the
        // site, so they have no command of their own; "Graph" does nothing
        // for a program whose Graph tab is hidden.
        for (id, title) in [
            ("show-memory", "Memory"),
            ("call-log", "Call log"),
            ("show-graph", "Graph and grid"),
        ] {
            add(id, title, "", "", "View");
        }
    }
    // Settings
    for (id, title, size) in [
        ("font-S", "Font size: Small", FontSize::S),
        ("font-M", "Font size: Medium", FontSize::M),
        ("font-L", "Font size: Large", FontSize::L),
    ] {
        add(id, title, "text", check(s.font_size == size), "Settings");
    }
    add(
        "ln-rel",
        "Line numbers: Relative",
        "gutter vim",
        check(s.line_numbers == LineNumbers::Relative),
        "Settings",
    );
    add(
        "ln-abs",
        "Line numbers: Absolute",
        "gutter",
        check(s.line_numbers == LineNumbers::Absolute),
        "Settings",
    );
    for (id, title, theme) in [
        ("theme-dark", "Theme: Dark", ThemeChoice::Dark),
        ("theme-light", "Theme: Light", ThemeChoice::Light),
        (
            "theme-system",
            "Theme: Same as the system",
            ThemeChoice::System,
        ),
    ] {
        let words = "appearance colours colors mode";
        add(id, title, words, check(s.theme == theme), "Settings");
    }
    if edit {
        add(
            "lang-c",
            "Language: C",
            "",
            check(lang == Lang::C),
            "Settings",
        );
        add(
            "lang-cpp",
            "Language: C++",
            "cpp",
            check(lang == Lang::Cpp),
            "Settings",
        );
    }
    add(
        "record-ahead",
        "Record ahead while typing",
        "speculate cache",
        check(s.record_ahead),
        "Settings",
    );
    add(
        "index-marks",
        "Mark indices on arrays",
        "i j l r mid pointers variables",
        check(s.index_marks),
        "Settings",
    );
    add(
        "internals",
        "Show the compiler's own variables",
        "internals hidden range iterator",
        check(s.show_internals),
        "Settings",
    );
    // Help
    add("help", "Toggle keyboard help", "shortcuts", "", "Help");
    let q = query.trim();
    if q.is_empty() {
        // Recent first (most recent first), then the rest in declared
        // order; then grouped, which keeps that order within each group.
        out.sort_by_key(|c| {
            s.recent
                .iter()
                .position(|x| x == c.id)
                .unwrap_or(usize::MAX)
        });
        out.sort_by_key(|c| GROUP_ORDER.iter().position(|g| *g == c.group));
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
