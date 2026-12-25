//! The program's lines as the DP analyses read them, and which of them each
//! frame has run.
use super::{
    is_assignment_lhs, is_control_statement, returns_own_subscript, statement_at_exec_line,
    ReadMatcher,
};
use crate::frames::FrameId;
use crate::fxhash::FxHashMap;
use crate::Session;
use smallvec::SmallVec;

/// The statement executed at each line, worked out once.
pub(super) struct Code(Vec<(String, bool)>);

impl Code {
    pub fn new(lines: &[String], statements: &[String]) -> Code {
        let text = |line| {
            let text = statement_at_exec_line(lines, statements, line);
            let control = is_control_statement(&text);
            (text, control)
        };
        Code((1..=lines.len() as i32).map(text).collect())
    }
    fn at(&self, line: i32) -> Option<&(String, bool)> {
        self.0.get(usize::try_from(line).ok()?.checked_sub(1)?)
    }
    /// Empty outside the program.
    pub fn text(&self, line: i32) -> &str {
        self.at(line).map_or("", |l| &l.0)
    }
}

/// Answers [`super::self_ref_before_write`] for writes in step order without
/// walking back: per frame on the stack, the control statements it has run
/// since it was called.
pub(super) struct ControlReads<'a> {
    code: &'a Code,
    matcher: ReadMatcher,
    /// Rows taken in.
    next: usize,
    stack: Vec<(FrameId, SmallVec<[i32; 8]>)>,
    names: FxHashMap<String, u32>,
    /// Whether the statement at a line reads a table, by line and name.
    reads: FxHashMap<(i32, u32), bool>,
}

impl<'a> ControlReads<'a> {
    pub fn new(code: &'a Code, matcher: ReadMatcher) -> Self {
        ControlReads {
            code,
            matcher,
            next: 0,
            stack: Vec::new(),
            names: FxHashMap::default(),
            reads: FxHashMap::default(),
        }
    }

    fn take(&mut self, s: &Session, row: usize) {
        let frames = &s.row(row).frames;
        // Frames below the top change only with the depth, or with a return
        // and a call between two rows.
        let shared = match row.checked_sub(1) {
            Some(prev) => frames.shared(&s.row(prev).frames),
            None => 0,
        };
        let both = self.stack.len().min(frames.len());
        let same = (shared..both)
            .find(|&i| self.stack[i].0 != frames[i].frame_id)
            .unwrap_or(both);
        self.stack.truncate(same);
        let new = (same..frames.len()).map(|i| (frames[i].frame_id, SmallVec::new()));
        self.stack.extend(new);
        let line = s.row(row).line;
        if self.code.at(line).is_some_and(|l| l.1) {
            if let Some((_, lines)) = self.stack.last_mut() {
                if !lines.contains(&line) {
                    lines.push(line);
                }
            }
        }
    }

    /// Whether the frame that runs at `write_idx` ran a control statement
    /// reading `name` before that row. Calls come in row order.
    pub fn before_write(&mut self, s: &Session, write_idx: usize, name: &str) -> bool {
        while self.next < write_idx {
            self.take(s, self.next);
            self.next += 1;
        }
        let frames = &s.row(write_idx).frames;
        let Some(top) = frames.last() else {
            return false;
        };
        let Some((id, lines)) = self.stack.get(frames.len() - 1) else {
            return false;
        };
        if *id != top.frame_id {
            return false;
        }
        let key = match self.names.get(name) {
            Some(&k) => k,
            None => {
                let k = self.names.len() as u32;
                self.names.insert(name.to_owned(), k);
                k
            }
        };
        let (code, matcher) = (self.code, self.matcher);
        lines.iter().any(|&line| {
            *self.reads.entry((line, key)).or_insert_with(|| {
                let text = code.text(line);
                !is_assignment_lhs(text, name)
                    && if text.contains("return") {
                        returns_own_subscript(text, name)
                    } else {
                        matcher(text, name)
                    }
            })
        })
    }
}
