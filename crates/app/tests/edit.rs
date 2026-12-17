//! The editor's behaviour against the site's CodeMirror setup
//! (`legacy-web:frontend/src/CodePanel.tsx`). The expectations in
//! `data/site-editing.json` and `data/site-syntax.txt` were read from the
//! built site at `eb2aa6b` in headless Chrome: each scenario loads a
//! document, places the selection, presses real keys and records the
//! resulting document, selection and completion list.
use cpp_tutor_app::{
    edit::{self, Completion, Folds, Key, Kind, Model, Sel},
    views::editor_pane::{spans, Token},
};
use runner::Lang;

/// `"ab|c"` (cursor) or `"^ab|c"` (anchor, head) into text and selection.
fn parse(marked: &str) -> (String, Sel) {
    let head = marked.find('|').unwrap();
    let anchor = marked.find('^');
    let text: String = marked.chars().filter(|&c| c != '|' && c != '^').collect();
    let sel = match anchor {
        None => Sel::cursor(head),
        Some(a) if a < head => Sel {
            anchor: a,
            head: head - 1,
        },
        Some(a) => Sel {
            anchor: a - 1,
            head,
        },
    };
    (text, sel)
}
fn mark(text: &str, sel: Sel) -> String {
    let (a, b) = (sel.from(), sel.to());
    if a == b {
        return format!("{}|{}", &text[..a], &text[a..]);
    }
    let (l, r) = if sel.anchor < sel.head {
        ('^', '|')
    } else {
        ('|', '^')
    };
    format!("{}{l}{}{r}{}", &text[..a], &text[a..b], &text[b..])
}
/// The rendered completion rows as the probe recorded them: the label,
/// `*` on the selected one.
fn rows(c: &Completion) -> Vec<String> {
    let (from, to) = c.window();
    (from..to)
        .map(|i| {
            let o = &c.options[i];
            format!("{}{}", o.label, if i == c.selected { "*" } else { "" })
        })
        .collect()
}

#[test]
fn bracket_match_highlights_pair() {
    // `.cm-matchingBracket` on both brackets around a cursor just inside
    // `(1)`; `.cm-nonmatchingBracket` on a lone `)`.
    let src = "if (counter) { return (1); }";
    let open = src.find("(1)").unwrap();
    let at = open + 1;
    let m = edit::bracket_marks(src, at).unwrap();
    assert_eq!((m.start, m.end, m.matched), (open, Some(open + 2), true));
    assert_eq!(edit::matching_bracket(src, open), Some(open + 2));
    assert_eq!(edit::matching_bracket(src, open + 2), Some(open));
    // Brackets in strings and comments are not counted.
    let src = "f(\")\", ')' /* ) */)";
    assert_eq!(edit::matching_bracket(src, 1), Some(src.len() - 1));
    // A lone closer is non-matching, alone.
    let src = "x)";
    let m = edit::bracket_marks(src, 2).unwrap();
    assert_eq!((m.start, m.end, m.matched), (1, None, false));
    // A wrong closer matches non-matching on both.
    let m = edit::bracket_marks("(]", 1).unwrap();
    assert_eq!((m.start, m.end, m.matched), (0, Some(1), false));
    // Nothing next to the cursor: no marks.
    assert!(edit::bracket_marks("a (b) c", 0).is_none());
}

#[test]
fn enter_keeps_indent_and_adds_after_brace() {
    let enter = |marked: &str| {
        let (src, sel) = parse(marked);
        let ch = edit::newline_and_indent(&src, sel);
        let mut out = src.clone();
        ch.apply(&mut out);
        mark(&out, ch.sel)
    };
    assert_eq!(enter("int main() {|\n"), "int main() {\n  |\n");
    // The brief's helper: what Enter indents the new line with.
    assert_eq!(edit::indent_after_newline("int main() {\n", 12), "  ");
    assert_eq!(
        edit::indent_after_newline("int f() {\n  if (x)\n}", 18),
        "    "
    );
    assert_eq!(edit::indent_after_newline("int x;\n", 6), "");
    assert_eq!(enter("int main() {|}\n"), "int main() {\n  |\n}\n");
    assert_eq!(
        enter("int main() {\n  int x = 1;|\n}\n"),
        "int main() {\n  int x = 1;\n  |\n}\n"
    );
    assert_eq!(
        enter("int main() {\n  if (x) {|\n  }\n}\n"),
        "int main() {\n  if (x) {\n    |\n  }\n}\n"
    );
    // The indentation comes from the syntax, not the line above.
    assert_eq!(
        enter("int main() {\n    int x;|\n}\n"),
        "int main() {\n    int x;\n  |\n}\n"
    );
    // Aligned to the first argument after an open bracket.
    assert_eq!(
        enter("int main() {\n  f(a,|\n}\n"),
        "int main() {\n  f(a,\n    |\n}\n"
    );
    assert_eq!(indent_of("  foo(a,|"), Some(6));
    // A typed `}` alone on its line dedents it to the block's line.
    let (src, sel) = parse("int main() {\n  int x;\n  }|\n");
    let ch = edit::reindent_on_input(&src, sel.head).unwrap();
    let mut out = src.clone();
    ch.apply(&mut out);
    assert_eq!(mark(&out, ch.sel), "int main() {\n  int x;\n}|\n");
}
fn indent_of(marked: &str) -> Option<usize> {
    let (src, sel) = parse(marked);
    edit::indent_at(&src, sel.head, "")
}

#[test]
fn autocomplete_lists_site_words() {
    // `CPP_WORDS` plus the document's own words, ranked by CodeMirror's
    // fuzzy matcher and then alphabetically.
    let at = |src: &str| edit::completions(&src.replace('|', ""), src.find('|').unwrap());
    assert_eq!(at("int main() {\n  std::ve|\n}\n"), ["vector", "reverse"]);
    assert_eq!(
        at("int main() {\n  int|\n}\n"),
        ["int", "int32_t", "int64_t", "printf", "uint32_t", "uint64_t", "insert"]
    );
    assert_eq!(
        at("int counter = 0;\nint main() {\n  co|\n}\n"),
        ["const", "constexpr", "continue", "count", "counter", "cout"]
    );
    assert_eq!(at("int main() {\n  pb|\n}\n"), ["pop_back", "push_back"]);
    // Nothing typed: nothing offered unless asked for (Ctrl-Space).
    assert!(at("int main() {\n  |\n}\n").is_empty());
    // CPP_WORDS is the site's list, verbatim.
    assert_eq!(edit::CPP_WORDS.len(), 103);
    assert!(edit::CPP_WORDS.contains(&"unordered_map"));
}

#[test]
fn search_highlights_all() {
    // The browser's find: every match, case-insensitive, left to right.
    let text = "int a = A + a;\nint aa;";
    let all = edit::find_all(text, "a");
    let at: Vec<usize> = all.iter().map(|r| r.0).collect();
    assert_eq!(at, [4, 8, 12, 19, 20]);
    assert!(all.iter().all(|r| r.1 == r.0 + 1));
    assert_eq!(edit::find_all(text, "aa"), [(19, 21)]);
    assert!(edit::find_all(text, "").is_empty());
    assert!(edit::find_all(text, "zz").is_empty());
    // Non-ASCII text keeps char boundaries.
    assert_eq!(edit::find_all("café CAFÉ", "é"), [(3, 5), (9, 11)]);
}

/// What each of the probe's puppeteer calls added to its sleeps.
const OVERHEAD: f64 = 0.012;

/// Replays every scenario the probe recorded on the site.
#[test]
fn editing_matches_site_scenarios() {
    let data: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("data/site-editing.json")).unwrap();
    // Not ported (see the Task 11 report): Cmd-Enter stays Visualize, and
    // Alt-Up on the first line falls through to the browser.
    let skip = ["insert-blank-line", "move-line-first-up"];
    let mut ran = 0;
    let mut failed = vec![];
    for sc in &data {
        let name = sc["name"].as_str().unwrap();
        if skip.contains(&name) {
            continue;
        }
        let (mut src, sel) = parse(sc["doc"].as_str().unwrap());
        let mut m = Model::default();
        m.select(sel);
        let mut now = 100.;
        for k in sc["keys"].as_array().unwrap() {
            if let Some(ms) = k.as_f64() {
                now += ms / 1000.;
                m.poll(&src, now);
            } else if let Some(text) = k.as_str() {
                for c in text.chars() {
                    m.text(&mut src, &c.to_string(), now);
                    now += 0.03 + OVERHEAD;
                    m.poll(&src, now);
                }
            } else {
                press(&mut m, &mut src, k["press"].as_str().unwrap(), now);
                now += 0.06 + OVERHEAD;
                m.poll(&src, now);
            }
        }
        // The probe's settle, plus the round trip of its read-back.
        now += sc["wait"].as_f64().unwrap_or(50.) / 1000. + OVERHEAD;
        m.poll(&src, now);
        let want = sc["want"].as_str().unwrap();
        if mark(&src, m.sel) != want {
            failed.push(format!(
                "{name}: text {:?} want {want:?}",
                mark(&src, m.sel)
            ));
            continue;
        }
        let got = m.completion.as_ref().map(rows);
        let opts = sc.get("opts").map(|o| {
            o.as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        });
        if got != opts {
            failed.push(format!("{name}: list {got:?} want {opts:?}"));
        }
        ran += 1;
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert_eq!(ran, data.len() - skip.len());
}
/// A probe key: the editor's own commands, or what the browser does for
/// the plain movement keys the text widget handles.
fn press(m: &mut Model, src: &mut String, key: &str, now: f64) {
    let k = match key {
        "Enter" => Some(Key::Enter),
        "Tab" => Some(Key::Tab),
        "Shift+Tab" => Some(Key::ShiftTab),
        "Backspace" => Some(Key::Backspace),
        "Escape" => Some(Key::Escape),
        "ArrowDown" => Some(Key::Down),
        "ArrowUp" => Some(Key::Up),
        "PageDown" => Some(Key::PageDown),
        "PageUp" => Some(Key::PageUp),
        "Control+Space" => Some(Key::StartCompletion),
        "Meta+/" => Some(Key::ToggleComment),
        "Alt+ArrowUp" => Some(Key::MoveLineUp),
        "Alt+ArrowDown" => Some(Key::MoveLineDown),
        "Shift+Alt+ArrowUp" => Some(Key::CopyLineUp),
        "Shift+Alt+ArrowDown" => Some(Key::CopyLineDown),
        "Shift+Meta+k" => Some(Key::DeleteLine),
        "Meta+]" => Some(Key::IndentMore),
        "Meta+[" => Some(Key::IndentLess),
        "Control+l" => Some(Key::SelectLine),
        "Shift+Meta+\\" => Some(Key::MatchingBracket),
        "Home" | "Meta+ArrowLeft" => Some(Key::Home { extend: false }),
        "Shift+Home" => Some(Key::Home { extend: true }),
        "Meta+z" => Some(Key::Undo),
        "Meta+Shift+z" => Some(Key::Redo),
        // Unbound on macOS (Alt-l is Ctrl-l there; Cmd-Y is not redo).
        "Alt+l" | "Meta+y" | "Meta+f" => None,
        "ArrowLeft" | "ArrowRight" | "End" | "Meta+a" => None,
        other => panic!("unmapped probe key {other}"),
    };
    if let Some(k) = k {
        if m.key(src, k, now).handled {
            return;
        }
    }
    // The widget's own movement, as the browser moves.
    let line_start = src[..m.sel.head].rfind('\n').map_or(0, |i| i + 1);
    let line_end = src[m.sel.head..]
        .find('\n')
        .map_or(src.len(), |i| m.sel.head + i);
    let col = m.sel.head - line_start;
    let to = match key {
        "ArrowLeft" => m.sel.head.saturating_sub(1),
        "ArrowRight" => (m.sel.head + 1).min(src.len()),
        "End" => line_end,
        "Meta+a" => {
            m.select(Sel {
                anchor: 0,
                head: src.len(),
            });
            return;
        }
        "ArrowDown" if line_end < src.len() => {
            let next = line_end + 1;
            let len = src[next..].find('\n').unwrap_or(src.len() - next);
            next + col.min(len)
        }
        "ArrowUp" if line_start > 0 => {
            let prev = src[..line_start - 1].rfind('\n').map_or(0, |i| i + 1);
            prev + col.min(line_start - 1 - prev)
        }
        _ => return,
    };
    m.select(Sel::cursor(to));
}

#[test]
fn history_groups_like_codemirror() {
    // Typing within 500 ms of the last change, next to it, is one step;
    // Enter starts a new one that the following typing joins.
    let mut src = String::new();
    let mut m = Model::default();
    for (i, c) in "ab".chars().enumerate() {
        m.text(&mut src, &c.to_string(), i as f64 * 0.03);
    }
    m.key(&mut src, Key::Enter, 0.1);
    m.text(&mut src, "c", 0.13);
    m.key(&mut src, Key::Undo, 0.2);
    assert_eq!(mark(&src, m.sel), "ab|");
    m.key(&mut src, Key::Undo, 0.3);
    assert_eq!(mark(&src, m.sel), "|");
    m.key(&mut src, Key::Redo, 0.4);
    assert_eq!(mark(&src, m.sel), "ab|");
    // A pause starts a new step; so does moving the cursor.
    let mut src = String::new();
    let mut m = Model::default();
    m.text(&mut src, "a", 0.);
    m.text(&mut src, "b", 0.7);
    m.key(&mut src, Key::Undo, 0.8);
    assert_eq!(src, "a");
    let mut src = String::from("xy");
    let mut m = Model::default();
    m.select(Sel::cursor(2));
    m.text(&mut src, "a", 0.);
    m.select(Sel::cursor(0));
    m.text(&mut src, "b", 0.1);
    m.key(&mut src, Key::Undo, 0.2);
    assert_eq!(src, "xya");
    // A change the text widget made (a paste) is its own undo step.
    let before = src.clone();
    src.push_str("PASTE");
    m.external(&before, &src, Sel::cursor(src.len()), Kind::Other, 0.25);
    m.key(&mut src, Key::Undo, 0.3);
    assert_eq!(src, "xya");
}

#[test]
fn folding_hides_the_range_behind_a_placeholder() {
    // The site, folding line 1: `int main() {…}`, then the lines after.
    let src = "int main() {\n  int x;\n  return 0;\n}\nint y;\n";
    let mut folds = Folds::default();
    assert!(folds.toggle_line(src, 1));
    assert_eq!(folds.display(src), "int main() {…}\nint y;\n");
    assert!(folds.is_folded(src, 1));
    // Lines 2–4 start inside the fold: hidden; line 5 is the second row.
    let rows: Vec<Option<usize>> = (1..=6).map(|l| folds.row_of_line(src, l)).collect();
    assert_eq!(rows, [Some(0), None, None, None, Some(1), Some(2)]);
    assert_eq!(folds.line_of_row(src, 1), 5);
    // Positions map through the placeholder.
    let open = src.find('{').unwrap() + 1;
    let close = src.find('}').unwrap();
    assert_eq!(folds.to_display(src, open), 12);
    assert_eq!(folds.to_source(src, 12), open);
    assert_eq!(folds.to_source(src, 13), close);
    assert_eq!(folds.to_display(src, close + 1), 14);
    // A change outside shifts it; one touching it unfolds.
    let mut f = folds.clone();
    f.map(0, 0, 3);
    assert_eq!(
        f.display(&format!("abc{src}")),
        "abcint main() {…}\nint y;\n"
    );
    let mut f = folds.clone();
    f.map(open + 2, open + 3, 0);
    assert!(!f.is_folded(src, 1));
    // Toggling again unfolds; a line with nothing to fold does nothing.
    assert!(folds.toggle_line(src, 1));
    assert_eq!(folds.display(src), src);
    assert!(!folds.toggle_line(src, 2));
}

/// Every fixture's syntax colours, character by character (whitespace
/// aside), against the classes the site's `cppHighlight` gave.
#[test]
fn syntax_classes_match_site() {
    let golden = include_str!("data/site-syntax.txt");
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let (mut chars, mut wrong) = (0, vec![]);
    for block in golden.split("\n\n") {
        let mut lines = block.lines();
        let Some(path) = lines.next() else { continue };
        let src = std::fs::read_to_string(format!("{root}/{path}")).unwrap();
        let rows: Vec<&str> = src.split('\n').collect();
        // Site classes per (line, char column).
        let mut want = std::collections::HashMap::new();
        for l in lines {
            let f: Vec<&str> = l.split(' ').collect();
            let (line, a, b): (usize, usize, usize) = (
                f[0].parse().unwrap(),
                f[1].parse().unwrap(),
                f[2].parse().unwrap(),
            );
            for col in a..b {
                want.insert((line, col), f[3].to_string());
            }
        }
        let got_spans = spans(Lang::Cpp, &src);
        let class_at = |byte: usize| {
            got_spans
                .iter()
                .find(|(r, _)| r.contains(&byte))
                .map(|(_, t)| t.class().to_string())
        };
        let mut start = 0;
        for (i, row) in rows.iter().enumerate() {
            for (col, (off, c)) in row.char_indices().enumerate() {
                if c.is_whitespace() {
                    continue;
                }
                chars += 1;
                let want = want.get(&(i + 1, col)).cloned();
                let got = class_at(start + off);
                if want != got {
                    wrong.push(format!(
                        "{path}:{}:{col} {c:?} site {want:?} app {got:?}",
                        i + 1
                    ));
                }
            }
            start += row.len() + 1;
        }
    }
    // The divergences left are Lezer's own misparses (a second declarator
    // in a comma list read as a type), listed in the Task 11 report.
    let allowed = [
        "site-syntax-sink.cpp:13:17",
        "site-syntax-sink.cpp:17:21",
        // `>>>` closing three templates: Lezer reads shifts and a compare.
        "shortestPathDAG.cpp:23:4 ",
        "shortestPathDAG.cpp:23:5 ",
        "shortestPathDAG.cpp:23:6 ",
        "shortestPathDAG.cpp:23:7 ",
        "shortestPathDAG.cpp:23:8 ",
        "shortestPathDAG.cpp:23:9 ",
        "shortestPathDAG.cpp:23:11 ",
        "shortestPathDAG.cpp:23:12 ",
        "shortestPathDAG.cpp:23:13 ",
        "shortestPathDAG.cpp:23:14 ",
        "shortestPathDAG.cpp:23:15 ",
        "shortestPathDAG.cpp:23:16 ",
        "shortestPathDAG.cpp:23:39 ",
        // `std::bitset<8> bs(5)`: a template with a number argument,
        // read as `std::bitset < 8 > bs(5)`.
        "structlike.cpp:7:",
    ];
    let unexpected: Vec<&String> = wrong
        .iter()
        .filter(|w| !allowed.iter().any(|a| w.contains(a)))
        .collect();
    assert!(chars > 20_000, "{chars}");
    assert!(
        unexpected.is_empty(),
        "{} of {chars}:\n{}",
        unexpected.len(),
        unexpected
            .iter()
            .take(1000)
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn token_styles_carry_weight_and_slant() {
    // Bold keywords and oblique comments come from the token, not the colour.
    assert_eq!(Token::Keyword.style().1, 700);
    assert!(Token::Comment.style().2);
    assert!(!Token::Meta.style().2);
    assert_eq!(Token::Comment.style().0, Token::Meta.style().0);
    for t in [
        Token::Type,
        Token::Number,
        Token::String,
        Token::Comment,
        Token::Meta,
    ] {
        assert_eq!(t.style().1, 400, "{t:?}");
    }
}

#[test]
fn line_commands_are_char_safe() {
    // deleteLine keeps the column in chars, not bytes.
    let run = |marked: &str, k: Key| {
        let (mut src, sel) = parse(marked);
        let mut m = Model::default();
        m.select(sel);
        m.key(&mut src, k, 1.);
        mark(&src, m.sel)
    };
    assert_eq!(run("a|\né", Key::DeleteLine), "é|");
    assert_eq!(run("éü|x\nabcd", Key::DeleteLine), "ab|cd");
    assert_eq!(run("ab|c\n😀é", Key::DeleteLine), "😀é|");
    assert_eq!(run("a😀|\nxyz", Key::DeleteLine), "xy|z");
    assert_eq!(run("é|\nü", Key::MoveLineDown), "ü\né|");
    assert_eq!(run("😀\nü|", Key::MoveLineUp), "ü|\n😀");
    assert_eq!(run("é|ü", Key::CopyLineDown), "éü\né|ü");
    assert_eq!(run("é|ü", Key::CopyLineUp), "é|ü\néü");
    assert_eq!(run("é😀|", Key::Backspace), "é|");
    assert_eq!(run("  é|", Key::Home { extend: false }), "  |é");
    assert_eq!(run("é|", Key::ToggleComment), "// é|");
    // Every command at every char boundary of non-ASCII text: no panic,
    // and the selection always lands on a char boundary.
    let docs = ["é\nü😀\n  ab\n😀(é)\n", "{ü}\n\tü\n😀", "a\né", "😀"];
    let keys = [
        Key::Enter,
        Key::Tab,
        Key::ShiftTab,
        Key::Backspace,
        Key::Escape,
        Key::ToggleComment,
        Key::MoveLineUp,
        Key::MoveLineDown,
        Key::CopyLineUp,
        Key::CopyLineDown,
        Key::DeleteLine,
        Key::IndentMore,
        Key::IndentLess,
        Key::SelectLine,
        Key::MatchingBracket,
        Key::Home { extend: true },
        Key::StartCompletion,
        Key::Undo,
        Key::Redo,
    ];
    for doc in docs {
        for (at, _) in doc.char_indices().chain([(doc.len(), ' ')]) {
            for k in keys {
                let mut src = doc.to_string();
                let mut m = Model::default();
                m.select(Sel::cursor(at));
                m.key(&mut src, k, 1.);
                m.text(&mut src, "é", 1.01);
                m.poll(&src, 2.);
                assert!(
                    src.is_char_boundary(m.sel.anchor) && src.is_char_boundary(m.sel.head),
                    "{doc:?} at {at} {k:?}"
                );
            }
        }
    }
}
