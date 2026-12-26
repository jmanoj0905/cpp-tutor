//! Programs to start from, built into the app.

pub struct Example {
    pub name: &'static str,
    pub about: &'static str,
    /// What saving it suggests.
    pub file: &'static str,
    pub source: &'static str,
}
macro_rules! example {
    ($name:literal, $about:literal, $file:literal) => {
        Example {
            name: $name,
            about: $about,
            file: $file,
            source: include_str!(concat!("../assets/examples/", $file)),
        }
    };
}
/// In the order the start screen lists them.
pub const EXAMPLES: &[Example] = &[
    example!(
        "Binary search",
        "halve a sorted vector until the number is found",
        "binary-search.cpp"
    ),
    example!(
        "Sliding window",
        "the longest part of a string with no repeats",
        "sliding-window.cpp"
    ),
    example!(
        "Reverse a list",
        "turn the arrows of a linked list round",
        "reverse-list.cpp"
    ),
    example!(
        "Recursion",
        "Fibonacci, and the calls it makes",
        "recursion.cpp"
    ),
    example!(
        "Edit distance",
        "a two-dimensional DP table",
        "edit-distance.cpp"
    ),
    example!(
        "Dijkstra",
        "shortest paths with a priority queue",
        "dijkstra.cpp"
    ),
    example!(
        "Pointers and references",
        "what each of them changes",
        "pointers.cpp"
    ),
    example!(
        "A memory error",
        "wrong on purpose: it reads freed memory",
        "memory-error.cpp"
    ),
];
