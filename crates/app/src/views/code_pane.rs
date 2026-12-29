//! The code pane as the site's `CodePanel` draws it: CodeMirror's gutters
//! (exec arrows or the error cross, line numbers, fold markers) stuck to
//! the left edge above the text, which scrolls under them; the
//! just-executed tint, the error tint, the breakpoint bars and, while
//! editing, the active line, the matching-bracket marks, the completion
//! list and the find bar. Folds hide lines in both modes. Geometry is
//! `layout::code`.
use super::editor_pane::{self, Editor};
use crate::{
    edit,
    run::RunState,
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    settings::LineNumbers,
    state::AppState,
    theme::{css_text, dots, dotted, dotted_in, scroll_into_view, Theme as T},
};
use eframe::egui::{text::CCursor, *};
use layout::code::{self as geo, Gutter, Tag};

/// What the gutter and the line decorations show.
struct Marks {
    trace: bool,
    /// The line about to run (ink arrow and bar, "next").
    next: Option<i32>,
    /// The line that just ran (green arrow and tint, "ran").
    just: Option<i32>,
    /// The lines with compile errors, or the line a UB fault stopped on.
    errors: Vec<i32>,
    /// The next line is the one the program broke on.
    broke: bool,
    /// Nothing runs after the next line: the program ends there.
    last: bool,
    /// The editor's cursor line, while editing.
    cursor: Option<i32>,
    relative: bool,
}

impl Marks {
    fn current(&self) -> Option<i32> {
        if self.trace {
            geo::current_line(self.just, self.next)
        } else {
            self.cursor
        }
    }
    fn tag(&self, i: i32) -> Option<Tag> {
        let tag = Tag::of(i, self.just, self.next, self.broke).filter(|_| self.trace)?;
        Some(if self.last { tag.at_the_end() } else { tag })
    }
    /// `.cm-activeLine` (editing) over `.cm-error-line` over
    /// `.cm-just-executed`, as the cascade orders them.
    fn fill(&self, i: i32) -> Option<Color32> {
        if !self.trace && self.cursor == Some(i) {
            Some(T::active_line())
        } else if self.errors.contains(&i) {
            Some(T::error_line())
        } else if self.trace && self.just == Some(i) {
            Some(T::just_executed())
        } else {
            None
        }
    }
}

/// The 1-based line of byte `at` in `src`.
fn line_of(src: &str, at: usize) -> i32 {
    1 + src.as_bytes()[..at.min(src.len())]
        .iter()
        .filter(|&&c| c == b'\n')
        .count() as i32
}

/// The box of the glyph at char `ch` of a galley painted at `at`: its
/// advance wide and `coordsAtPos` high, from its row's top.
fn glyph(g: &Galley, at: Pos2, ch: usize, px: f32) -> Rect {
    let r = g.pos_from_cursor(CCursor::new(ch)).translate(at.to_vec2());
    let next = g
        .pos_from_cursor(CCursor::new(ch + 1))
        .translate(at.to_vec2());
    let w = if (next.top() - r.top()).abs() < 0.5 && next.left() > r.left() {
        next.left() - r.left()
    } else {
        0.6 * px
    };
    Rect::from_min_size(r.min, vec2(w, geo::glyph_h(px)))
}

/// Puts the cursor where the compiler points, out of any fold. Returns the
/// line.
fn reveal(state: &mut AppState, editor: &mut Editor) -> Option<i32> {
    let (line, column) = state.reveal.take()?;
    let src = &state.source;
    let text = src.split('\n').nth(line.checked_sub(1)? as usize)?;
    let start = text.as_ptr() as usize - src.as_ptr() as usize;
    let at = start + column.map_or(0, |c| runner::byte_of_column(text, c));
    editor.model.folds.unfold_at(at);
    editor.model.select(edit::Sel::cursor(at));
    state.focus = state.editable();
    Some(line as i32)
}

pub fn show(ui: &mut Ui, state: &mut AppState, editor: &mut Editor) {
    // Undo does not lead back into another program.
    let replaced = std::mem::take(&mut state.replaced);
    if replaced {
        *editor = Editor::default()
    }
    let go = reveal(state, editor);
    let px = state.settings.font_size.px() + 2.;
    let lh = geo::line_h(px);
    let trace = state.trace();
    let lang = state.lang;
    let index = state.player.index;
    let ub = state
        .run
        .session()
        .and_then(|session| session.error_at(index))
        .and_then(engine::ub::diagnose)
        .is_some();
    let next = state.run.session().map(|s| s.row(index).line);
    let source_id = Id::new("source");
    if !state.overlay() {
        editor_pane::find_key(ui.ctx(), &mut editor.find);
    }
    if trace {
        editor.model.completion = None;
    }
    let cursor = (!trace).then(|| line_of(&state.source, editor.model.sel.head));
    let marks = Marks {
        trace,
        next: next.filter(|_| trace),
        just: index
            .checked_sub(1)
            .and_then(|i| state.run.session().map(|s| s.row(i).line))
            .filter(|_| trace),
        errors: match &state.run {
            RunState::CompileError(e) => e
                .diagnostics
                .iter()
                .filter_map(|d| Some(d.line? as i32))
                .collect(),
            _ if ub => next.into_iter().collect(),
            _ => vec![],
        },
        broke: ub,
        last: state
            .run
            .session()
            .is_some_and(|s| crate::player::ended(s, index)),
        cursor,
        relative: state.settings.line_numbers == LineNumbers::Relative,
    };
    // Once per step, so that the user can look around in between.
    let at = trace.then_some(index);
    let follow = std::mem::replace(&mut editor.followed, at) != at && trace;
    let pane = ui.max_rect();
    state
        .scene
        .node(|| "code".into(), pane, NodeStyle::new().fill(T::panel()));
    let lines = state.source.split('\n').count();
    let g = geo::gutter(px, lines);
    let folds = geo::fold_lines(&state.source);
    // Each line's display row (`None` inside a fold).
    let rows = editor.model.folds.rows(&state.source);
    let row_count = rows.iter().flatten().count().max(1);
    let mut matches = 0;
    let mut refocus = false;
    let mut scroll = ScrollArea::both()
        .id_salt(("code", trace))
        .auto_shrink([false, false]);
    if replaced {
        scroll = scroll.scroll_offset(Vec2::ZERO)
    }
    if follow {
        // With a line around it.
        let line = |i: i32| {
            let row = rows.get(usize::try_from(i).ok()?.checked_sub(1)?)?;
            let top = geo::line_top(0., (*row)? as i32 + 1, px);
            Some((top - lh, top + 2. * lh))
        };
        if let Some(next) = marks.next.and_then(line) {
            // The line that just ran too, where both fit.
            let both = marks.just.and_then(line);
            let both = both.map(|j| (next.0.min(j.0), next.1.max(j.1)));
            let r = both.filter(|r| r.1 - r.0 <= pane.height()).unwrap_or(next);
            if let Some(to) = scroll_into_view(ui, ("code", trace), r) {
                scroll = scroll.vertical_scroll_offset(to.max(0.))
            }
        }
    }
    scroll.show_viewport(ui, |ui, viewport| {
        let o = ui.cursor().min;
        let clip = ui.clip_rect();
        let outer = state.scene.clip(clip);
        let text_x = g.width + geo::LINE_PAD_LEFT;
        let galley = editor.galley(ui, lang, &state.source, px);
        let room = if trace { geo::TAG_ROOM } else { 2. };
        let width = (galley.size().x + text_x + room).max(pane.width());
        let height = (row_count as f32 * lh + 2. * geo::PAD_Y).max(pane.height());
        let row_of = |i: i32| rows.get(i as usize - 1).copied().flatten();
        // Line `i`'s top, on its display row.
        let top = |i: i32| geo::line_top(o.y, row_of(i).unwrap_or(0) as i32 + 1, px);
        // The line box right of the gutter (it scrolls sideways under it).
        let row =
            |i: i32| Rect::from_min_size(pos2(o.x + g.width, top(i)), vec2(width - g.width, lh));
        let first_row = ((viewport.top() - geo::PAD_Y) / lh).floor().max(0.) as usize;
        let last_row = ((viewport.bottom() - geo::PAD_Y) / lh).ceil().max(0.) as usize;
        if let Some(i) = go {
            let edge = Rect::from_min_size(pos2(clip.left(), top(i)), vec2(1., lh));
            ui.scroll_to_rect(edge, Some(Align::Center))
        }
        // The lines drawn: shown, and on a row in view.
        let shown: Vec<i32> = (1..=lines as i32)
            .filter(|&i| row_of(i).is_some_and(|r| r >= first_row && r <= last_row))
            .collect();

        // Under the text: the line tints, then (filled in once the
        // text is laid out) the find matches and bracket marks.
        for &i in &shown {
            if let Some(c) = marks.fill(i) {
                ui.painter().rect_filled(row(i), 0., c);
            }
        }
        let under = ui.painter().add(Shape::Noop);

        // The text: the editor while editing, else the read-only galley.
        let text_at = pos2(o.x + text_x, o.y + geo::PAD_Y);
        let mut focused = false;
        let (galley, galley_at) = if state.editable() {
            let keys = !state.overlay();
            let size = vec2(width - text_x, height - 2. * geo::PAD_Y);
            // Only a list of errors has places to keep.
            let listed =
                matches!(state.run, RunState::CompileError(_)) || state.old_errors.is_some();
            let before = if listed {
                state.source.clone()
            } else {
                String::new()
            };
            let (changed, out) = ui
                .scope(|ui| {
                    let v = ui.visuals_mut();
                    v.selection.bg_fill = T::selection();
                    v.text_cursor.stroke = Stroke::new(1., T::caret());
                    editor.edit(
                        ui,
                        &mut state.source,
                        lang,
                        Rect::from_min_size(text_at, size),
                        px,
                        source_id,
                        keys,
                    )
                })
                .inner;
            if state.focus && keys {
                out.response.request_focus();
                state.focus = false;
            }
            focused = out.response.has_focus();
            let mut changed = changed;
            if focused {
                changed |= editor.completion_list(
                    ui,
                    &mut state.source,
                    &out.galley,
                    out.galley_pos,
                    px,
                    &mut state.scene,
                );
            } else {
                // `closeOnBlur`.
                editor.model.completion = None;
            }
            if changed {
                state.keep_errors(&before);
                state.run = RunState::Idle;
                state.edited()
            }
            (out.galley, out.galley_pos)
        } else {
            ui.allocate_rect(Rect::from_min_size(o, vec2(width, height)), Sense::hover());
            ui.painter().galley(text_at, galley.clone(), T::ink());
            (galley, text_at)
        };
        let src = &state.source;
        let folds_now = &editor.model.folds;
        let mut tints = vec![];
        // The browser's find: every match yellow, the current orange.
        if editor.find.open {
            let display = galley.text();
            let found = edit::find_all(display, &editor.find.query);
            matches = found.len();
            // Byte ranges to char indices in one pass (matches are in
            // order and never overlap).
            let (mut byte, mut chars) = (0, 0);
            let mut to_char = |at: usize| {
                chars += display[byte..at].chars().count();
                byte = at;
                chars
            };
            let spans: Vec<(usize, usize)> = found
                .iter()
                .map(|&(a, b)| (to_char(a), to_char(b)))
                .collect();
            for (k, &(ca, cb)) in spans.iter().enumerate() {
                let r0 = glyph(&galley, galley_at, ca, px);
                let r1 = glyph(&galley, galley_at, cb - 1, px);
                let r = Rect::from_min_max(r0.min, pos2(r1.right(), r0.bottom()));
                let active = k == editor.find.active.min(matches - 1);
                let c = if active {
                    T::find_active()
                } else {
                    T::find_match()
                };
                tints.push(Shape::rect_filled(r, 0., c));
                if active && editor.find.reveal {
                    ui.scroll_to_rect(r, Some(Align::Center));
                    editor.find.reveal = false;
                }
            }
        }
        // `bracketMatching`, while the editor has focus.
        if focused && editor.model.sel.is_empty() {
            if let Some(m) = edit::bracket_marks(src, editor.model.sel.head) {
                let c = if m.matched {
                    T::matching_bracket()
                } else {
                    T::nonmatching_bracket()
                };
                for at in std::iter::once(m.start).chain(m.end) {
                    // A bracket inside a fold has no glyph of its own.
                    let d = folds_now.to_display(src, at);
                    if folds_now.to_source(src, d) != at {
                        continue;
                    }
                    tints.push(Shape::rect_filled(glyph(&galley, galley_at, d, px), 0., c));
                }
            }
        }
        ui.painter().set(under, Shape::Vec(tints));
        // The fold placeholders: a dotted box round the `…`; a click
        // unfolds.
        let mut unfold = None;
        let mut boxes = vec![];
        for (f, t) in folds_now.shown() {
            let d = folds_now.to_display(src, f);
            let gl = glyph(&galley, galley_at, d, px);
            // The glyph sits after the section's leading space.
            let x = gl.right() - 0.6 * px;
            let r = Rect::from_min_max(
                pos2(x - 5., gl.top()),
                pos2(x + 0.6 * px + 5., gl.top() + lh),
            );
            dotted(ui.painter(), r);
            boxes.push((line_of(src, f), r));
            let hit = ui
                .interact(r, ui.id().with(("unfold", f)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if hit.clicked() {
                unfold = Some((f, t));
            }
        }
        for (i, r) in boxes {
            state.scene.node(
                || format!("code.placeholder[{i}]"),
                r,
                NodeStyle::new()
                    .fill(T::panel())
                    .border(Line::dotted(T::ink()))
                    .text("\u{2026}", FontSpec::mono(px), T::ink_soft()),
            );
        }
        if let Some((f, _)) = unfold {
            let d = editor.model.folds.to_display(&state.source, f);
            editor.model.folds.unfold_placeholder(&state.source, d);
        }

        // Over the text: the next line's ink bar, breakpoint bars and the
        // dead line's dimming. Breakpoints show in edit mode too; only a
        // trace can make one dead.
        let dead = if trace {
            state.player.dead_breakpoint_lines()
        } else {
            Vec::new()
        };
        let bar = |i: i32| Rect::from_min_size(row(i).min, vec2(geo::BAR_W, lh));
        for &i in &shown {
            let p = ui.painter();
            if marks.errors.contains(&i) {
                p.rect_filled(bar(i), 0., T::red());
            } else if state.player.breakpoints.contains(&i) {
                if dead.contains(&i) {
                    // `opacity: 0.75` over the white pane.
                    p.rect_filled(row(i), 0., T::panel().gamma_multiply(0.25));
                    p.rect_filled(bar(i), 0., T::ink_soft().gamma_multiply(0.75));
                } else {
                    p.rect_filled(bar(i), 0., T::blue());
                }
            }
            // A breakpoint there still has its dot.
            if matches!(marks.tag(i), Some(Tag::Next | Tag::RanNext | Tag::End)) {
                ui.painter().rect_filled(bar(i), 0., T::ink());
            }
        }
        if state.scene.recording() {
            for (n, text) in state.source.split('\n').enumerate() {
                let i = n as i32 + 1;
                if row_of(i).is_none() {
                    continue;
                }
                let mut style = NodeStyle::new();
                style.fill = marks.fill(i);
                if !text.trim().is_empty() {
                    style = style.text(text, FontSpec::mono(px), T::ink());
                }
                let is_dead = dead.contains(&i);
                if is_dead {
                    style.opacity = 0.75;
                }
                state
                    .scene
                    .node(|| format!("code.line[{i}]"), row(i), style);
                if marks.errors.contains(&i) {
                    state.scene.node(
                        || format!("code.line[{i}].inset"),
                        bar(i),
                        NodeStyle::new().fill(T::red()),
                    );
                } else if is_dead {
                    let mut style = NodeStyle::new().fill(T::ink_soft());
                    style.opacity = 0.75;
                    state
                        .scene
                        .node(|| format!("code.dead[{i}]"), bar(i), style);
                } else if state.player.breakpoints.contains(&i) {
                    state.scene.node(
                        || format!("code.breakpoint[{i}]"),
                        bar(i),
                        NodeStyle::new().fill(T::blue()),
                    );
                }
                if matches!(marks.tag(i), Some(Tag::Next | Tag::RanNext | Tag::End)) {
                    state.scene.node(
                        || format!("code.next[{i}]"),
                        bar(i),
                        NodeStyle::new().fill(T::ink()),
                    );
                }
            }
        }

        // The gutter, stuck to the pane's left edge above the text.
        let left = clip.left();
        let strip = Rect::from_min_max(pos2(left, clip.top()), pos2(left + g.width, clip.bottom()));
        ui.painter()
            .rect_filled(strip.with_max_x(strip.right() - 1.), 0., T::code_bg());
        dots(
            ui.painter(),
            pos2(strip.right() - 1., strip.top()),
            pos2(strip.right() - 1., strip.bottom()),
        );
        state.scene.node(
            || "code.gutters".into(),
            // As tall as the document (CodeMirror's gutters scroll with it).
            Rect::from_min_size(pos2(pane.left(), o.y), vec2(g.width, height)),
            NodeStyle::new().fill(T::code_bg()).sides(
                Line::NONE,
                Line::dotted(T::ink()),
                Line::NONE,
                Line::NONE,
            ),
        );
        let mut toggled = None;
        let mut over = None;
        // The line under the pointer, when it does not fit.
        let mut cut: Option<(String, i32)> = None;
        let mut fold = None;
        for &i in &shown {
            let folded = folds
                .binary_search(&(i as usize))
                .is_ok()
                .then(|| editor.model.folds.is_folded(&state.source, i as usize));
            if gutter_row(ui, state, &marks, &g, folded, left, top(i), i, px) {
                fold = Some(i);
            }
            if state.player.breakpoints.contains(&i) {
                let (x, y, r) = geo::dot(left, top(i), px);
                let at = pos2(x, y);
                if dead.contains(&i) {
                    let line = Stroke::new(1., T::ink_soft());
                    ui.painter().circle_stroke(at, r, line);
                } else {
                    ui.painter().circle_filled(at, r, T::blue());
                }
            }
            // Where the code ends, on the screen.
            let end = row_of(i)
                .and_then(|r| galley.rows.get(r))
                .map_or(text_x, |r| galley_at.x + r.pos.x + r.size.x);
            // The arrow and the tint say it too, and the code comes first.
            let tag = marks.tag(i).filter(|t| t.rect(clip.right(), top(i), px).0 >= end + 6.);
            if let Some(tag) = tag {
                tag_box(ui, state, tag, clip.right(), top(i), px);
            }
            // In trace mode a click anywhere on a line (or its gutter)
            // toggles a breakpoint there, and never moves the cursor.
            if trace {
                let hit = Rect::from_min_max(pos2(left, top(i)), pos2(clip.right(), top(i) + lh));
                let line = ui
                    .interact(hit, ui.id().with(("line", i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if line.clicked() {
                    toggled = Some(i)
                }
                if let Some(at) = line.hover_pos() {
                    if at.x > left + g.width {
                        over = Some(at);
                        let row = state.source.split('\n').nth(i as usize - 1);
                        cut = row.filter(|_| end > clip.right()).map(|r| (r.trim().to_owned(), i));
                    } else {
                        let set = state.player.breakpoints.contains(&i);
                        line.on_hover_text(match (set, dead.contains(&i)) {
                            (true, true) => "The program never comes to this line. Click to remove the breakpoint",
                            (true, false) => "Click to remove the breakpoint",
                            _ => "Click to set a breakpoint: a place to run to",
                        });
                    }
                }
            }
        }
        // A fold marker's click folds (or unfolds), and only that.
        if let Some(i) = fold {
            editor.model.folds.toggle_line(&state.source, i as usize);
        } else if let Some(i) = toggled {
            state.player.toggle_breakpoint(i);
            let set = state.player.breakpoints.contains(&i);
            let now = ui.input(|input| input.time);
            ui.data_mut(|d| d.insert_temp(told_id(), Told { line: i, set, until: now + 2.5 }));
        }
        state.scene.clip(outer);
        let told = ui.data(|d| d.get_temp::<Told>(told_id()));
        let now = ui.input(|input| input.time);
        if let Some(told) = told.filter(|t| trace && now < t.until && row_of(t.line).is_some()) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(told.until - now));
            state.hover.clear();
            let text = if told.set {
                format!("Breakpoint set on line {}. Click again to remove it.", told.line)
            } else {
                format!("Breakpoint removed from line {}.", told.line)
            };
            let y = top(told.line);
            let line = Rect::from_min_size(pos2(left + text_x, y), vec2(1., lh));
            dark_tip(ui.ctx(), &mut state.scene, line, &[text], "code.told");
        } else if !values_tip(ui, state, editor, over, (&galley, galley_at), px) {
            if let Some((text, i)) = cut {
                let line = Rect::from_min_size(pos2(left + text_x, top(i)), vec2(1., lh));
                dark_tip(ui.ctx(), &mut state.scene, line, &[text], "code.whole");
            }
        }
    });
    if editor_pane::find_bar(ui, &mut editor.find, pane, matches, &mut state.scene) {
        refocus = true;
    }
    if refocus && state.editable() {
        ui.memory_mut(|m| m.request_focus(source_id));
    }
}

/// What a click on a line just did.
#[derive(Clone, Copy)]
struct Told {
    line: i32,
    set: bool,
    until: f64,
}
fn told_id() -> Id {
    Id::new("breakpoint-told")
}

/// The values of the code under the pointer, in a tip under it. Whether it
/// has any.
fn values_tip(
    ui: &Ui,
    state: &mut AppState,
    editor: &Editor,
    over: Option<Pos2>,
    (galley, galley_at): (&Galley, Pos2),
    px: f32,
) -> bool {
    let session = state.run.session().cloned();
    let (Some(pos), Some(session)) = (over, session) else {
        state.hover.clear();
        return false;
    };
    // The nearest gap between two characters is on either side of the one
    // under the pointer.
    let near = galley.cursor_from_pos(pos - galley_at).index;
    let under = [near, near.saturating_sub(1)]
        .into_iter()
        .find(|&ch| glyph(galley, galley_at, ch, px).contains(pos));
    let word = under.and_then(|ch| {
        let display = galley.text();
        let (at, _) = display.char_indices().nth(ch)?;
        let folds = &editor.model.folds;
        let source = folds.to_source(&state.source, at);
        let word = crate::hover::word(&state.source, source)?;
        // Not the mark a fold leaves.
        (folds.to_display(&state.source, source) == at).then_some((word, source, ch))
    });
    let Some((word, source, ch)) = word else {
        state.hover.clear();
        return false;
    };
    let before = state.source[word.start..source].chars().count();
    let index = state.player.index;
    let code = (state.lang, state.source.as_str());
    let values = state.hover.values(ui.ctx(), &session, index, code, word);
    if values.is_empty() {
        return false;
    }
    let at = glyph(galley, galley_at, ch - before, px);
    let lines: Vec<String> = values
        .iter()
        .map(|(name, value)| format!("{name} = {value}"))
        .collect();
    dark_tip(ui.ctx(), &mut state.scene, at, &lines, "code.value");
    true
}

/// `lines` in white on ink under `at`, or over it at the window's end. Their
/// ids start with `id`.
fn dark_tip(ctx: &Context, rec: &mut SceneRecorder, at: Rect, lines: &[String], id: &str) {
    let screen = ctx.content_rect();
    let tall = lines.len() as f32 * 18. + 12.;
    let (corner, pivot) = if at.bottom() + 4. + tall > screen.bottom() {
        (at.left_top() - vec2(0., 4.), Align2::LEFT_BOTTOM)
    } else {
        (at.left_bottom() + vec2(0., 4.), Align2::LEFT_TOP)
    };
    Area::new(Id::new("code-values"))
        .order(Order::Tooltip)
        .interactable(false)
        .fixed_pos(corner)
        .pivot(pivot)
        .constrain_to(screen)
        .show(ctx, |ui| {
            let frame = Frame::new()
                .fill(T::ink())
                .inner_margin(Margin::symmetric(8, 5));
            frame.show(ui, |ui| {
                ui.set_max_width(520.);
                ui.spacing_mut().item_spacing.y = 2.;
                for (k, text) in lines.iter().enumerate() {
                    let font = FontSpec::mono(12.);
                    let line = RichText::new(text).font(font.id()).color(T::on_ink());
                    let shown = ui.add(Label::new(line).selectable(false));
                    // Its first frame only takes its measure, out of sight.
                    if ui.is_sizing_pass() {
                        continue;
                    }
                    rec.node(
                        || format!("{id}[{k}]"),
                        shown.rect,
                        NodeStyle::new()
                            .fill(T::ink())
                            .text(text, font, T::on_ink()),
                    );
                }
            })
        });
}

/// "ran" and "next" at the right end of their lines, over the text, which
/// can scroll clear of them.
fn tag_box(ui: &Ui, state: &mut AppState, tag: Tag, right: f32, top: f32, px: f32) {
    let (x, y, w, h) = tag.rect(right, top, px);
    let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
    let (fill, color) = match tag {
        Tag::Ran => (T::panel(), T::green()),
        Tag::Next | Tag::RanNext | Tag::End => (T::ink(), T::on_ink()),
        Tag::Error => (T::red(), T::on_ink()),
    };
    let font = FontSpec::new(geo::TAG_PX, 700);
    let p = ui.painter();
    p.rect_filled(r, 0., fill);
    let mut style = NodeStyle::new().fill(fill).text(tag.text(), font, color);
    if tag == Tag::Ran {
        dotted_in(p, r, T::green());
        style = style.border(Line::dotted(T::green()));
    }
    css_text(p, pos2(x + 5., y), tag.text(), font, 0., h, color, None);
    state
        .scene
        .node(|| format!("code.tag[{}]", tag.text()), r, style);
}

/// One line's gutter cells: the exec marker, the number and the fold
/// marker (`folded` is `None` on a line with nothing to fold). Returns
/// whether the fold marker was clicked.
#[allow(clippy::too_many_arguments)]
fn gutter_row(
    ui: &Ui,
    state: &mut AppState,
    marks: &Marks,
    g: &Gutter,
    folded: Option<bool>,
    left: f32,
    top: f32,
    i: i32,
    px: f32,
) -> bool {
    let lh = geo::line_h(px);
    let p = ui.painter();
    if !marks.trace && marks.cursor == Some(i) {
        // `.cm-activeLineGutter` on every gutter cell of the cursor line.
        p.rect_filled(
            Rect::from_min_size(pos2(left, top), vec2(g.width - 1., lh)),
            0.,
            T::active_line(),
        );
    }
    // The exec gutter: the error cross wins, then the ink next-line arrow,
    // then the green just-executed one.
    if marks.errors.contains(&i) {
        let font = FontSpec::new(px, 700);
        let r = Rect::from_min_size(pos2(left, top), vec2(0.6 * px, 18.));
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            geo::CROSS,
            font.id(),
            T::red(),
        );
        state.scene.node(
            || "code.marker.error".into(),
            r,
            NodeStyle::new().text(geo::CROSS, font, T::red()),
        );
    } else if marks.trace && (marks.next == Some(i) || marks.just == Some(i)) {
        let (id, color) = if marks.next == Some(i) {
            ("code.marker.next", T::ink())
        } else {
            ("code.marker.prev", T::green())
        };
        let font = FontSpec::new(geo::ARROW_PX, 700);
        let (x, y, w, h) = geo::arrow_box(left, top, px);
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            geo::ARROW,
            font.id(),
            color,
        );
        state.scene.node(
            || id.into(),
            r,
            NodeStyle::new().text(geo::ARROW, font, color),
        );
    }
    let (label, current) = geo::line_label(i, marks.current(), marks.relative);
    let (font, color) = if current {
        (FontSpec::new(px, 700), T::ink())
    } else {
        (FontSpec::mono(px), T::gutter())
    };
    let cell = Rect::from_min_size(pos2(left + g.exec, top), vec2(g.numbers, lh));
    // Right-aligned inside the padding 0 4px 0 6px.
    let w = label.chars().count() as f32 * 0.6 * px;
    css_text(
        p,
        pos2(cell.right() - 4. - w, top),
        &label,
        font,
        0.,
        lh,
        color,
        None,
    );
    if state.scene.recording() {
        let mut style = NodeStyle::new().text(&label, font, color);
        if !marks.trace && marks.cursor == Some(i) {
            style.fill = Some(T::active_line())
        }
        state
            .scene
            .node(|| format!("code.gutter[{i}]"), cell, style);
    }
    let Some(folded) = folded else {
        return false;
    };
    let font = FontSpec::mono(px);
    let r = Rect::from_min_size(pos2(cell.right(), top), vec2(g.fold, lh));
    // `foldGutter`'s markers: "⌄" (title "Fold line"), "›" when folded.
    let (mark, title) = if folded {
        (geo::UNFOLD, "Unfold line")
    } else {
        (geo::FOLD, "Fold line")
    };
    css_text(
        p,
        pos2(r.left() + 1., top),
        mark,
        font,
        0.,
        lh,
        T::ink_soft(),
        None,
    );
    state.scene.node(
        || format!("code.fold[{i}]"),
        r,
        NodeStyle::new().text(mark, font, T::ink_soft()),
    );
    ui.interact(r, ui.id().with(("fold", i)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(title)
        .clicked()
}
