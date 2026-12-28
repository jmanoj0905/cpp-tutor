//! The program's output, at the right column's top: one line until something
//! prints, then sized to it between 10 % and 60 % of the column (or pinned
//! by a drag of the divider under it), with a grey title, the output in a
//! scrolling 12px `pre`, and a dotted bottom border.
use crate::{
    output_rows::{OutputRows, OutputText, BIG},
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_galley, css_text, dots, Theme},
};
use eframe::egui::*;
use layout::shell::{
    flex_shrink, stdout_content_height, stdout_height, FlexItem, LINE, STDOUT_EMPTY_H,
};

const TITLE_H: f32 = 8. + 11. * LINE;
/// What a dragged stdout region always leaves under it: the tabs, their
/// margins and 80 px of memory.
pub const KEEP_BELOW: f32 = 18. + 39. + 18. + 80.;

/// Lines the output takes at `size` px in a column `width` wide (wrapped as
/// `white-space: pre-wrap` wraps; a final newline adds none).
fn lines(ctx: &Context, output: &str, size: f32, width: f32) -> usize {
    let text = output.strip_suffix('\n').unwrap_or(output);
    if text.is_empty() {
        return 0;
    }
    let font = FontSpec::mono(size);
    css_galley(
        ctx,
        text,
        font,
        0.,
        size * LINE,
        Theme::INK,
        Some(width - 24.),
    )
    .rows
    .len()
}

/// Columns of `size` px text that fit a pane `width` wide.
fn columns(ctx: &Context, size: f32, width: f32) -> usize {
    let advance = ctx.fonts_mut(|f| f.glyph_width(&FontSpec::mono(size).id(), '0'));
    ((width - 24.) / advance).floor().max(1.) as usize
}

/// The region's content height for this output in a right column `width`
/// wide (before the column's flex sizing).
pub fn content_height(
    ctx: &Context,
    output: &dyn OutputText,
    size: f32,
    width: f32,
    rows: &mut OutputRows,
) -> f32 {
    let n = if output.len() > BIG {
        rows.cover(output, columns(ctx, size, width));
        rows.count(output.len())
    } else {
        lines(ctx, &output.range(0..output.len()), size, width)
    };
    // The site's text is 12px; a bigger font setting grows the lines.
    stdout_content_height(n) + n as f32 * (size - 12.) * LINE
}

/// The region's height for `output`: one line while there is none, whatever
/// size it was dragged to, else [`height`].
#[allow(clippy::too_many_arguments)]
pub fn region_height(
    ctx: &Context,
    output: &dyn OutputText,
    size: f32,
    rows: &mut OutputRows,
    right: Vec2,
    pinned: Option<f32>,
    fixed: f32,
    below: Option<f32>,
) -> f32 {
    if output.is_empty() {
        return STDOUT_EMPTY_H;
    }
    let content = content_height(ctx, output, size, right.x, rows);
    let h = height(content, right.y, pinned, fixed, below);
    if pinned.is_some() {
        h
    } else {
        whole_lines(h, content, size)
    }
}

/// `height`, less the part of a line that would show at the top when the
/// `content` does not fit: the pane shows the end of the output.
pub fn whole_lines(height: f32, content: f32, size: f32) -> f32 {
    if height >= content - 0.5 {
        return height;
    }
    let line = size * LINE;
    let around = stdout_content_height(0) - 8.;
    around + ((height - around) / line).floor().max(1.) * line
}

/// The region's height in a right column `column` high: its content held
/// between 10 % and 60 % of the column, or the dragged fraction; then, when
/// the column overflows, shrunk with the region below it (`flex-shrink`,
/// down to the 10 %). `fixed` is what sits between them and never shrinks
/// (the divider, notices); `below` is the content height of the region
/// below, when known.
pub fn height(
    content: f32,
    column: f32,
    pinned: Option<f32>,
    fixed: f32,
    below: Option<f32>,
) -> f32 {
    if pinned.is_some() {
        // The desktop keeps the memory in view (bb1e431): a pinned region
        // leaves the tabs and some memory below whatever sits under it.
        return stdout_height(content, column, pinned)
            .min(column - fixed - KEEP_BELOW)
            .max(column * 0.08);
    }
    let basis = stdout_height(content, column, None);
    let items = [
        FlexItem {
            basis,
            shrink: 1.,
            min: column * 0.1,
        },
        FlexItem {
            basis: fixed,
            shrink: 0.,
            min: fixed,
        },
        FlexItem {
            basis: below.unwrap_or(0.),
            shrink: 1.,
            min: 0.,
        },
    ];
    flex_shrink(&items, column)[0]
}

pub fn show(
    ui: &mut Ui,
    output: &dyn OutputText,
    size: f32,
    rows: &mut OutputRows,
    rec: &mut SceneRecorder,
) {
    let r = ui.max_rect();
    let p = ui.painter();
    p.rect_filled(r, 0., Theme::CODE_BG);
    dots(
        p,
        pos2(r.left(), r.bottom() - 1.),
        pos2(r.right(), r.bottom() - 1.),
    );
    rec.node(
        || "stdout".into(),
        r,
        NodeStyle::new().fill(Theme::CODE_BG).sides(
            Line::NONE,
            Line::NONE,
            Line::dotted(Theme::INK),
            Line::NONE,
        ),
    );
    if output.is_empty() {
        let text = "Output: nothing printed yet";
        let font = FontSpec::mono(12.);
        css_text(
            p,
            r.min + vec2(12., 0.),
            text,
            font,
            0.,
            r.height() - 1.,
            Theme::INK_SOFT,
            None,
        );
        rec.node(
            || "stdout.title".into(),
            r,
            NodeStyle::new().text(text, font, Theme::INK_SOFT),
        );
        return;
    }
    let title = "OUTPUT";
    let font = FontSpec::new(11., 700);
    let title_box = Rect::from_min_size(r.min, vec2(r.width(), TITLE_H));
    css_text(
        p,
        r.min + vec2(12., 8.),
        title,
        font,
        1.,
        11. * LINE,
        Theme::STDOUT_TITLE,
        None,
    );
    rec.node(
        || "stdout.title".into(),
        title_box,
        NodeStyle::new().text(title, font, Theme::STDOUT_TITLE),
    );
    let pre = Rect::from_min_max(
        pos2(r.left(), title_box.bottom()),
        pos2(r.right(), r.bottom() - 1.),
    );
    let mut body = ui.new_child(
        UiBuilder::new()
            .id_salt("stdout")
            .max_rect(pre)
            .layout(Layout::top_down(Align::Min)),
    );
    body.set_clip_rect(pre.intersect(ui.clip_rect()));
    if output.len() > BIG {
        rows.cover(output, columns(ui.ctx(), size, pre.width()));
        let shown = show_big(&mut body, output, size, rows);
        rec.node(
            || "stdout.text".into(),
            pre,
            NodeStyle::new().text(&shown, FontSpec::mono(size), Theme::INK),
        );
        return;
    }
    let output = &*output.range(0..output.len());
    ScrollArea::both()
        .id_salt("stdout")
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(&mut body, |ui| {
            ui.add_space(8.);
            ui.horizontal(|ui| {
                ui.add_space(12.);
                let text = output.strip_suffix('\n').unwrap_or(output);
                let galley = css_galley(
                    ui.ctx(),
                    text,
                    FontSpec::mono(size),
                    0.,
                    size * LINE,
                    Theme::INK,
                    Some(pre.width() - 24.),
                );
                ui.add(Label::new(galley).selectable(true));
            });
            ui.add_space(8.);
        });
    let mut style = NodeStyle::new();
    if !output.trim().is_empty() {
        style = style.text(output, FontSpec::mono(size), Theme::INK);
    }
    rec.node(|| "stdout.text".into(), pre, style);
}

/// The rows in view of an output too big to lay out whole. Returns them.
fn show_big(ui: &mut Ui, output: &dyn OutputText, size: f32, rows: &OutputRows) -> String {
    let h = f64::from(size * LINE);
    let n = rows.count(output.len());
    let top = ui.max_rect().top();
    let width = ui.max_rect().width();
    let mut shown = String::new();
    ScrollArea::vertical()
        .id_salt("stdout")
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show_viewport(ui, |ui, view| {
            ui.set_width(width);
            ui.set_height((n as f64 * h + 16.) as f32);
            let first = ((f64::from(view.min.y) - 8.) / h).floor().max(0.) as usize;
            let first = first.min(n);
            let last = (first + (f64::from(view.height()) / h).ceil() as usize + 2).min(n);
            shown = rows.rows(output, first, last);
            let galley = css_galley(
                ui.ctx(),
                &shown,
                FontSpec::mono(size),
                0.,
                size * LINE,
                Theme::INK,
                None,
            );
            // From the pane's own corner: a row's place in millions of rows
            // is past what an f32 can hold to the pixel.
            let y = f64::from(top) + 8. + first as f64 * h - f64::from(view.min.y);
            let at = pos2(ui.max_rect().left() + 12., y as f32);
            ui.put(
                Rect::from_min_size(at, galley.size()),
                Label::new(galley).selectable(true),
            );
        });
    shown
}
