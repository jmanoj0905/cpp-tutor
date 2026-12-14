use eframe::egui::*;
pub struct Theme;
impl Theme {
    pub const WHITE: Color32 = Color32::WHITE;
    pub const INK: Color32 = Color32::from_gray(17);
    pub const SOFT: Color32 = Color32::from_gray(85);
    pub const QUIET: Color32 = Color32::from_gray(145);
    pub const GREEN: Color32 = Color32::from_rgb(46, 139, 61);
    pub const BLUE: Color32 = Color32::from_rgb(36, 82, 204);
    pub const PALE: Color32 = Color32::from_rgb(219, 230, 255);
    pub const DEEP: Color32 = Color32::from_rgb(19, 39, 107);
    pub const RED: Color32 = Color32::from_rgb(214, 50, 42);
    pub const YELLOW: Color32 = Color32::from_rgb(242, 177, 0);
    pub const LINE: Color32 = Color32::from_rgb(255, 237, 138);
    pub const ERROR: Color32 = Color32::from_rgb(255, 229, 227);
    pub const KEYWORD: Color32 = Color32::from_rgb(115, 66, 211);
    pub const TYPE: Color32 = Color32::from_rgb(0, 118, 148);
    pub const NUMBER: Color32 = Color32::from_rgb(191, 85, 0);
}
const INK: Color32 = Theme::INK;
pub fn dots(p: &Painter, a: Pos2, b: Pos2) {
    let clip = p.clip_rect().expand(1.);
    let (a, b) = if a.x == b.x {
        if a.x < clip.left() || a.x > clip.right() {
            return;
        }
        (
            pos2(a.x, a.y.max(clip.top())),
            pos2(b.x, b.y.min(clip.bottom())),
        )
    } else {
        if a.y < clip.top() || a.y > clip.bottom() {
            return;
        }
        (
            pos2(a.x.max(clip.left()), a.y),
            pos2(b.x.min(clip.right()), b.y),
        )
    };
    if b.x < a.x || b.y < a.y {
        return;
    }
    if a == b {
        return;
    }
    let step = (b - a).normalized() * 2.;
    let mut mesh = Mesh::default();
    let count = ((b - a).length() / 2.) as usize + 1;
    mesh.vertices.reserve(4 * count);
    mesh.indices.reserve(6 * count);
    for i in 0..count {
        mesh.add_colored_rect(
            Rect::from_min_size(a + step * i as f32, Vec2::splat(1.)),
            INK,
        );
    }
    p.add(Shape::mesh(mesh));
}
pub fn dotted(p: &Painter, r: Rect) {
    if !p.clip_rect().intersects(r) {
        return;
    }
    dots(p, r.left_top(), r.right_top());
    dots(p, r.left_bottom(), r.right_bottom());
    dots(p, r.left_top(), r.left_bottom());
    dots(p, r.right_top(), r.right_bottom());
}
/// Paints left-centred monospace text; returns the text's rect.
pub fn text(p: &Painter, at: Pos2, s: &str, size: f32, color: Color32) -> Rect {
    p.text(at, Align2::LEFT_CENTER, s, FontId::monospace(size), color)
}
pub fn button(ui: &mut Ui, r: Rect, label: &str) -> bool {
    button_response(ui, r, label).clicked()
}
/// [`button`], returning the response (for its hover state).
pub fn button_response(ui: &mut Ui, r: Rect, label: &str) -> Response {
    let response = ui
        .interact(r, ui.make_persistent_id(label), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter().rect_filled(r, 0., Theme::PALE);
    }
    dotted(ui.painter(), r);
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::monospace(12.),
        INK,
    );
    response
}
