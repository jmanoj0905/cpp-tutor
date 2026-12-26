//! Where a call begins and ends, for stepping over it and out of it. Filled
//! once per row, in order, so that a press of a button is a lookup however
//! long the run or deep the recursion.
use crate::{
    frames::FrameId,
    session::{Session, SessionFrameKey},
    steps::Event,
};
use std::sync::Arc;

const NONE: u32 = u32::MAX;

/// Steps waiting for the next step of one invocation, linked through
/// `CallSteps::link`.
#[derive(Clone, Copy)]
struct Waiting {
    head: u32,
    tail: u32,
}
const NOBODY: Waiting = Waiting {
    head: NONE,
    tail: NONE,
};

struct Live {
    id: u32,
    waiting: Waiting,
}

/// The rows of one recording, or of the part of it recorded so far.
#[derive(Default)]
pub struct CallSteps {
    /// The invocation on top at each step.
    owner: Vec<u32>,
    /// The next step in that invocation or one outside it.
    over: Vec<u32>,
    link: Vec<u32>,
    /// By invocation: the first step after it returned.
    end: Vec<u32>,
    /// The invocations on the stack, outermost first.
    live: Vec<Live>,
    /// Steps whose whole stack is gone.
    orphans: Option<Waiting>,
    /// What each live invocation was last seen as.
    seen: Vec<(Arc<str>, FrameId, usize)>,
    after_return: bool,
    /// The last row's frames are exactly `seen`.
    settled: bool,
}

impl CallSteps {
    pub fn len(&self) -> usize {
        self.owner.len()
    }
    pub fn is_empty(&self) -> bool {
        self.owner.is_empty()
    }
    /// The first step after `step` in the same invocation or an outer one.
    pub fn over(&self, step: usize) -> Option<usize> {
        self.over.get(step).and_then(|&s| known(s))
    }
    /// The first step after the invocation on top at `step` returned.
    pub fn out(&self, step: usize) -> Option<usize> {
        let id = *self.owner.get(step)?;
        known(self.end[id as usize])
    }

    fn join(&mut self, into: Waiting, more: Waiting) -> Waiting {
        if into.head == NONE {
            return more;
        }
        if more.head == NONE {
            return into;
        }
        self.link[into.tail as usize] = more.head;
        Waiting {
            head: into.head,
            tail: more.tail,
        }
    }

    /// One more step, whose stack is `depth` deep (at least 1). Its `kept`
    /// outermost invocations are the previous step's; the others are new.
    fn push(&mut self, kept: usize, depth: usize) {
        let step = self.owner.len() as u32;
        let mut left = NOBODY;
        while self.live.len() > kept {
            let gone = self.live.pop().unwrap();
            self.end[gone.id as usize] = step;
            left = self.join(gone.waiting, left);
        }
        // An invocation that is still there takes over the waiting steps.
        match self.live.last().map(|l| l.waiting) {
            Some(own) => {
                let all = self.join(own, left);
                self.live.last_mut().unwrap().waiting = all;
            }
            None => self.orphans = Some(left),
        }
        while self.live.len() < depth {
            self.live.push(Live {
                id: self.end.len() as u32,
                waiting: NOBODY,
            });
            self.end.push(NONE);
        }
        let orphans = self.orphans.take().unwrap_or(NOBODY);
        let top = self.live.last_mut().expect("a step has a frame");
        let owner = top.id;
        let own = std::mem::replace(
            &mut top.waiting,
            Waiting {
                head: step,
                tail: step,
            },
        );
        for list in [orphans, own] {
            let mut at = list.head;
            while at != NONE {
                self.over[at as usize] = step;
                at = self.link[at as usize];
            }
        }
        self.owner.push(owner);
        self.over.push(NONE);
        self.link.push(NONE);
    }

    /// Takes in the rows of `s` not seen yet. Tells invocations apart as the
    /// call tree does (`calls::build_call_tree`).
    pub fn extend(&mut self, s: &Session) {
        for step in self.len()..s.rows() {
            let row = s.row(step);
            let frames = &row.frames;
            let same = |seen: &(Arc<str>, FrameId, usize), f: &SessionFrameKey| {
                Arc::ptr_eq(&seen.0, &f.name) || base_name(&seen.0) == base_name(&f.name)
            };
            let mut kept = match step.checked_sub(1) {
                Some(prev) if self.settled => frames.shared(&s.row(prev).frames),
                _ => 0,
            };
            let called_again = s.top_was_called_again(step);
            let known = frames.len() - usize::from(called_again);
            kept = kept.min(known);
            while kept < known && kept < self.seen.len() {
                let (seen, frame) = (&mut self.seen[kept], &frames[kept]);
                if !same(seen, frame) {
                    break;
                }
                // A frame's address settles one step into its call.
                if seen.1 != frame.frame_id {
                    if seen.2 + 1 != step {
                        break;
                    }
                    seen.1 = frame.frame_id;
                }
                kept += 1;
            }
            if row.event == Event::Call
                && kept == frames.len()
                && kept == self.seen.len()
                && kept > 0
            {
                kept -= 1;
            }
            let misnamed = row.event != Event::Call
                && !called_again
                && self.after_return
                && frames.len() + 1 == self.seen.len()
                && kept + 1 == frames.len()
                && self.seen[kept].1 == frames[kept].frame_id;
            if misnamed {
                kept = frames.len();
            }
            self.seen.truncate(kept);
            for i in self.seen.len()..frames.len() {
                let f = &frames[i];
                self.seen.push((f.name.clone(), f.frame_id, step));
            }
            self.push(kept, frames.len());
            self.after_return = row.event == Event::Return;
            self.settled = !misnamed;
        }
    }
}

fn known(step: u32) -> Option<usize> {
    (step != NONE).then_some(step as usize)
}

fn base_name(name: &str) -> &str {
    name.split_once('(').map_or(name, |(n, _)| n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Steps written as the stack at each: a letter is an invocation.
    fn steps(stacks: &[&str]) -> CallSteps {
        let mut c = CallSteps::default();
        let mut before = "";
        for now in stacks {
            let kept = before
                .bytes()
                .zip(now.bytes())
                .take_while(|(a, b)| a == b)
                .count();
            c.push(kept, now.len());
            before = now;
        }
        c
    }
    fn overs(stacks: &[&str]) -> Vec<Option<usize>> {
        let c = steps(stacks);
        (0..c.len()).map(|i| c.over(i)).collect()
    }
    fn outs(stacks: &[&str]) -> Vec<Option<usize>> {
        let c = steps(stacks);
        (0..c.len()).map(|i| c.out(i)).collect()
    }

    /// What the two buttons promise, by looking at every later step.
    fn slow(stacks: &[&str], i: usize) -> (Option<usize>, Option<usize>) {
        let mine = stacks[i];
        let later = |f: &dyn Fn(&str) -> bool| (i + 1..stacks.len()).find(|&j| f(stacks[j]));
        let gone = |s: &str| !s.starts_with(mine);
        let root = later(&|s| s.as_bytes()[0] != mine.as_bytes()[0]);
        let over = later(&|s| mine.starts_with(s))
            .into_iter()
            .chain(root)
            .min();
        (over, later(&gone))
    }

    #[test]
    fn over_skips_the_call_and_out_leaves_it() {
        // m calls a, which calls b; then m calls c twice on one line.
        let t = ["m", "ma", "mab", "ma", "m", "mc", "md", "m"];
        assert_eq!(overs(&t)[..5], [4, 3, 3, 4, 7].map(Some));
        assert_eq!(overs(&t)[5..], [Some(7), Some(7), None]);
        // Out of `c` lands on the first step of `d`, called right after it.
        assert_eq!(
            outs(&t)[1..],
            [Some(4), Some(3), Some(4), None, Some(6), Some(7), None]
        );
    }

    #[test]
    fn a_call_that_never_returns_has_no_target() {
        let t = ["m", "ma", "mab", "mabc", "mabc"];
        assert_eq!(overs(&t), [None, None, None, Some(4), None]);
        assert_eq!(outs(&t), [None; 5]);
    }

    #[test]
    fn a_program_that_goes_on_after_main_is_stepped_into() {
        let t = ["m", "m", "d", "de", "d"];
        assert_eq!(overs(&t), [Some(1), Some(2), Some(4), Some(4), None]);
        assert_eq!(outs(&t)[0], Some(2));
    }

    #[test]
    fn every_walk_matches_a_search_of_the_later_steps() {
        // Random walks of the stack. Each call gets a name of its own.
        let mut seed = 7u32;
        let mut rand = |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % n
        };
        for _ in 0..200 {
            let mut names = (0x21u8..0x7f).map(char::from);
            let mut now = String::from(names.next().unwrap());
            let mut walk = vec![now.clone()];
            while walk.len() < 40 {
                for _ in 0..rand(3) {
                    now.pop();
                }
                for _ in 0..rand(3) {
                    now.extend(names.next());
                }
                if now.is_empty() {
                    now.extend(names.next());
                }
                if now.is_empty() {
                    break;
                }
                walk.push(now.clone());
            }
            let walk: Vec<&str> = walk.iter().map(String::as_str).collect();
            let c = steps(&walk);
            for i in 0..walk.len() {
                assert_eq!((c.over(i), c.out(i)), slow(&walk, i), "{walk:?} at {i}");
            }
        }
    }
}
