//! The program's output, at the right column's top: one line until something
//! prints, then sized to all the run prints, between 10 % and 30 % of the
//! column (or pinned by a drag of the divider under it), with a grey title, the output in a
//! scrolling 12px `pre`, and a dotted bottom border.
use crate::{
    output_rows::{OutputRows, OutputText, BIG},
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_galley, css_text, dots, Theme},
};
use eframe::egui::*;
use layout::shell::{stdout_content_height, stdout_height, LINE, STDOUT_EMPTY_H};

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
        Theme::ink(),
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
    text_height(n, size)
}
/// The region's height for `n` lines. The site's text is 12px; a bigger font
/// setting grows the lines.
fn text_height(n: usize, size: f32) -> f32 {
    stdout_content_height(n) + n as f32 * (size - 12.) * LINE
}

/// The region's height: one line while the step's `output` is empty,
/// whatever size it was dragged to, else [`height`] for `all` that the run
/// prints, so that stepping does not move what is under it.
#[allow(clippy::too_many_arguments)]
pub fn region_height(
    ctx: &Context,
    output: &dyn OutputText,
    all: &dyn OutputText,
    size: f32,
    right: Vec2,
    pinned: Option<f32>,
    fixed: f32,
) -> f32 {
    if output.is_empty() {
        return STDOUT_EMPTY_H;
    }
    let content = if all.len() > BIG {
        f32::INFINITY
    } else {
        let n = lines(ctx, &all.range(0..all.len()), size, right.x);
        text_height(n, size)
    };
    let h = height(content, right.y, pinned, fixed);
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
/// between 10 % and 30 % of the column, or the dragged fraction. Either
/// leaves the tabs and some memory below `fixed`, which is what sits under
/// the region and never shrinks (the divider, notices).
pub fn height(content: f32, column: f32, pinned: Option<f32>, fixed: f32) -> f32 {
    stdout_height(content, column, pinned)
        .min(column - fixed - KEEP_BELOW)
        .max(column * 0.08)
}

/// Where to scroll the output this frame, if anywhere: to its end when it or
/// the pane changed while the end was in view, and never past the end.
fn follow(ui: &Ui, len: usize, content: f32, view: f32) -> Option<f32> {
    let id = Id::new("stdout-end");
    let end = (content - view).max(0.);
    let last = ui.data(|d| d.get_temp::<(usize, f32, f32, f32)>(id));
    let Some((was, tall, old_end, offset)) = last else {
        return Some(end);
    };
    let moved = (was, tall) != (len, view) || old_end != end;
    (moved && (offset >= old_end - 1. || offset > end)).then_some(end)
}
fn followed(ui: &Ui, len: usize, content: f32, view: f32, offset: f32) {
    let end = (content - view).max(0.);
    ui.data_mut(|d| d.insert_temp(Id::new("stdout-end"), (len, view, end, offset)));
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
    p.rect_filled(r, 0., Theme::code_bg());
    dots(
        p,
        pos2(r.left(), r.bottom() - 1.),
        pos2(r.right(), r.bottom() - 1.),
    );
    rec.node(
        || "stdout".into(),
        r,
        NodeStyle::new().fill(Theme::code_bg()).sides(
            Line::NONE,
            Line::NONE,
            Line::dotted(Theme::ink()),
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
            Theme::ink_soft(),
            None,
        );
        rec.node(
            || "stdout.title".into(),
            r,
            NodeStyle::new().text(text, font, Theme::ink_soft()),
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
        Theme::stdout_title(),
        None,
    );
    rec.node(
        || "stdout.title".into(),
        title_box,
        NodeStyle::new().text(title, font, Theme::stdout_title()),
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
            NodeStyle::new().text(&shown, FontSpec::mono(size), Theme::ink()),
        );
        return;
    }
    let output = &*output.range(0..output.len());
    let text = output.strip_suffix('\n').unwrap_or(output);
    let galley = css_galley(
        ui.ctx(),
        text,
        FontSpec::mono(size),
        0.,
        size * LINE,
        Theme::ink(),
        Some(pre.width() - 24.),
    );
    let tall = galley.size().y + 16.;
    let mut area = ScrollArea::both()
        .id_salt("stdout")
        .auto_shrink([false, false]);
    if let Some(to) = follow(ui, output.len(), tall, pre.height()) {
        area = area.vertical_scroll_offset(to)
    }
    let shown = area.show(&mut body, |ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        ui.add_space(8.);
        ui.horizontal(|ui| {
            ui.add_space(12.);
            ui.add(Label::new(galley).selectable(true));
        });
        ui.add_space(8.);
    });
    followed(ui, output.len(), tall, pre.height(), shown.state.offset.y);
    let mut style = NodeStyle::new();
    if !output.trim().is_empty() {
        style = style.text(output, FontSpec::mono(size), Theme::ink());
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
    let (tall, view_h) = ((n as f64 * h + 16.) as f32, ui.max_rect().height());
    let mut area = ScrollArea::vertical()
        .id_salt("stdout")
        .auto_shrink([false, false]);
    if let Some(to) = follow(ui, output.len(), tall, view_h) {
        area = area.vertical_scroll_offset(to)
    }
    let out = area.show_viewport(ui, |ui, view| {
        ui.set_width(width);
        ui.set_height(tall);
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
            Theme::ink(),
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
    followed(ui, output.len(), tall, view_h, out.state.offset.y);
    shown
}
