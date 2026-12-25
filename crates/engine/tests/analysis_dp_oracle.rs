//! Cross-check the fast paths on real recordings, including the stress extras.
//! These full-decode oracles are compiled only in this test binary.
#![cfg(test)]
use engine::{analysis::dp::*, Session};
use runner::{record_compat, Lang};
use std::path::Path;
#[path = "../src/analysis/dp/writes_oracle.rs"]
mod arrays;
#[path = "../src/analysis/dp/keyed_writes_oracle.rs"]
mod keyed;
fn corpus(dir: &Path, fixtures: bool, check: &mut impl FnMut(&str, &Session)) -> usize {
    let mut n = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            n += corpus(&path, fixtures, check);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some(if fixtures { "json" } else { "cpp" })
        {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let source = if fixtures {
            let j = jsonv::parse(&text).unwrap();
            if j.get("status").and_then(jsonv::Json::as_str) == Some("compile_error") {
                continue;
            }
            j.get("code")
                .and_then(jsonv::Json::as_str)
                .map(str::to_owned)
                .or_else(|| std::fs::read_to_string(path.with_extension("cpp")).ok())
                .unwrap()
        } else {
            text
        };
        let rec = record_compat(&source, Lang::Cpp, "").unwrap();
        if rec.compile_error.is_some() {
            assert_eq!(path.file_stem().unwrap(), "compile-error-trace");
            continue;
        }
        check(path.to_str().unwrap(), &Session::open(&rec).unwrap());
        n += 1;
    }
    n
}
fn verify(keyed_scan: bool) {
    if std::env::var_os("CPP_TUTOR_DOCKER").is_none() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut check = |file: &str, s: &Session| {
        let lines = s.source().lines().map(str::to_owned).collect::<Vec<_>>();
        let stmts = reassemble_statements(&lines);
        if keyed_scan {
            assert_eq!(
                collect_keyed_writes(s, &lines, &stmts),
                keyed::collect_keyed_writes(s, &lines, &stmts),
                "{file}"
            );
        } else {
            assert_eq!(
                collect_writes(s, &lines, &stmts),
                arrays::collect_writes(s, &lines, &stmts),
                "{file}"
            );
        }
    };
    let own = record_compat(include_str!("oracle/scopes.cpp"), Lang::Cpp, "").unwrap();
    check("scopes.cpp", &Session::open(&own).unwrap());
    let n = corpus(&root.join("tests/fixtures"), true, &mut check)
        + corpus(&root.join("tests/equivalence"), false, &mut check);
    assert!(n >= 76, "only {n} runnable cases");
}
#[test]
#[ignore = "Docker corpus"]
fn delta_writes_equal_oracle_all_fixtures() {
    verify(false)
}
#[test]
#[ignore = "Docker corpus"]
fn delta_keyed_writes_equal_oracle_all_fixtures() {
    verify(true)
}
#[test]
#[ignore = "Docker corpus"]
fn realloc_keeps_table_identity() {
    if std::env::var_os("CPP_TUTOR_DOCKER").is_none() {
        return;
    }
    let rec = record_compat(
        include_str!("../../../tests/equivalence/dp_realloc.cpp"),
        Lang::Cpp,
        "",
    )
    .unwrap();
    let s = Session::open(&rec).unwrap();
    let tables: Vec<_> = s.dp().tables.values().filter(|t| t.name == "dp").collect();
    assert_eq!(tables.len(), 1);
    for i in 1..=8 {
        assert!(
            tables[0].writes.iter().any(|w| w.coord == [i]),
            "missing {i}"
        );
    }
}

#[test]
#[ignore = "Docker recording"]
fn rehash_does_not_emit_phantom_writes() {
    if std::env::var_os("CPP_TUTOR_DOCKER").is_none() {
        return;
    }
    let src = r#"#include <unordered_map>
int main() {
    std::unordered_map<int, int> dp;
    dp[2] = 11;
    dp[9] = 22;
    dp.rehash(101);
    dp[2] = 33;
    return 0;
}
"#;
    let rec = record_compat(src, Lang::Cpp, "").unwrap();
    let s = Session::open(&rec).unwrap();
    let lines = src.lines().map(str::to_owned).collect::<Vec<_>>();
    let stmts = reassemble_statements(&lines);
    let tracks = collect_keyed_writes(&s, &lines, &stmts);
    assert_eq!(tracks, keyed::collect_keyed_writes(&s, &lines, &stmts));
    let dp = tracks.values().find(|t| t.base.name == "dp").unwrap();
    let writes: Vec<_> = dp
        .base
        .writes
        .iter()
        .map(|w| dp.key_order[w.coord[0] as usize].as_str())
        .collect();
    assert_eq!(writes, ["2", "9", "2"]);
}
