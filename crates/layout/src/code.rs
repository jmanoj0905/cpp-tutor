//! The site's code pane (`legacy-web:frontend/src/CodePanel.tsx`, the
//! CodeMirror gutters and the `.editor`/`.cm-*` rules in `index.css`). Pure
//! numbers in CSS pixels (points); `px` is the code font size (14 at M).

/// CodeMirror's `.cm-scroller` line-height.
pub const LINE: f32 = 1.4;
/// `.cm-content` padding: 4px top and bottom.
pub const PAD_Y: f32 = 4.;
/// `.cm-line` padding: 0 2px 0 6px.
pub const LINE_PAD_LEFT: f32 = 6.;
/// `.cm-exec-gutter` width (the arrows and the compile-error cross).
pub const EXEC_W: f32 = 18.;
/// `.cm-line.cm-bp` and friends: the inset bar on a line's left edge.
pub const BAR_W: f32 = 3.;
/// `.exec-arrow`: 11px bold, padding 0 2px, in a 14px line box.
pub const ARROW_PX: f32 = 11.;
pub const ARROW_H: f32 = 14.;
/// The fold marker CodeMirror draws on a foldable line.
pub const FOLD: &str = "\u{2304}";
/// The fold marker of a folded line.
pub const UNFOLD: &str = "\u{203a}";
/// `errorMarker`: the compile/UB error cross (inherits the 14px code size).
pub const CROSS: &str = "\u{2716}";
pub const ARROW: &str = "\u{25b6}";

/// `.cm-tooltip.cm-tooltip-autocomplete > ul`: `min-width: 250px`,
/// `max-width: min(700px, 95vw)`.
pub const COMPLETE_MIN_W: f32 = 250.;
pub const COMPLETE_MAX_W: f32 = 700.;

/// The height of a character's box (`coordsAtPos`: the font's ascent plus
/// descent, 1.32 em for JetBrains Mono, on whole pixels): what a bracket
/// mark covers and where the completion tooltip starts below the caret.
pub fn glyph_h(px: f32) -> f32 {
    (px * 1.32).floor()
}

/// The height of one code line: 1.4 em, snapped down to Chrome's 1/64 px
/// layout unit (19.59375 at 14px, so line 21 starts 0.12 above 20 × 19.6).
pub fn line_h(px: f32) -> f32 {
    (px * LINE * 64.).floor() / 64.
}

/// The top of 1-based `line` in a pane whose content starts at `top`.
pub fn line_top(top: f32, line: i32, px: f32) -> f32 {
    top + PAD_Y + (line - 1) as f32 * line_h(px)
}

/// The gutter strip's columns, left to right, and its whole width
/// (including the 1px dotted right border).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gutter {
    pub exec: f32,
    pub numbers: f32,
    pub fold: f32,
    pub width: f32,
}

/// The gutters for a `lines`-line document: the line-number column fits
/// the largest number (`initialSpacer`) plus its padding 0 4px 0 6px; the
/// fold column one glyph plus 1px a side.
pub fn gutter(px: f32, lines: usize) -> Gutter {
    let digits = lines.max(1).to_string().len() as f32;
    let numbers = 10. + digits * 0.6 * px;
    let fold = 0.6 * px + 2.;
    Gutter {
        exec: EXEC_W,
        numbers,
        fold,
        width: EXEC_W + numbers + fold + 1.,
    }
}

/// The exec arrow's box (`.exec-arrow`, padding included) on a line whose
/// top is `top`: at the gutter's left, its 14px line box centred.
pub fn arrow_box(left: f32, top: f32, px: f32) -> (f32, f32, f32, f32) {
    (
        left,
        top + (line_h(px) - ARROW_H) / 2.,
        0.6 * ARROW_PX + 4.,
        ARROW_H,
    )
}

/// The word at the right end of a line while playing back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    /// The line the last step ran.
    Ran,
    /// The line about to run.
    Next,
    /// Both: a loop on one line, say.
    RanNext,
    /// The line the program broke on.
    Error,
    /// The line the program ended on.
    End,
}
impl Tag {
    pub fn text(self) -> &'static str {
        match self {
            Self::Ran => "ran",
            Self::Next => "next",
            Self::RanNext => "ran \u{b7} next",
            Self::Error => "error",
            Self::End => "end",
        }
    }
    /// `line`'s tag, given the line that just ran, the next one, and whether
    /// the program broke on the next one.
    pub fn of(line: i32, just: Option<i32>, next: Option<i32>, broke: bool) -> Option<Self> {
        match (just == Some(line), next == Some(line)) {
            (_, true) if broke => Some(Self::Error),
            (true, true) => Some(Self::RanNext),
            (false, true) => Some(Self::Next),
            (true, false) => Some(Self::Ran),
            (false, false) => None,
        }
    }
    /// The same at the last step of a program that ended: nothing is next.
    pub fn at_the_end(self) -> Self {
        match self {
            Self::Next | Self::RanNext => Self::End,
            tag => tag,
        }
    }
    /// The tag's box on a line whose top is `top`, against the pane's right
    /// edge: (left, top, width, height).
    pub fn rect(self, right: f32, top: f32, px: f32) -> (f32, f32, f32, f32) {
        let w = self.text().chars().count() as f32 * 0.6 * TAG_PX + 10.;
        (
            right - TAG_RIGHT - w,
            top + (line_h(px) - TAG_H) / 2.,
            w,
            TAG_H,
        )
    }
}
pub const TAG_PX: f32 = 10.;
pub const TAG_H: f32 = 15.;
/// Kept free right of a tag, for the scroll bar.
pub const TAG_RIGHT: f32 = 12.;
/// What the text gets to scroll clear of the widest tag.
pub const TAG_ROOM: f32 = 10. * 0.6 * TAG_PX + 10. + TAG_RIGHT + 8.;
/// The centre and radius of a breakpoint's dot in the exec gutter, right of
/// the arrow.
pub fn dot(left: f32, top: f32, px: f32) -> (f32, f32, f32) {
    (left + EXEC_W - 4., top + line_h(px) / 2., 2.5)
}

/// The relative gutter's current line: the just-executed line, else the
/// next one (`exec?.justExecuted ?? exec?.next`).
pub fn current_line(just_executed: Option<i32>, next: Option<i32>) -> Option<i32> {
    just_executed.or(next)
}

/// The number shown beside `line` and whether it is the current one
/// (drawn bold in ink). Relative numbering shows the distance from the
/// current line, the current line its own number; absolute numbering is
/// the stock gutter, with no current line.
pub fn line_label(line: i32, current: Option<i32>, relative: bool) -> (String, bool) {
    match current.filter(|_| relative) {
        Some(c) if c == line => (line.to_string(), true),
        Some(c) => ((line - c).abs().to_string(), false),
        None => (line.to_string(), false),
    }
}

/// The 1-based lines that get a fold marker: each line where a `{ ... }`
/// block (or a block comment) starts and that ends on a later line, as
/// `lang-cpp`'s fold props give (blocks, bodies, initializer lists, and
/// comments). Braces inside strings, character literals and comments are
/// skipped.
pub fn fold_lines(src: &str) -> Vec<usize> {
    fold_ranges(src).into_iter().map(|r| r.line).collect()
}

/// A foldable range: what clicking the fold marker on 1-based `line`
/// hides, as byte offsets (`foldInside`: just after the `{` to just
/// before the `}`; a block comment inside its `/*` and `*/`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoldRange {
    pub line: usize,
    pub from: usize,
    pub to: usize,
}

/// The fold range of every foldable line, in line order. A line where
/// several ranges start folds the outermost (`syntaxFolding` keeps the
/// last match walking out from the line end).
pub fn fold_ranges(src: &str) -> Vec<FoldRange> {
    #[derive(PartialEq)]
    enum S {
        Code,
        Line,
        Block(usize, usize),
        Str(char),
    }
    let mut out: Vec<FoldRange> = Vec::new();
    let mut open = Vec::new();
    let mut state = S::Code;
    let mut line = 1;
    let mut chars = src.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let next = chars.peek().map(|&(_, c)| c);
        match state {
            S::Code => match c {
                '/' if next == Some('/') => state = S::Line,
                '/' if next == Some('*') => {
                    chars.next();
                    state = S::Block(line, i + 2)
                }
                '"' | '\'' => state = S::Str(c),
                '{' => open.push((line, i + 1)),
                '}' => {
                    if let Some((start, from)) = open.pop() {
                        if start < line {
                            out.push(FoldRange {
                                line: start,
                                from,
                                to: i,
                            })
                        }
                    }
                }
                _ => {}
            },
            S::Line if c == '\n' => state = S::Code,
            S::Block(start, from) if c == '*' && next == Some('/') => {
                chars.next();
                if start < line {
                    out.push(FoldRange {
                        line: start,
                        from,
                        to: i,
                    })
                }
                state = S::Code
            }
            // An escape (a backslash-newline continues the string).
            S::Str(_) if c == '\\' => {
                line += usize::from(chars.next().map(|(_, c)| c) == Some('\n'))
            }
            S::Str(q) if c == q || c == '\n' => state = S::Code,
            _ => {}
        }
        if c == '\n' {
            line += 1;
        }
    }
    // Outermost first within a line: the earliest `from`.
    out.sort_unstable_by_key(|r| (r.line, r.from));
    out.dedup_by_key(|r| r.line);
    out
}

#[test]
fn gutter_matches_site() {
    // Two-digit documents: exec 18 + numbers 26.8 + fold 10.4 + 1px border.
    let g = gutter(14., 23);
    assert_eq!(g.exec, 18.);
    assert!((g.numbers - 26.8).abs() < 1e-4 && (g.fold - 10.4).abs() < 1e-4);
    assert!((g.width - 56.25).abs() < 0.1);
    // One digit (ub/invalid-read, 6 lines): 47.84 on the site.
    assert!((gutter(14., 6).width - 47.84).abs() < 0.1);
    assert_eq!(line_h(14.), 19.59375);
    // code.line[21] of stl-node-containers: top 439.88 in a pane at 44.
    let r = line_top(44., 21, 14.);
    assert!((r - 439.88).abs() < 0.01, "{r}");
}

#[test]
fn relative_line_numbers_match_site() {
    // stl-node-containers: the just-executed line 21 is current.
    assert_eq!(line_label(21, Some(21), true), ("21".into(), true));
    assert_eq!(line_label(1, Some(21), true), ("20".into(), false));
    assert_eq!(line_label(22, Some(21), true), ("1".into(), false));
    assert_eq!(line_label(23, Some(21), true), ("2".into(), false));
    // Absolute numbering is the stock gutter: no current line.
    assert_eq!(line_label(22, Some(21), false), ("22".into(), false));
    // No current line yet: absolute numbers.
    assert_eq!(line_label(4, None, true), ("4".into(), false));
}

#[test]
fn current_line_is_just_executed_else_next() {
    assert_eq!(current_line(Some(9), Some(10)), Some(9));
    assert_eq!(current_line(None, Some(3)), Some(3));
    assert_eq!(current_line(None, None), None);
}

#[test]
fn fold_lines_match_site() {
    let cases: [(&str, &[usize]); 8] = [
        (
            include_str!("../../../tests/fixtures/recursion/nqueens.cpp"),
            &[3, 4, 10, 12, 16],
        ),
        (
            include_str!("../../../tests/fixtures/dp/compile-error.cpp"),
            &[5, 12, 13, 22, 28],
        ),
        (
            include_str!("../../../tests/fixtures/shapes/tree-insert.cpp"),
            &[2, 9, 16, 24],
        ),
        (
            include_str!("../../../tests/fixtures/dp/coin-change.cpp"),
            &[4, 9, 10],
        ),
        (
            include_str!("../../../tests/fixtures/recursion/fib.cpp"),
            &[1, 5],
        ),
        (
            include_str!("../../../tests/fixtures/stl/node-containers.cpp"),
            &[8],
        ),
        (
            include_str!("../../../tests/fixtures/ub/invalid-read.cpp"),
            &[1],
        ),
        (
            include_str!("../../../tests/fixtures/graph/shortestPathDAG.cpp"),
            &[8, 9, 13, 15, 22, 24, 35, 36],
        ),
    ];
    for (src, want) in cases {
        let got: Vec<usize> = fold_lines(src).into_iter().filter(|&l| l <= 40).collect();
        assert_eq!(got, want, "{}", src.lines().next().unwrap_or(""));
    }
    // Braces in strings, chars and comments are not blocks; a multi-line
    // block comment folds.
    let src =
        "int a() {\n  const char* s = \"{\";\n  char c = '{'; // {\n}\n/* a\n b */\nint b() { }\n";
    assert_eq!(fold_lines(src), vec![1, 5]);
    // A backslash-newline continues a string (and still counts the line).
    let src = "int f() {\n  const char* s = \"a\\\n{\";\n}\nint g() {\n}\n";
    assert_eq!(fold_lines(src), vec![1, 5]);
}

#[test]
fn fold_ranges_are_lang_cpp_fold_inside() {
    // `foldInside`: from just after `{` to just before `}`; the outermost
    // range a line starts wins (`syntaxFolding`); comments fold inside
    // their `/*` and `*/`.
    let src = "int main() { if (a) {\n  x;\n  }\n}\n/* a\n b */\n";
    let got = fold_ranges(src);
    let at = |s: &str| src.find(s).unwrap();
    assert_eq!(
        got,
        vec![
            FoldRange {
                line: 1,
                from: at("{") + 1,
                to: src.rfind('}').unwrap()
            },
            FoldRange {
                line: 5,
                from: at("/*") + 2,
                to: at("*/")
            },
        ]
    );
    // The site, folding line 1 of `int main() {…}`: the placeholder sits
    // between the braces.
    let src = "int main() {\n  return 0;\n}\n";
    let r = fold_ranges(src)[0];
    assert_eq!((&src[..r.from], &src[r.to..]), ("int main() {", "}\n"));
    // fold_lines is the lines of these ranges.
    assert_eq!(fold_lines(src), vec![1]);
}
