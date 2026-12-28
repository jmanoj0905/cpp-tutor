//! GCC's diagnostics as a list: where each error is, what it says, and what
//! the compiler suggests.
use crate::split_digits;

/// One compiler or linker error.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Diagnostic {
    /// In the program's own source. For an error inside a library header
    /// this is the line of the program that led there.
    pub line: Option<u32>,
    /// 1-based, as GCC counts it: on screen, with tab stops every 8. See
    /// [`byte_of_column`].
    pub column: Option<u32>,
    pub message: String,
    /// What to try, in the compiler's words: `add #include <climits>`.
    pub hints: Vec<String>,
    pub notes: Vec<Note>,
}

/// Further information the compiler gives about an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub line: Option<u32>,
    pub text: String,
}

struct Location<'a> {
    file: &'a str,
    line: u32,
    column: Option<u32>,
    rest: &'a str,
}

/// `file:line:column: rest` (the column is optional).
fn location(text: &str) -> Option<Location<'_>> {
    let (at, _) = text.match_indices(':').find(|&(i, _)| {
        let (digits, rest) = split_digits(&text[i + 1..]);
        !digits.is_empty() && rest.starts_with(':')
    })?;
    let (line, rest) = split_digits(&text[at + 1..]);
    let rest = &rest[1..];
    let (column, after) = split_digits(rest);
    let (column, rest) = match after.strip_prefix(':') {
        Some(after) if !column.is_empty() => (column.parse().ok(), after),
        _ => (None, rest),
    };
    Some(Location {
        file: &text[..at],
        line: line.parse().ok()?,
        column,
        rest: rest.trim_start(),
    })
}

/// The part of `s` between GCC's quotes, curly or plain, from the first one.
fn quoted(s: &str) -> Option<&str> {
    let open = s.find(['‘', '\''])?;
    let inner = &s[open..];
    let inner = &inner[inner.chars().next()?.len_utf8()..];
    // `operator'` never ends a name, so the last closing quote is the end.
    let close = inner.find(['’', '\''])?;
    Some(&inner[..close])
}

/// Moves what GCC suggests at the end of a message into a hint.
fn take_suggestion(message: &mut String, hints: &mut Vec<String>) {
    if let Some(at) = message.find("; did you mean ") {
        if let Some(name) = quoted(&message[at..]) {
            push(hints, format!("did you mean {name}?"));
            message.truncate(at)
        }
    }
}

fn push(list: &mut Vec<String>, text: String) {
    if !list.contains(&text) {
        list.push(text)
    }
}

/// Members of the standard library's strings that C++20 brought.
const STRING_20: [&str; 2] = ["starts_with", "ends_with"];
/// Names of the library that C++20 brought, and that say so on their own.
const NAMES_20: [&str; 14] = [
    "ranges",
    "ssize",
    "erase_if",
    "popcount",
    "has_single_bit",
    "bit_ceil",
    "bit_floor",
    "bit_width",
    "bit_cast",
    "countl_zero",
    "countr_zero",
    "midpoint",
    "co_return",
    "co_yield",
];
/// The same, but a program may well have its own: only after `std::`.
const STD_20: [&str; 9] = [
    "format",
    "span",
    "views",
    "numbers",
    "jthread",
    "integral",
    "same_as",
    "identity",
    "source_location",
];
const HEADERS_23: [&str; 4] = ["print", "generator", "flat_map", "flat_set"];

/// What to say when `text`, an error or a note about C++, is about something
/// that came after the C++17 that programs are compiled as.
fn newer(text: &str) -> Option<String> {
    let name = quoted(text);
    let (name, std) = if let Some(at) = text.find("only available ") {
        let std = ["c++20", "C++20", "c++23", "C++23"];
        let std = std.iter().find(|s| text[at..].contains(**s))?;
        let name = name?;
        let name = name.strip_prefix("std::").unwrap_or(name);
        (name.to_owned(), &std[3..])
    } else if let Some((class, member)) = text.split_once(" has no member named ") {
        let member = quoted(member)?;
        // Its own class, not what it holds: `std::vector<std::set<int> >`.
        let class = class.split_once("std::")?.1;
        let class = class.split(['<', '’', '\'']).next()?;
        let keyed = class.ends_with("set") || class.ends_with("map");
        let string = class.contains("string");
        let std = match member {
            "contains" if keyed => "20",
            "contains" if string => "23",
            m if string && STRING_20.contains(&m) => "20",
            _ => return None,
        };
        (member.to_owned(), std)
    } else if let Some(header) = text.strip_suffix(": No such file or directory") {
        HEADERS_23.contains(&header).then_some(())?;
        (format!("<{header}>"), "23")
    } else {
        let missing = ["not declared", "not been declared", "not a member of ‘std’"];
        missing.iter().any(|m| text.contains(m)).then_some(())?;
        let name = name?;
        let bare = name.strip_prefix("std::").unwrap_or(name);
        let std = bare != name || text.contains("of ‘std’");
        (NAMES_20.contains(&bare) || std && STD_20.contains(&bare)).then_some(())?;
        (bare.to_owned(), "20")
    };
    Some(format!(
        "cpp-tutor compiles C++17, and {name} needs C++{std}"
    ))
}

/// Every error in `stderr`, for a program compiled as `source`.
pub(crate) fn parse(stderr: &str, source: &str) -> Vec<Diagnostic> {
    let own = |file: &str| file.rsplit('/').next() == Some(source);
    let newer = |text: &str| newer(text).filter(|_| source.ends_with(".cpp"));
    let mut out: Vec<Diagnostic> = Vec::new();
    // The program's line that led into the header now being reported.
    let mut from: Option<(u32, Option<u32>)> = None;
    // Whether notes still belong to an error, and list alternatives.
    let (mut open, mut alternatives) = (false, false);
    for text in stderr.lines() {
        // The source as GCC echoes it, whatever it says: `   5 | code`.
        let (_, echoed) = split_digits(text.trim_start());
        if echoed.trim_start().starts_with('|') {
            continue;
        }
        // The way into a header: the program's own line is the last of it.
        let first = text.strip_prefix("In file included from ");
        if first.is_some() {
            from = None
        }
        let into = first.or_else(|| text.strip_prefix("                 from "));
        if let Some(into) = into {
            // It ends in `,` when there is more.
            let into = into.trim_end_matches([',', ':']);
            if let Some((file, line)) = into.rsplit_once(':') {
                if own(file) {
                    from = line.parse().ok().map(|l| (l, None))
                }
            }
            continue;
        }
        if let Some(d) = linker(text, source) {
            if !out.contains(&d) {
                out.push(d)
            }
            open = false;
            continue;
        }
        let Some(at) = location(text) else {
            // A new place starts a new error, not the notes of the last one.
            if text.contains(": In instantiation of ") {
                from = None
            }
            continue;
        };
        if at.rest.starts_with("required from here") && own(at.file) {
            from = Some((at.line, at.column));
            continue;
        }
        let error = ["error: ", "fatal error: "]
            .iter()
            .find_map(|k| at.rest.strip_prefix(k));
        if let Some(message) = error {
            let (line, column) = match from {
                _ if own(at.file) => (Some(at.line), at.column),
                Some((line, column)) => (Some(line), column),
                None => (None, None),
            };
            let mut d = Diagnostic {
                line,
                column,
                message: message.trim_end().to_owned(),
                ..Default::default()
            };
            take_suggestion(&mut d.message, &mut d.hints);
            // A name that looks alike is no help then.
            if let Some(hint) = newer(&d.message) {
                d.hints = vec![hint]
            }
            if !own(at.file) {
                let header = at.file.rsplit('/').next().unwrap_or(at.file);
                d.notes.push(Note {
                    line: None,
                    text: format!("found inside the library header {header}"),
                });
            }
            alternatives = false;
            // One mistake in a template is reported once per use inside the
            // library.
            open = !out
                .iter()
                .any(|o| (o.line, o.column, &o.message) == (d.line, d.column, &d.message));
            if open {
                out.push(d)
            }
            continue;
        }
        let Some(note) = at.rest.strip_prefix("note: ") else {
            // A warning's notes are not an error's.
            open &= !at.rest.starts_with("warning: ");
            continue;
        };
        let Some(d) = out.last_mut().filter(|_| open) else {
            continue;
        };
        let note = note.trim();
        if let Some(hint) = newer(note) {
            d.hints = vec![hint];
        } else if note.starts_with("suggested alternative") {
            alternatives = true;
            if let Some(name) = quoted(note) {
                push(&mut d.hints, format!("did you mean {name}?"))
            }
        } else if let Some(name) =
            quoted(note).filter(|n| alternatives && note.len() <= n.len() + 6)
        {
            push(&mut d.hints, format!("did you mean {name}?"))
        } else if let Some(at) = note.find("#include ") {
            alternatives = false;
            let header = note[at..].trim_end_matches(['?', '’', '\'']);
            push(&mut d.hints, format!("add {header}"))
        } else {
            alternatives = false;
            if own(at.file) {
                d.notes.push(Note {
                    line: Some(at.line),
                    text: note.to_owned(),
                })
            }
        }
    }
    out
}

/// `…usercode.cpp:5:(.text+0x2c): undefined reference to `f()'`.
fn linker(text: &str, source: &str) -> Option<Diagnostic> {
    let at = text
        .find("undefined reference to ")
        .or_else(|| text.find("multiple definition of "))?;
    let message = text[at..].split("; ").next().unwrap_or("").trim();
    let line = text[..at].rfind(source).and_then(|i| {
        let rest = text[i + source.len()..].strip_prefix(':')?;
        split_digits(rest).0.parse().ok()
    });
    let mut hints = Vec::new();
    if message == "undefined reference to `main'" {
        hints.push("every program needs an int main() function".to_owned())
    }
    Some(Diagnostic {
        line,
        message: message.to_owned(),
        hints,
        ..Default::default()
    })
}

/// The byte in `line` at GCC's 1-based `column`: a tab reaches the next
/// multiple of 8, and a wide character takes two columns.
pub fn byte_of_column(line: &str, column: u32) -> usize {
    let mut at = 1;
    for (i, c) in line.char_indices() {
        if at >= column {
            return i;
        }
        at += match c {
            '\t' => 8 - (at - 1) % 8,
            c if wide(c) => 2,
            _ => 1,
        };
    }
    line.len()
}

/// East Asian wide characters and emoji, near enough to place a cursor.
fn wide(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff
        | 0xfe30..=0xfe6f | 0xff00..=0xff60 | 0xffe0..=0xffe6
        | 0x1f300..=0x1f64f | 0x1f900..=0x1f9ff | 0x20000..=0x3fffd)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GCC 13's own output for one program with many mistakes.
    const MANY: &str = include_str!("../tests/data/many-errors.stderr");
    const LINKER: &str = include_str!("../tests/data/linker.stderr");

    fn found() -> Vec<Diagnostic> {
        parse(MANY, "usercode.cpp")
    }

    #[test]
    fn every_error_keeps_its_line_and_column() {
        let at: Vec<_> = found()
            .iter()
            .map(|d| (d.line.unwrap(), d.column.unwrap(), d.message.clone()))
            .collect();
        let want = [
            (5, 20, "‘INT_MAX’ was not declared in this scope"),
            (
                7,
                10,
                "‘class std::vector<int>’ has no member named ‘push_bak’",
            ),
            (8, 5, "‘vector’ was not declared in this scope"),
            (8, 12, "expected primary-expression before ‘int’"),
            (10, 5, "expected ‘,’ or ‘;’ before ‘cout’"),
            (11, 13, "‘coutn’ was not declared in this scope"),
            (14, 37, "‘undefinedthing’ was not declared in this scope"),
            // Three places in the library, one mistake here.
            (
                13,
                14,
                "no match for ‘operator<’ (operand types are ‘P’ and ‘P’)",
            ),
        ];
        assert_eq!(
            at,
            want.map(|(l, c, m)| (l, c, m.to_owned())),
            "in the compiler's order"
        );
    }

    #[test]
    fn the_compilers_suggestions_become_hints() {
        let d = found();
        assert_eq!(d[0].hints, ["add #include <climits>"]);
        assert!(d[0].notes.is_empty(), "the hint says it: {:?}", d[0].notes);
        assert_eq!(d[1].hints, ["did you mean push_back?"]);
        assert_eq!(
            d[2].hints,
            [
                "did you mean std::vector?",
                "did you mean std::pmr::vector?"
            ]
        );
        assert!(d[3].hints.is_empty());
        assert_eq!(d[5].hints, ["did you mean count?"]);
        assert_eq!(
            d[7].notes[0].text,
            "found inside the library header predefined_ops.h"
        );
    }

    #[test]
    fn notes_about_the_program_keep_their_line() {
        let s = "usercode.cpp:4:9: error: redeclaration of ‘int x’\n    4 |     int x;\n\
                 usercode.cpp:3:9: note: ‘int x’ previously declared here\n\
                 /usr/include/a.h:9:1: note: candidate: ‘void f()’\n\
                 usercode.cpp:8:1: warning: no return statement\n\
                 usercode.cpp:2:1: note: about the warning\n";
        let d = parse(s, "usercode.cpp");
        assert_eq!(d.len(), 1);
        assert_eq!(
            d[0].notes,
            [Note {
                line: Some(3),
                text: "‘int x’ previously declared here".into()
            }]
        );
    }

    #[test]
    fn a_missing_header_is_an_error() {
        let s = "usercode.c:2:10: fatal error: nope.h: No such file or directory\n\
                 compilation terminated.\n";
        let d = parse(s, "usercode.c");
        assert_eq!((d[0].line, d[0].column), (Some(2), Some(10)));
        assert_eq!(d[0].message, "nope.h: No such file or directory");
    }

    #[test]
    fn linker_errors_keep_qualified_names() {
        let d = parse(LINKER, "usercode.cpp");
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].line, Some(5));
        assert_eq!(
            d[0].message,
            "undefined reference to `geo::Shape::area(int) const'"
        );
        assert_eq!(d[1].message, "undefined reference to `helper(int)'");
        let ce = crate::parse_compile_error(LINKER, crate::Lang::Cpp);
        assert_eq!(ce.message, d[0].message);
        let s = "/usr/bin/ld: /usr/lib/Scrt1.o: in function `_start':\n\
                 (.text+0x1b): undefined reference to `main'\n";
        let d = parse(s, "usercode.cpp");
        assert_eq!(d[0].hints, ["every program needs an int main() function"]);
        assert_eq!(d[0].line, None);
    }

    #[test]
    fn gcc_counts_columns_on_screen() {
        assert_eq!(byte_of_column("\tint best = INT_MAX;", 20), 12);
        let wide = "    const char* s = \"日本\"; int z = undefinedthing;";
        assert_eq!(
            byte_of_column(wide, 37),
            wide.find("undefinedthing").unwrap()
        );
        assert_eq!(byte_of_column("ab", 1), 0);
        assert_eq!(byte_of_column("ab", 99), 2);
        assert_eq!(byte_of_column("", 5), 0);
    }

    /// GCC 13 on programs that need more than C++17.
    #[test]
    fn what_a_later_standard_brought_says_so() {
        let hints = |text: &str, source: &str| {
            let d = parse(&format!("{source}:3:5: error: {text}\n"), source);
            d.into_iter().flat_map(|d| d.hints).collect::<Vec<_>>()
        };
        let set = "‘class std::unordered_set<int>’ has no member named ‘contains’";
        let string =
            "‘std::string’ {aka ‘class std::__cxx11::basic_string<char>’} has no member named";
        for (text, name, std) in [
            (set, "contains", 20),
            (
                "‘class std::map<int, int>’ has no member named ‘contains’",
                "contains",
                20,
            ),
            (&format!("{string} ‘starts_with’"), "starts_with", 20),
            (
                &format!("{string} ‘contains’; did you mean ‘c_str’?"),
                "contains",
                23,
            ),
            ("‘ranges’ has not been declared", "ranges", 20),
            ("‘std::ranges’ has not been declared", "ranges", 20),
            ("‘format’ is not a member of ‘std’", "format", 20),
            (
                "‘ssize’ was not declared in this scope; did you mean ‘size’?",
                "ssize",
                20,
            ),
            (
                "‘using enum’ only available with ‘-std=c++20’ or ‘-std=gnu++20’",
                "using enum",
                20,
            ),
            ("print: No such file or directory", "<print>", 23),
        ] {
            let want = format!("cpp-tutor compiles C++17, and {name} needs C++{std}");
            assert_eq!(hints(text, "usercode.cpp"), [want], "{text}");
        }
        for text in [
            "‘struct S’ has no member named ‘contains’",
            "‘class std::vector<std::set<int> >’ has no member named ‘contains’",
            "‘format’ was not declared in this scope",
            "nope.h: No such file or directory",
        ] {
            assert!(hints(text, "usercode.cpp").is_empty(), "{text}");
        }
        assert!(hints("‘ssize’ was not declared in this scope", "usercode.c").is_empty());
    }

    #[test]
    fn a_note_about_a_later_standard_is_the_hint() {
        let s = "usercode.cpp:1:19: error: ‘concept’ does not name a type; did you mean ‘const’?\n\
                 usercode.cpp:1:19: note: ‘concept’ only available with ‘-std=c++20’ or ‘-fconcepts’\n\
                 usercode.cpp:2:34: error: ‘span’ is not a member of ‘std’\n\
                 usercode.cpp:2:34: note: ‘std::span’ is only available from C++20 onwards\n";
        for (d, name) in parse(s, "usercode.cpp").iter().zip(["concept", "span"]) {
            let want = format!("cpp-tutor compiles C++17, and {name} needs C++20");
            assert_eq!(d.hints, [want]);
            assert!(d.notes.is_empty());
        }
    }

    /// What the program itself says is no error, and every error inside a
    /// header leads to the line that led there.
    #[test]
    fn echoed_code_is_no_error_and_headers_lead_back() {
        let stderr = "\
usercode.cpp:5:3: error: ‘x’ was not declared in this scope
    5 |   x(\"undefined reference to y\");
      |   ^
In file included from /usr/include/c++/13/vector:66,
                 from usercode.cpp:2:
/usr/include/c++/13/bits/stl_vector.h: In instantiation of ‘class std::vector<int&>’:
usercode.cpp:7:21:   required from here
/usr/include/c++/13/bits/stl_vector.h:10:5: error: forming pointer to reference type
/usr/include/c++/13/bits/stl_vector.h:20:5: error: forming reference to reference type
In file included from usercode.cpp:3:
/usr/include/odd.h:4:2: error: #error no
";
        let got: Vec<_> = parse(stderr, "usercode.cpp")
            .into_iter()
            .map(|d| (d.line, d.message))
            .collect();
        let want = [
            (Some(5), "‘x’ was not declared in this scope"),
            (Some(7), "forming pointer to reference type"),
            (Some(7), "forming reference to reference type"),
            (Some(3), "#error no"),
        ];
        assert_eq!(got, want.map(|(l, m)| (l, m.to_owned())));
    }
}
