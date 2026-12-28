//! Plain-language diagnoses for Valgrind/Memcheck undefined-behaviour errors.

/// The recognized class of a Memcheck error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UbCategory {
    Uninitialised,
    InvalidRead,
    InvalidWrite,
    InvalidFree,
    MismatchedFree,
    Overlap,
    Unknown,
}

impl UbCategory {
    /// The stable category spelling used by the web application.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Uninitialised => "uninitialised",
            Self::InvalidRead => "invalid-read",
            Self::InvalidWrite => "invalid-write",
            Self::InvalidFree => "invalid-free",
            Self::MismatchedFree => "mismatched-free",
            Self::Overlap => "overlap",
            Self::Unknown => "unknown",
        }
    }
}

/// A classified error, retaining the original Memcheck line for inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UbDiagnosis {
    pub category: UbCategory,
    pub title: String,
    pub detail: String,
    pub meaning: String,
    pub why: String,
    pub access_size: Option<u64>,
    pub address: Option<String>,
}

/// Turn a raw trace error into a learner-facing diagnosis.
pub fn diagnose(msg: &str) -> Option<UbDiagnosis> {
    let trimmed = msg.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut detail = strip_stop_advice(trimmed).trim();
    if let Some(rest) = detail.strip_prefix("ERROR:") {
        detail = rest.trim_start();
    }
    if detail.is_empty() {
        return None;
    }
    let lower = detail.to_ascii_lowercase();
    let (category, title, meaning, why) = if lower.contains("uninitialised value")
        || lower.contains("uninitialized value")
    {
        (
            UbCategory::Uninitialised,
            "Uninitialised value",
            "The program read a variable before anything was stored in it, then used that value to decide something.",
            "A declared-but-unassigned variable holds whatever bytes were already at that address, so the result changes between runs, machines and compiler settings. The language does not define what you get.",
        )
    } else if lower.contains("invalid write of size") {
        (
            UbCategory::InvalidWrite,
            "Invalid write",
            "The program wrote to memory it does not own — past the end of an allocation, or through a pointer whose memory was already freed.",
            "The write has already landed on whatever happened to be at that address. Nothing detects it at runtime, so the corruption usually surfaces much later, somewhere unrelated.",
        )
    } else if lower.contains("invalid read of size") {
        (
            UbCategory::InvalidRead,
            "Invalid read",
            "The program read memory it does not own — past the end of an allocation, or through a pointer whose memory was already freed.",
            "Freed or out-of-bounds memory often still holds its old contents, so this frequently returns a plausible-looking value and the bug hides until the allocator reuses the block.",
        )
    } else if lower.contains("mismatched free() / delete / delete []")
        || lower.contains("mismatched free() / delete / delete[]")
    {
        (
            UbCategory::MismatchedFree,
            "Mismatched delete",
            "Memory was released with the wrong operator — `new[]` paired with `delete`, `new` paired with `delete[]`, or a `new` freed with `free()`.",
            "`new[]` records the element count so it can run every destructor; plain `delete` never reads it. The pairing has to match the allocation exactly.",
        )
    } else if lower.contains("invalid free() / delete / delete[] / realloc()")
        || lower.contains("invalid free() / delete / delete [] / realloc()")
    {
        (
            UbCategory::InvalidFree,
            "Invalid delete",
            "The program released a block that was not a live allocation — most often deleting the same pointer twice, or deleting something that never came from `new`.",
            "The allocator's bookkeeping for that block is already gone, so a second release corrupts its free list. The crash, if one comes, lands in a later unrelated allocation.",
        )
    } else if lower.contains("source and destination overlap") {
        (
            UbCategory::Overlap,
            "Overlapping copy",
            "A copy was asked to read and write the same bytes — the source and destination ranges overlap.",
            "`memcpy` and friends are specified only for non-overlapping ranges, so a copy may read bytes it has already overwritten. `memmove` is the defined way to do this.",
        )
    } else if lower.contains("(sigtrap)") || lower.contains("(sigill)") {
        (
            UbCategory::Unknown,
            "No value returned",
            "The program reached the end of a function that must return a value, without a `return`.",
            "What the caller would get is not defined, so the compiler ends the program there. Check that every way through the function returns something.",
        )
    } else if lower.contains("(sigfpe)") {
        (
            UbCategory::Unknown,
            "Impossible arithmetic",
            "The program divided an integer by zero, or asked for its remainder.",
            "There is no integer to give back. Check the divisor before dividing.",
        )
    } else if lower.contains("(sigabrt)") {
        (
            UbCategory::Unknown,
            "The program gave up",
            "The program ended itself: an exception nobody caught, an `assert` that failed, or a call to `abort()`.",
            "The output above often says which. `at()`, `stoi()` and `new` are common sources of exceptions.",
        )
    } else if lower.contains("(sigsegv)") || lower.contains("(sigbus)") {
        (
            UbCategory::Unknown,
            "Crash",
            "The program used an address that is not its own, so the system ended it.",
            "The usual causes are a null pointer, an index far outside its array, and a recursion that never ends.",
        )
    } else {
        (
            UbCategory::Unknown,
            "Memory error",
            "Valgrind reported a memory error while running this line.",
            "Execution stopped here because continuing past undefined behaviour cannot be trusted to mean anything.",
        )
    };

    Some(UbDiagnosis {
        category,
        title: title.to_owned(),
        detail: detail.to_owned(),
        meaning: meaning.to_owned(),
        why: why.to_owned(),
        access_size: parse_access_size(detail),
        address: parse_address(detail),
    })
}

fn strip_stop_advice(input: &str) -> &str {
    const MARKER: &str = "(Stopped running after the first error.";
    match input.find(MARKER) {
        Some(at) => input[..at].trim_end(),
        None => input,
    }
}

fn parse_access_size(detail: &str) -> Option<u64> {
    let lower = detail.to_ascii_lowercase();
    let at = lower.find("of size ")? + "of size ".len();
    parse_digits(&detail[at..]).and_then(|(n, _)| n.parse().ok())
}

fn parse_address(detail: &str) -> Option<String> {
    let at = detail.find('@')? + 1;
    let candidate = detail[at..].trim_start();
    let value = candidate.strip_prefix("0x")?;
    let digits = value.bytes().take_while(u8::is_ascii_hexdigit).count();
    (digits > 0).then(|| candidate[..digits + 2].to_owned())
}

fn parse_digits(input: &str) -> Option<(&str, &str)> {
    let len = input.bytes().take_while(u8::is_ascii_digit).count();
    (len > 0).then(|| input.split_at(len))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_uninitialised_value() {
        assert_eq!(
            diagnose("Use of uninitialised value of size 8")
                .unwrap()
                .category,
            UbCategory::Uninitialised
        );
        assert_eq!(
            diagnose("Use of uninitialized value of size 8")
                .unwrap()
                .category,
            UbCategory::Uninitialised
        );
    }

    #[test]
    fn classifies_an_uninitialised_array_element_the_same_way() {
        assert_eq!(
            diagnose("Conditional jump or move depends on uninitialised value(s)")
                .unwrap()
                .category,
            UbCategory::Uninitialised
        );
    }

    #[test]
    fn classifies_invalid_accesses_and_extracts_size() {
        let write = diagnose("ERROR: Invalid write of size 4").unwrap();
        assert_eq!(write.category, UbCategory::InvalidWrite);
        assert_eq!(write.title, "Invalid write");
        assert_eq!(write.access_size, Some(4));
        let read = diagnose("Invalid read of size 8").unwrap();
        assert_eq!(read.category, UbCategory::InvalidRead);
        assert_eq!(read.access_size, Some(8));
    }

    #[test]
    fn classifies_invalid_and_mismatched_frees() {
        assert_eq!(
            diagnose("Invalid free() / delete / delete[] / realloc()")
                .unwrap()
                .category,
            UbCategory::InvalidFree
        );
        assert_eq!(
            diagnose("Mismatched free() / delete / delete []")
                .unwrap()
                .category,
            UbCategory::MismatchedFree
        );
    }

    #[test]
    fn classifies_overlapping_copy() {
        assert_eq!(
            diagnose("Source and destination overlap in memcpy(0x1, 0x2, 4)")
                .unwrap()
                .category,
            UbCategory::Overlap
        );
    }

    #[test]
    fn strips_prefix_and_stop_advice_but_retains_details() {
        let d = diagnose("ERROR: Invalid write of size 4\n(Stopped running after the first error. Please fix your code.)").unwrap();
        assert_eq!(d.detail, "Invalid write of size 4");
        assert!(!d.meaning.contains("Stopped running"));
    }

    #[test]
    fn parses_optional_address() {
        let d = diagnose("ERROR: Invalid write of size 4 @ 0x4b9205c").unwrap();
        assert_eq!(d.address.as_deref(), Some("0x4b9205c"));
        assert_eq!(d.access_size, Some(4));
        assert_eq!(
            diagnose("ERROR: Invalid write of size 4").unwrap().address,
            None
        );
    }

    #[test]
    fn preserves_unknown_messages() {
        let d = diagnose("ERROR: Some entirely new memcheck wording").unwrap();
        assert_eq!(d.category, UbCategory::Unknown);
        assert_eq!(d.detail, "Some entirely new memcheck wording");
        assert!(!d.meaning.is_empty());
    }

    #[test]
    fn every_category_has_a_substantial_plain_language_explanation() {
        let samples = [
            "Use of uninitialised value of size 4",
            "Invalid write of size 4",
            "Invalid read of size 4",
            "Invalid free() / delete / delete[] / realloc()",
            "Mismatched free() / delete / delete []",
            "Source and destination overlap in memcpy(0x1, 0x2, 4)",
        ];
        for message in samples {
            let diagnosis = diagnose(message).unwrap();
            assert!(diagnosis.meaning.len() > 20, "{message}");
            assert!(diagnosis.why.len() > 20, "{message}");
            assert!(!diagnosis.meaning.contains("ERROR:"));
        }
    }

    #[test]
    fn keeps_access_size_absent_when_the_wording_has_no_size() {
        assert_eq!(
            diagnose("Invalid free() / delete / delete[] / realloc()")
                .unwrap()
                .access_size,
            None
        );
    }

    #[test]
    fn returns_none_for_blank_input() {
        assert!(diagnose("").is_none());
        assert!(diagnose("  \n ").is_none());
        assert!(diagnose("ERROR: \n(Stopped running after the first error.)").is_none());
    }
}
