use crate::model::{Addr, Cell, Kind, VisualMemory};

#[derive(Debug, Clone)]
pub struct GCell {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub value: String,
    pub container_kind: Option<String>,
    pub target: Option<String>,
    pub children: Vec<GCell>,
    pub ty: Option<String>,
    pub element_type: Option<String>,
    pub address: Option<String>,
    pub placeholders: bool,
}
pub(super) fn addr(m: &VisualMemory, a: Addr) -> String {
    match a {
        Addr::Num(n) => format!("0x{n:X}"),
        Addr::Text(s) => m.cells.get(s).to_owned(),
    }
}
pub(super) fn convert(m: &VisualMemory, c: &Cell) -> GCell {
    GCell {
        id: m.cells.get(c.id).into(),
        name: m.cells.get(c.name).into(),
        kind: c.kind,
        value: m.cells.get(c.display_value).into(),
        container_kind: c.container_kind.map(|s| m.cells.get(s).into()),
        target: c.target_address.map(|a| addr(m, a)),
        children: c
            .children
            .map(|r| m.cells.cells(r).iter().map(|c| convert(m, c)).collect())
            .unwrap_or_default(),
        element_type: c.element_type.map(|s| m.cells.get(s).into()),
        ty: c.ty.map(|s| m.cells.get(s).into()),
        address: c.address.map(|a| addr(m, a)),
        placeholders: c.placeholders.unwrap_or(false),
    }
}
pub fn roots(m: &VisualMemory) -> Vec<GCell> {
    let mut out = Vec::new();
    for i in m.globals.indices() {
        out.push(convert(m, m.cells.cell(i as u32)))
    }
    for f in &m.frames {
        for i in f.cells.indices() {
            out.push(convert(m, m.cells.cell(i as u32)))
        }
    }

    out
}
pub fn all_cells(m: &VisualMemory) -> Vec<GCell> {
    fn walk(c: &GCell, o: &mut Vec<GCell>) {
        o.push(c.clone());
        for x in &c.children {
            walk(x, o)
        }
    }
    let mut out = Vec::new();
    for c in roots(m) {
        walk(&c, &mut out)
    }
    out
}
