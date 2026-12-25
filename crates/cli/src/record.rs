//! Compatibility facade for the phase 2 CLI recording API.
pub use runner::{
    end_of_trace_error, parse_compile_error, CompileError, Lang, Limits, RecordError, Recording,
    IMAGE, LOG_BUDGET, WALL_TIMEOUT,
};
use std::path::{Path, PathBuf};

pub fn record(src: &str, lang: Lang, stdin: &str) -> Result<Recording, RecordError> {
    runner::record_compat(src, lang, stdin)
}
pub fn record_with(
    src: &str,
    lang: Lang,
    stdin: &str,
    limits: &Limits,
) -> Result<Recording, RecordError> {
    runner::record_with(src, lang, stdin, limits)
}
pub fn record_uncached(src: &str, lang: Lang, stdin: &str) -> Result<Recording, RecordError> {
    runner::record_uncached(src, lang, stdin)
}
pub fn runs_dir() -> Result<PathBuf, RecordError> {
    runner::runs_dir()
}
pub fn from_path(p: &Path) -> Lang {
    Lang::from_path(p)
}

/// The limit flags of one command line.
#[derive(Default)]
pub struct LimitArgs {
    preset: Option<Limits>,
    max_steps: Option<u32>,
    display_cap: Option<u32>,
}

impl LimitArgs {
    /// Takes `flag` and its value if it is a limit flag (`Ok(true)`).
    pub fn take(&mut self, flag: &str, value: Option<&String>) -> Result<bool, String> {
        if !matches!(flag, "--limits" | "--max-steps" | "--display-cap") {
            return Ok(false);
        }
        let value = value.ok_or_else(|| format!("{flag} needs a value"))?;
        let number = || {
            value
                .parse()
                .map_err(|_| format!("{flag} needs a number, not {value:?}"))
        };
        match flag {
            "--max-steps" => self.max_steps = Some(number()?),
            "--display-cap" => self.display_cap = Some(number()?),
            _ => {
                self.preset = Some(match value.as_str() {
                    "legacy" => Limits::legacy(),
                    "raised" => Limits::raised(),
                    _ => return Err(format!("--limits is legacy or raised, not {value:?}")),
                })
            }
        }
        Ok(true)
    }

    /// The limits asked for, or the defaults.
    pub fn finish(self) -> Result<Limits, String> {
        self.finish_or(Limits::default())
    }

    /// The limits asked for, on top of `base`.
    pub fn finish_or(self, base: Limits) -> Result<Limits, String> {
        if self.preset.is_some() && (self.max_steps.is_some() || self.display_cap.is_some()) {
            return Err("--limits cannot be combined with --max-steps or --display-cap".into());
        }
        let base = self.preset.unwrap_or(base);
        Limits {
            max_steps: self.max_steps.unwrap_or(base.max_steps),
            display_cap: self.display_cap.unwrap_or(base.display_cap),
            ..base
        }
        .validate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Limits, String> {
        let mut l = LimitArgs::default();
        for pair in args.chunks(2) {
            assert!(l.take(pair[0], pair.get(1).map(|v| v.to_string()).as_ref())?);
        }
        l.finish()
    }

    #[test]
    fn limit_flags() {
        assert_eq!(parse(&[]), Ok(Limits::default()));
        assert_eq!(parse(&["--limits", "raised"]), Ok(Limits::raised()));
        let one = parse(&["--max-steps", "7"]).unwrap();
        assert_eq!(
            (one.max_steps, one.display_cap),
            (7, Limits::default().display_cap)
        );
        for bad in [
            &["--limits", "huge"][..],
            &["--limits"],
            &["--max-steps", "x"],
            &["--max-steps", "0"],
            &["--display-cap", "200001"],
            &["--limits", "raised", "--max-steps", "7"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        assert_eq!(LimitArgs::default().take("--stdin", None), Ok(false));
    }
}
