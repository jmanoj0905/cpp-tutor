use crate::theme::Theme;
use eframe::egui::*;
use runner::Lang;
use tree_sitter::{Node, Parser};

pub fn parser(lang: Lang) -> Parser {
    let mut parser = Parser::new();
    parser
        .set_language(&match lang {
            Lang::Cpp => tree_sitter_cpp::LANGUAGE.into(),
            Lang::C => tree_sitter_c::LANGUAGE.into(),
        })
        .unwrap();
    parser
}
fn collect(n: Node<'_>, spans: &mut Vec<(usize, usize, Color32)>, depth: u32) {
    if depth > 160 {
        return;
    }
    let color = match n.kind() {
        "comment" => Theme::INK_SOFT,
        "system_lib_string" | "string_literal" | "char_literal" | "raw_string_literal" => {
            Theme::STRING
        }
        "true" | "false" | "number_literal" | "null" | "nullptr" => Theme::NUMBER,
        "type_identifier" | "primitive_type" | "sized_type_specifier" => Theme::TYPE,
        "return" | "while" | "for" | "if" | "else" | "const" | "using" | "namespace" | "auto"
        | "break" | "continue" | "class" | "struct" | "public" | "private" | "template"
        | "typename" | "switch" | "case" | "new" | "delete" => Theme::KEYWORD,
        "#include" | "#define" => Theme::INK_SOFT,
        _ => {
            for i in 0..n.child_count() {
                if let Some(child) = n.child(i) {
                    collect(child, spans, depth + 1);
                }
            }
            return;
        }
    };
    if !n.is_missing() {
        spans.push((n.start_byte(), n.end_byte(), color));
    }
}
pub fn layout(parser: &mut Parser, text: &str, size: f32) -> text::LayoutJob {
    let mut spans = vec![];
    if let Some(tree) = parser.parse(text, None) {
        collect(tree.root_node(), &mut spans, 0);
    }
    let mut job = text::LayoutJob::default();
    let mut cursor = 0;
    let fmt = |color| TextFormat {
        font_id: crate::theme::font(size, if color == Theme::KEYWORD { 700 } else { 400 }),
        color,
        line_height: Some(line_height(size)),
        ..Default::default()
    };
    for (start, end, color) in spans {
        if start < cursor
            || end <= start
            || !text.is_char_boundary(start)
            || !text.is_char_boundary(end)
        {
            continue;
        }
        if cursor < start {
            job.append(&text[cursor..start], 0., fmt(Theme::INK));
        }
        job.append(&text[start..end], 0., fmt(color));
        cursor = end;
    }
    if cursor < text.len() || text.is_empty() {
        job.append(&text[cursor..], 0., fmt(Theme::INK));
    }
    job
}
#[test]
fn cpp_preserves_text_and_colors() {
    let mut p = parser(Lang::Cpp);
    let s = "#include <vector>\nint main() { auto café = true; return 42; } // 日本語";
    let job = layout(&mut p, s, 14.);
    assert_eq!(job.text, s);
    for t in ["#include", "int", "auto", "true", "return", "42", "//"] {
        let i = s.find(t).unwrap();
        assert!(
            job.sections
                .iter()
                .any(|sect| sect.byte_range.contains(&i) && sect.format.color != Theme::INK),
            "{t}"
        );
    }
    assert_eq!(layout(&mut p, "std::vector<λ", 14.).text, "std::vector<λ");
}
/// CodeMirror's line box: 1.4 em on Chrome's 1/64 px grid.
pub fn line_height(size: f32) -> f32 {
    layout::code::line_h(size)
}
/// Avoid running Tree-sitter on every step and blink of the cursor.
#[derive(Default)]
pub struct Editor {
    cached: Option<(Lang, f32, std::sync::Arc<Galley>)>,
    pub last_line: Option<i32>,
    pub last_step: Option<usize>,
}
impl Editor {
    pub fn galley(&mut self, ui: &Ui, lang: Lang, src: &str, size: f32) -> std::sync::Arc<Galley> {
        if let Some((l, px, g)) = &self.cached {
            if *l == lang
                && *px == size
                && g.text() == src
                && g.pixels_per_point == ui.ctx().pixels_per_point()
            {
                return g.clone();
            }
        }
        let job = layout(&mut parser(lang), src, size);
        let g = ui.painter().layout_job(job);
        self.cached = Some((lang, size, g.clone()));
        g
    }
}
