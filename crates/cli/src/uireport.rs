//! `cpp-tutor ui-diff --report`: a self-contained review page (inline CSS and
//! JS, no network) with the web and desktop screenshots side by side, an onion
//! skin, a pixel heat map and the classified diffs of every case.
use crate::uidiff::{Diff, DiffKind};
use image::{Rgba, RgbaImage};
use layout::scene::Node;
use std::collections::BTreeMap;
use std::io;
use std::path::{Component, Path, PathBuf};

/// Everything the page shows about one case.
pub struct CaseReport {
    pub case: String,
    pub web_png: PathBuf,
    pub desktop_png: PathBuf,
    pub heat_png: PathBuf,
    /// The allowlist reason when the diff is classified, `None` when not.
    pub diffs: Vec<(Diff, Option<String>)>,
    pub nodes_web: Vec<Node>,
    pub nodes_desktop: Vec<Node>,
}

/// Run-wide findings shown at the top of the page.
#[derive(Default)]
pub struct Summary {
    pub stale: Vec<String>,
    pub too_broad: Vec<String>,
    pub one_sided: Vec<String>,
    /// Image pixels per point per case; 2 when absent.
    pub scales: BTreeMap<String, f32>,
}

/// Per-pixel difference over the intersection of the two images: red with
/// alpha equal to the largest channel delta; unchanged pixels are transparent.
pub fn heatmap(web: &RgbaImage, desktop: &RgbaImage) -> RgbaImage {
    let (w, h) = (
        web.width().min(desktop.width()),
        web.height().min(desktop.height()),
    );
    let mut out = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (web.get_pixel(x, y).0, desktop.get_pixel(x, y).0);
            let delta = (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
            if delta > 0 {
                out.put_pixel(x, y, Rgba([255, 0, 0, delta]));
            }
        }
    }
    out
}

/// Write each case's heat map to its `heat_png`. A case with a missing or
/// unreadable screenshot is skipped: the page shows a placeholder instead.
pub fn make_heat_maps(cases: &[CaseReport]) {
    for c in cases {
        let (Ok(w), Ok(d)) = (image::open(&c.web_png), image::open(&c.desktop_png)) else {
            continue;
        };
        if let Some(dir) = c.heat_png.parent() {
            if std::fs::create_dir_all(dir).is_err() {
                continue;
            }
        }
        let _ = heatmap(&w.to_rgba8(), &d.to_rgba8()).save(&c.heat_png);
    }
}

pub fn write_report(out: &Path, cases: &[CaseReport]) -> io::Result<()> {
    write_report_with(out, cases, &Summary::default())
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn abs(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

/// `target` as a path relative to the directory `base`, with `/` separators.
fn relative(base: &Path, target: &Path) -> String {
    let (base, target) = (abs(base), abs(target));
    let norm = |p: &Path| -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for c in p.components() {
            match c {
                Component::ParentDir => {
                    v.pop();
                }
                Component::CurDir | Component::RootDir => {}
                c => v.push(c.as_os_str().to_string_lossy().into_owned()),
            }
        }
        v
    };
    let (b, t) = (norm(&base), norm(&target));
    let common = b.iter().zip(&t).take_while(|(x, y)| x == y).count();
    let mut parts: Vec<String> = vec!["..".into(); b.len() - common];
    parts.extend(t[common..].iter().cloned());
    parts.join("/").replace(' ', "%20")
}

fn fmt_pct(v: f64) -> String {
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn kind_name(k: DiffKind) -> &'static str {
    match k {
        DiffKind::Missing => "missing",
        DiffKind::Extra => "extra",
        DiffKind::Geometry => "geometry",
        DiffKind::Paint => "paint",
        DiffKind::Type => "type",
        DiffKind::Text => "text",
        DiffKind::Stacking => "stacking",
    }
}

/// JSON safe to embed in a `<script>` element.
fn script_json(v: &serde_json::Value) -> String {
    v.to_string()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}

fn rects(nodes: &[Node]) -> serde_json::Value {
    nodes
        .iter()
        .map(|n| (n.id.clone(), serde_json::json!(n.rect)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

fn shot(label: &str, path: &Path, base: &Path, side: &str) -> String {
    if path.is_file() {
        format!(
            "<div class=\"shot\" data-side=\"{side}\"><img src=\"{}\" alt=\"{label}\"><div class=\"box\"></div></div>",
            esc(&relative(base, path))
        )
    } else {
        format!("<div class=\"shot missing\">no {label} screenshot</div>")
    }
}

fn list(title: &str, items: &[String]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let li: String = items
        .iter()
        .map(|i| format!("<li>{}</li>", esc(i)))
        .collect();
    format!(
        "<div class=\"note\"><b>{}</b><ul>{li}</ul></div>",
        esc(title)
    )
}

pub fn write_report_with(out: &Path, cases: &[CaseReport], summary: &Summary) -> io::Result<()> {
    let base = out.parent().map(Path::to_path_buf).unwrap_or_default();
    let base = if base.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        base
    };
    let unclassified: usize = cases
        .iter()
        .map(|c| c.diffs.iter().filter(|(_, r)| r.is_none()).count())
        .sum();
    let classified: usize = cases
        .iter()
        .map(|c| c.diffs.iter().filter(|(_, r)| r.is_some()).count())
        .sum();
    let mut body = String::new();
    body.push_str(&format!(
        "<header><h1>ui-diff review</h1><p>{} cases, <span class=\"bad\">{unclassified} unclassified</span>, {classified} classified, {} stale, {} too broad. Left/Right arrows move between cases.</p>",
        cases.len(),
        summary.stale.len(),
        summary.too_broad.len()
    ));
    body.push_str(&list("Stale allowlist entries", &summary.stale));
    body.push_str(&list(
        "Allowlist entries matching too many nodes",
        &summary.too_broad,
    ));
    body.push_str(&list("Cases present on one side only", &summary.one_sided));
    body.push_str("</header>");
    let mut data = serde_json::Map::new();
    for c in cases {
        let scale = summary.scales.get(&c.case).copied().unwrap_or(2.0);
        data.insert(
            c.case.clone(),
            serde_json::json!({"scale": scale, "web": rects(&c.nodes_web), "desktop": rects(&c.nodes_desktop)}),
        );
        let has_both = c.web_png.is_file() && c.desktop_png.is_file();
        let heat = has_both && c.heat_png.is_file();
        let mut s = format!(
            "<section class=\"case\" data-case=\"{}\"><h2>{} <small>{} unclassified, {} classified</small></h2>",
            esc(&c.case),
            esc(&c.case),
            c.diffs.iter().filter(|(_, r)| r.is_none()).count(),
            c.diffs.iter().filter(|(_, r)| r.is_some()).count()
        );
        s.push_str("<div class=\"panes\"><figure><figcaption>reference</figcaption>");
        s.push_str(&shot("reference", &c.web_png, &base, "web"));
        s.push_str("</figure><figure><figcaption>desktop</figcaption>");
        s.push_str(&shot("desktop", &c.desktop_png, &base, "desktop"));
        s.push_str("</figure>");
        if has_both {
            // Overlaid images are sized against the web image's natural size so
            // screenshots of different sizes line up at the top-left corner.
            let pct = |p: &Path| match (
                image::image_dimensions(p),
                image::image_dimensions(&c.web_png),
            ) {
                (Ok((w, _)), Ok((ww, _))) if ww > 0 => {
                    format!("width:{}%", fmt_pct(w as f64 / ww as f64 * 100.0))
                }
                _ => "width:100%".to_string(),
            };
            s.push_str(&format!(
                "<figure><figcaption>overlay</figcaption><div class=\"shot overlay\"><img src=\"{}\" alt=\"reference\"><img class=\"top\" src=\"{}\" alt=\"desktop\" style=\"{};opacity:0.5\">",
                esc(&relative(&base, &c.web_png)),
                esc(&relative(&base, &c.desktop_png)),
                pct(&c.desktop_png)
            ));
            if heat {
                s.push_str(&format!(
                    "<img class=\"heat\" src=\"{}\" alt=\"heat map\" style=\"{}\" hidden>",
                    esc(&relative(&base, &c.heat_png)),
                    pct(&c.heat_png)
                ));
            }
            s.push_str("</div><div class=\"tools\"><label>onion skin <input type=\"range\" class=\"onion\" min=\"0\" max=\"100\" value=\"50\"></label>");
            if heat {
                s.push_str("<label><input type=\"checkbox\" class=\"heatbox\"> heat map</label>");
            }
            s.push_str("</div></figure>");
        }
        s.push_str("</div><ul class=\"diffs\">");
        if c.diffs.is_empty() {
            s.push_str("<li class=\"none\">no differences</li>");
        }
        for (d, reason) in &c.diffs {
            let (cls, why) = match reason {
                None => ("unclassified", String::new()),
                Some(r) => ("classified", format!(" <em>allowed: {}</em>", esc(r))),
            };
            s.push_str(&format!(
                "<li class=\"diff {cls}\" data-id=\"{}\"><b>{}</b> <span class=\"kind\">{}</span><br><span class=\"w\">reference {}</span> <span class=\"d\">desktop {}</span>{why}</li>",
                esc(&d.id),
                esc(&d.id),
                kind_name(d.kind),
                esc(&d.web),
                esc(&d.desktop),
            ));
        }
        s.push_str("</ul></section>");
        body.push_str(&s);
    }
    let html = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>ui-diff review</title><style>{CSS}</style></head><body>{body}<script id=\"data\" type=\"application/json\">{}</script><script>{JS}</script></body></html>",
        script_json(&serde_json::Value::Object(data))
    );
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(out, html)
}

const CSS: &str = r#"
:root{--bg:#fff;--ink:#111;--soft:#555;--red:#d6322a;--blue:#2452cc;--yellow:#f2b100;--mono:"JetBrains Mono",ui-monospace,monospace}
*{box-sizing:border-box}
body{margin:0;padding:16px;background:var(--bg);color:var(--ink);font:12px/1.5 var(--mono)}
h1,h2{font-size:14px;margin:0 0 8px}small{color:var(--soft);font-weight:400}
header,.case{border:1px dotted #000;padding:12px;margin-bottom:16px;background:#fff}
.case.current{border-left:6px solid var(--yellow)}
.bad{color:var(--red);font-weight:700}
.note{border:1px dotted #000;padding:6px 10px;margin-top:8px}.note ul{margin:4px 0 0;padding-left:18px}
.panes{display:grid;grid-template-columns:repeat(auto-fit,minmax(280px,1fr));gap:12px;align-items:start}
figure{margin:0}figcaption{color:var(--soft);margin-bottom:4px}
.shot{position:relative;border:1px dotted #000;background:#fff;line-height:0}
.shot img{width:100%;height:auto;display:block}
.shot.overlay img.top,.shot.overlay img.heat{position:absolute;left:0;top:0}
.shot.missing{padding:24px;text-align:center;color:var(--soft);line-height:1.5;background:repeating-linear-gradient(45deg,#fff,#fff 6px,#f2f2f2 6px,#f2f2f2 12px)}
.box{position:absolute;display:none;border:2px solid var(--blue);background:rgba(36,82,204,.12);pointer-events:none}
.tools{margin-top:6px;display:flex;gap:12px;align-items:center;flex-wrap:wrap}
.diffs{list-style:none;margin:12px 0 0;padding:0}
.diff{border:1px dotted #000;padding:4px 8px;margin-bottom:4px;cursor:default;overflow-wrap:anywhere}
.diff.unclassified{border-color:var(--red);color:var(--red)}
.diff.classified{color:var(--soft)}
.diff:hover{outline:1px solid var(--blue)}
.kind{border:1px dotted currentColor;padding:0 4px}
.none{color:var(--soft)}
"#;

const JS: &str = r#"
(function(){
var data=JSON.parse(document.getElementById('data').textContent);
var secs=[].slice.call(document.querySelectorAll('.case'));
function box(sec,side,rect,scale){
  var shot=sec.querySelector('.shot[data-side="'+side+'"]');
  if(!shot)return;
  var b=shot.querySelector('.box'),img=shot.querySelector('img');
  if(!rect||!img||!img.naturalWidth){b.style.display='none';return}
  var k=scale*img.clientWidth/img.naturalWidth;
  b.style.display='block';
  b.style.left=rect[0]*k+'px';b.style.top=rect[1]*k+'px';
  b.style.width=rect[2]*k+'px';b.style.height=rect[3]*k+'px';
}
function show(sec,id){
  var d=data[sec.dataset.case];if(!d)return;
  box(sec,'web',id&&d.web[id],d.scale);
  box(sec,'desktop',id&&d.desktop[id],d.scale);
}
secs.forEach(function(sec){
  [].forEach.call(sec.querySelectorAll('.diff'),function(li){
    li.addEventListener('mouseenter',function(){show(sec,li.dataset.id)});
    li.addEventListener('mouseleave',function(){show(sec,null)});
  });
  var on=sec.querySelector('.onion'),top=sec.querySelector('img.top');
  if(on&&top)on.addEventListener('input',function(){top.style.opacity=on.value/100});
  var hb=sec.querySelector('.heatbox'),heat=sec.querySelector('img.heat');
  if(hb&&heat)hb.addEventListener('change',function(){heat.hidden=!hb.checked});
});
var cur=-1;
function go(i){
  if(!secs.length)return;
  cur=Math.max(0,Math.min(secs.length-1,i));
  secs.forEach(function(s,j){s.classList.toggle('current',j===cur)});
  secs[cur].scrollIntoView({block:'start'});
}
document.addEventListener('keydown',function(e){
  var t=e.target&&e.target.tagName;
  if(t==='INPUT'||t==='TEXTAREA')return;
  if(e.key==='ArrowRight'){e.preventDefault();go(cur+1)}
  else if(e.key==='ArrowLeft'){e.preventDefault();go(cur<0?0:cur-1)}
});
})();
"#;
