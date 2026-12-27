//! Exercise the desktop session against the original app's call history.
//! This supplements the strict, per-step comparison. It never changes a verdict.
use cpp_tutor_cli::gate::{cache_dir, discover};
use engine::Session;
use serde_json::Value;
use std::{fs, path::Path};

/// Functions that change their parameters. Their calls are labelled with what
/// was passed.
const CHANGED: &[(&str, &str)] = &[("dp__longest-palindrome-expand", "checkThisSubstring")];

#[test]
#[ignore = "requires CPP_TUTOR_GATE=1 and exported web recordings"]
fn compare_user_calls_and_output_to_web() {
    assert_eq!(std::env::var("CPP_TUTOR_GATE").as_deref(), Ok("1"));
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut compared = 0;
    for case in discover(&repo).unwrap() {
        if case.compile_error.is_some() {
            continue;
        }
        let key = case.key();
        let read = |dir: &str| -> Value {
            let path = cache_dir().unwrap().join(dir).join(format!("{key}.json"));
            serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
        };
        let reference = read("goldens");
        let steps = reference["steps"].as_array().unwrap();
        let rec = runner::record_compat(&case.source, runner::Lang::Cpp, &case.stdin).unwrap();
        if rec.compile_error.is_some() {
            assert_eq!(key, "dp__compile-error-trace");
            continue;
        }
        let s = Session::open(&rec).unwrap();
        let reference_output = steps.iter().map(|p| p["stdout"].as_str().unwrap());
        let mut web = reference_output.collect::<Vec<_>>();
        let mut desktop = (0..s.rows()).map(|i| s.stdout_at(i)).collect::<Vec<_>>();
        web.dedup();
        desktop.dedup();
        assert_eq!(desktop, web, "{key}: output history");
        let calls = read("goldens/analyses");
        let old = calls["callTree"]["nodes"].as_array().unwrap();
        let mut new = s.call_tree().nodes.clone();
        // The original stack walk sometimes created a second main frame
        // (S1 and V2d). Verify those frames before comparing user invocations.
        let mut old = old.iter().collect::<Vec<_>>();
        if matches!(key.as_str(), "extras__statics_globals" | "stl__tree") {
            assert_eq!(old[1]["label"], "main()");
            assert!(old[1]["returnValue"].is_null());
            old.remove(1);
        }
        // The desktop shows the library's calls to itself as one.
        let library = |n: &Value| {
            matches!(
                n["funcName"].as_str(),
                Some("qsort_r" | "msort_with_tmp.part.0")
            )
        };
        if key == "extras__qsort_cb" {
            let mut first = true;
            old.retain(|n| !library(n) || std::mem::take(&mut first));
            // `cmp` ran eight times. The web joined calls the library made
            // at one stack address, and showed the last one's arguments.
            let cmp: Vec<_> = new[2..].iter().map(|n| n.enter_step).collect();
            assert_eq!(cmp, [3, 9, 15, 21, 27, 33, 39, 45]);
            assert_eq!((old.len(), new.len()), (6, 10));
            new = [0, 1, 2, 3, 5, 9].map(|i| new[i].clone()).to_vec();
        }
        if key == "extras__fib18" {
            check_fib_prefix(&s, steps);
            assert_eq!((old.len(), new.len()), (275, 449));
        } else {
            assert_eq!(old.len(), new.len(), "{key}");
        }
        for (a, b) in old.iter().zip(&new) {
            assert_eq!(a["depth"], b.depth, "{key}");
            if key == "extras__qsort_cb" && library(a) {
                // No debug names for the library frames in the new recorder.
                assert_eq!(b.label, "library code");
                assert!(b.return_value.is_none() && a["returnValue"].is_null());
                continue;
            }
            assert_eq!(a["funcName"], b.func_name, "{key}");
            let ctor = matches!(
                b.func_name.as_str(),
                "TreeNode::TreeNode" | "ListNode::ListNode" | "TrieNode::TrieNode"
            );
            if ctor && a["args"] == serde_json::json!([]) {
                assert_eq!(a["label"], format!("{}()", b.func_name));
                assert_eq!(b.args[0].name, "this");
                assert!(b.args[0].value.starts_with("0x"));
            } else if key == "extras__fib18" && a["enterStep"] == 1998 {
                // The cap interrupts this last web entry before its argument settles.
                assert_eq!(a["label"], "fib()");
                assert_eq!(b.label, "fib(1)");
            } else {
                // The desktop's label leaves out the implicit object.
                let mut label = a["label"].as_str().unwrap().to_owned();
                if let Some(this) = b.args.first().filter(|x| x.name == "this") {
                    let shown = if b.args.len() > 1 {
                        format!("({}, ", this.value)
                    } else {
                        format!("({}", this.value)
                    };
                    assert_eq!(label.matches(&shown).count(), 1, "{key}: {label}");
                    label = label.replacen(&shown, "(", 1);
                }
                // The web read a parameter after the function had changed it.
                let changed = CHANGED.contains(&(key.as_str(), a["funcName"].as_str().unwrap()));
                if !changed {
                    assert_eq!(label, b.label, "{key}");
                }
                let args = a["args"].as_array().unwrap();
                assert_eq!(args.len(), b.args.len(), "{key}");
                for (arg, actual) in args.iter().zip(&b.args) {
                    assert_eq!(arg["name"], actual.name, "{key}");
                    if !changed {
                        assert_eq!(arg["value"], actual.value, "{key}");
                    }
                }
            }
            if key == "stl__tree" {
                assert!(a["returnValue"].is_null());
                assert_eq!(b.return_value.as_deref(), Some("12"));
            } else if !(key == "extras__fib18" && a["exitStep"].is_null()) {
                assert_eq!(
                    a["returnValue"].as_str(),
                    b.return_value.as_deref(),
                    "{key}"
                );
            }
        }
        compared += 1;
    }
    assert_eq!(compared, 77);
}

// Check the entire capped history, including events reached only by the
// desktop, against a third implementation of the source's recursion.
fn check_fib_prefix(s: &Session, steps: &[Value]) {
    use engine::steps::Event;
    type Op = (usize, Option<i32>);
    fn fib(n: i32, depth: usize, ops: &mut Vec<Op>) -> i32 {
        ops.push((depth, None));
        let r = if n < 2 {
            n
        } else {
            fib(n - 1, depth + 1, ops) + fib(n - 2, depth + 1, ops)
        };
        ops.push((depth, Some(r)));
        r
    }
    let mut expected = vec![];
    assert_eq!(fib(18, 1, &mut expected), 2584);
    assert_eq!((s.rows(), steps.len()), (2000, 2000));
    assert_eq!(steps.last().unwrap()["label"], "instruction_limit_reached");
    assert!(s.label().is_some());
    let web = steps
        .iter()
        .filter_map(|p| {
            let depth = p["frames"].as_array().unwrap().len() - 1;
            match p["event"].as_str()? {
                "call" => Some((depth, None)),
                "return" => Some((
                    depth,
                    Some(p["returns"][0]["value"][3].as_i64().unwrap() as i32),
                )),
                _ => None,
            }
        })
        .collect::<Vec<_>>();
    let desktop = (0..s.rows())
        .filter_map(|i| {
            let row = s.row(i);
            match row.event {
                Event::Call => Some((row.frames.len() - 1, None)),
                Event::Return => Some((row.frames.len() - 1, Some(row.ret_value.unwrap()))),
                _ => None,
            }
        })
        .collect::<Vec<_>>();
    assert_eq!((web.len(), desktop.len()), (533, 885));
    assert_eq!(web, expected[..web.len()]);
    assert_eq!(desktop, expected[..desktop.len()]);
}
