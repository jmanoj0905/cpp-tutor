//! What the program reads from its standard input: a field under the editor
//! while the program has a line that reads some.
use crate::{
    run::reads_stdin,
    scene::{FontSpec, Line, NodeStyle},
    state::AppState,
    theme::{css_text, dots, Theme as T},
};
use eframe::egui::*;
use layout::shell::LINE;

pub const ID: &str = "stdin";
const TITLE_H: f32 = 8. + 11. * LINE;
const ROW: f32 = 18.;
const FONT: FontSpec = FontSpec::mono(12.);
const EMPTY: &str = "The program read nothing: its input is empty. Edit code to give it some.";

/// How much of the code column this takes, `column` high.
pub fn height(s: &AppState, column: f32) -> f32 {
    match (reads_stdin(&s.source), s.trace()) {
        (false, _) => 0.,
        (true, true) if s.stdin.is_empty() => 30.,
        (true, true) => 0.,
        (true, false) => {
            let rows = s.stdin.split('\n').count().clamp(3, 8);
            (TITLE_H + 6. + rows as f32 * ROW + 8.).min(column / 2.)
        }
    }
}

pub fn show(ui: &mut Ui, s: &mut AppState) {
    let r = ui.max_rect();
    if s.trace() {
        ui.painter().rect_filled(r, 0., T::notice());
        let at = r.min + vec2(12., 0.);
        css_text(
            ui.painter(),
            at,
            EMPTY,
            FONT,
            0.,
            r.height(),
            T::ink(),
            None,
        );
        let style = NodeStyle::new().fill(T::notice());
        s.scene.node(
            || "stdin.empty".into(),
            r,
            style.text(EMPTY, FONT, T::ink()),
        );
        return;
    }
    dots(ui.painter(), r.left_top(), r.right_top());
    let style = NodeStyle::new().sides(Line::dotted(T::ink()), Line::NONE, Line::NONE, Line::NONE);
    s.scene.node(|| "stdin".into(), r, style);
    let title = "INPUT";
    let font = FontSpec::new(11., 700);
    let title_box = Rect::from_min_size(r.min, vec2(r.width(), TITLE_H));
    let at = r.min + vec2(12., 8.);
    css_text(
        ui.painter(),
        at,
        title,
        font,
        1.,
        11. * LINE,
        T::stdout_title(),
        None,
    );
    let style = NodeStyle::new().text(title, font, T::stdout_title());
    s.scene.node(|| "stdin.title".into(), title_box, style);

    let field = Rect::from_min_max(
        pos2(r.left() + 12., title_box.bottom() + 6.),
        r.max - vec2(12., 8.),
    );
    let mut body = ui.new_child(
        UiBuilder::new()
            .id_salt("stdin-field")
            .max_rect(field)
            .layout(Layout::top_down(Align::Min)),
    );
    let before = s.stdin.clone();
    let editable = s.editable();
    let out = ScrollArea::vertical()
        .id_salt("stdin")
        .auto_shrink([false, false])
        .show(&mut body, |ui| {
            let edit = TextEdit::multiline(&mut s.stdin)
                .id(Id::new(ID))
                .font(FONT.id())
                .frame(false)
                .margin(Margin::ZERO)
                .text_color(T::ink())
                .interactive(editable)
                .desired_width(f32::INFINITY)
                .desired_rows((field.height() / ROW) as usize)
                .hint_text(
                    RichText::new("Write here what the program reads, before you run it. Like this: 5 1 2 3 4 5")
                        .font(FONT.id())
                        .color(T::ink_soft()),
                );
            ui.add_sized(vec2(field.width(), field.height()), edit)
        });
    out.inner.on_hover_cursor(CursorIcon::Text);
    let style = NodeStyle::new().text(&s.stdin, FONT, T::ink());
    s.scene.node(|| "stdin.text".into(), field, style);
    if s.stdin != before {
        s.edited()
    }
}
