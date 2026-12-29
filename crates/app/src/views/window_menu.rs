//! The menus of a window without a system menu bar (Windows and Linux): the
//! same [`MENUS`] the Mac has at the top of the screen, in the top strip.
use crate::{
    keymap::keys_for,
    menu::{checked, enabled, Item, MENUS},
    scene::{FontSpec, Line, NodeStyle},
    state::AppState,
    theme::{css_text, dots, Theme as T},
};
use eframe::egui::*;

const Z: i32 = 40;
const TEXT: FontSpec = FontSpec::mono(12.);
const ROW_H: f32 = 24.;
const RULE_H: f32 = 9.;
const PAD: f32 = 5.;
/// Before a row's title, where its tick goes.
const TICK_W: f32 = 24.;

fn id() -> Id {
    Id::new("window-menu")
}
fn opened(ctx: &Context) -> Option<usize> {
    ctx.data(|d| d.get_temp(id()))
}
pub fn is_open(ctx: &Context) -> bool {
    opened(ctx).is_some()
}
fn set(ctx: &Context, menu: Option<usize>) {
    ctx.data_mut(|d| match menu {
        Some(i) => d.insert_temp(id(), i),
        None => d.remove::<usize>(id()),
    })
}
pub fn close(ctx: &Context) {
    set(ctx, None)
}

/// The names in the strip, in order.
pub fn titles() -> Vec<&'static str> {
    MENUS.iter().map(|(title, _)| *title).collect()
}

/// What a menu lists. The Mac has Quit in the menu named after the app.
fn entries(menu: usize) -> Vec<Option<Item>> {
    const QUIT: Item = Item {
        id: "quit",
        title: "Quit",
        check: false,
    };
    let (title, items) = MENUS[menu];
    let mut entries = items.to_vec();
    if title == "File" {
        entries.extend([None, Some(QUIT)])
    }
    entries
}

fn width(text: &str) -> f32 {
    layout::shell::text_width(text.chars().count(), TEXT.size, 0.)
}

/// Draws the names at `at`, and the open menu under its name.
pub fn show(ui: &mut Ui, s: &mut AppState, at: &[Rect]) {
    let ctx = ui.ctx().clone();
    let mut open = opened(&ctx).filter(|_| ui.is_enabled());
    let was = open;
    for (i, (title, r)) in titles().into_iter().zip(at).enumerate() {
        let hit = ui
            .interact(*r, id().with(title), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if hit.clicked() {
            open = if was == Some(i) { None } else { Some(i) }
        } else if was.is_some() && hit.hovered() {
            // With one open, the pointer goes from menu to menu.
            open = Some(i)
        }
        let (fill, ink) = if open == Some(i) {
            (T::ink(), T::on_ink())
        } else if hit.hovered() {
            (T::button_face(), T::ink())
        } else {
            (T::panel(), T::ink())
        };
        let p = ui.painter();
        p.rect_filled(*r, 0., fill);
        let from = pos2(r.center().x - width(title) / 2., r.center().y - 9.);
        css_text(p, from, title, TEXT, 0., 18., ink, None);
        s.scene.node(
            || format!("menu.{}", title.to_lowercase()),
            *r,
            NodeStyle::new().fill(fill).text(title, TEXT, ink),
        );
    }
    let Some(menu) = open.filter(|i| *i < at.len()) else {
        close(&ctx);
        return;
    };
    let entries = entries(menu);
    let rows = entries.iter().flatten();
    let titles_w = rows.clone().map(|e| width(e.title)).fold(0., f32::max);
    let keys_w = rows.map(|e| width(keys_for(e.id))).fold(0., f32::max);
    let height = |e: &Option<Item>| if e.is_some() { ROW_H } else { RULE_H };
    let size = vec2(
        TICK_W + titles_w + 28. + keys_w + 14.,
        entries.iter().map(height).sum::<f32>() + 2. * PAD,
    );
    let panel = Rect::from_min_size(at[menu].left_bottom() + vec2(0., 2.), size);
    let mut chosen = None;
    Area::new(id().with("list"))
        .order(Order::Foreground)
        .fixed_pos(panel.min)
        .show(&ctx, |ui| {
            ui.interact(panel, id().with("panel"), Sense::click());
            let p = ui.painter().clone();
            p.rect_filled(panel, 0., T::panel());
            p.rect_stroke(panel, 0., Stroke::new(1., T::ink()), StrokeKind::Inside);
            s.scene.node(
                || "menu.list".into(),
                panel,
                NodeStyle::new()
                    .fill(T::panel())
                    .border(Line::solid(1., T::ink()))
                    .z(Z),
            );
            let mut y = panel.top() + PAD;
            for entry in &entries {
                let h = height(entry);
                let row = Rect::from_min_size(pos2(panel.left() + 1., y), vec2(size.x - 2., h));
                y += h;
                let Some(item) = entry else {
                    let mid = row.center().y.floor() + 0.5;
                    dots(&p, pos2(row.left(), mid), pos2(row.right(), mid));
                    continue;
                };
                let on = enabled(item.id, s);
                let hit = ui.interact(row, id().with(item.id), Sense::click());
                let hot = on && hit.hovered();
                let ink = match (on, hot) {
                    (false, _) => T::stdout_title(),
                    (_, true) => T::on_ink(),
                    _ => T::ink(),
                };
                if hot {
                    p.rect_filled(row, 0., T::ink());
                }
                let top = row.center().y - 9.;
                let draw = |x: f32, text: &str| {
                    css_text(&p, pos2(x, top), text, TEXT, 0., 18., ink, None);
                };
                if item.check && checked(item.id, s) {
                    draw(row.left() + 8., "✔")
                }
                draw(row.left() + TICK_W, item.title);
                let keys = keys_for(item.id);
                draw(row.right() - 13. - width(keys), keys);
                let style = NodeStyle::new().text(item.title, TEXT, ink).z(Z);
                s.scene
                    .node(|| format!("menu.item.{}", item.id), row, style);
                if on && hit.clicked() {
                    chosen = Some(item.id)
                }
            }
        });
    // A press anywhere else puts it away.
    let away = ctx.input(|i| {
        let at_pointer = i.pointer.interact_pos();
        i.pointer.any_pressed()
            && at_pointer.is_some_and(|p| !panel.contains(p) && !at.iter().any(|r| r.contains(p)))
    });
    if chosen.is_some() || away {
        open = None
    }
    set(&ctx, open);
    if let Some(id) = chosen {
        s.menu(id)
    }
}
