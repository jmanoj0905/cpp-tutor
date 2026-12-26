//! The words at the ends of the lines that ran and run next.
use layout::code::*;

#[test]
fn the_lines_that_ran_and_run_next_are_named() {
    let tag = |line, broke| Tag::of(line, Some(4), Some(7), broke);
    assert_eq!(tag(4, false), Some(Tag::Ran));
    assert_eq!(tag(7, false), Some(Tag::Next));
    assert_eq!(tag(5, false), None);
    assert_eq!(
        (tag(7, true), tag(4, true)),
        (Some(Tag::Error), Some(Tag::Ran))
    );
    assert_eq!(Tag::of(4, Some(4), Some(4), false), Some(Tag::RanNext));
    assert_eq!(Tag::of(1, None, Some(1), false), Some(Tag::Next));
    // Every tag leaves the text room to scroll clear of it.
    assert_eq!(Tag::RanNext.at_the_end(), Tag::End);
    assert_eq!(Tag::Next.at_the_end(), Tag::End);
    assert_eq!(Tag::Ran.at_the_end(), Tag::Ran);
    for t in [Tag::End, Tag::Ran, Tag::Next, Tag::RanNext, Tag::Error] {
        let (left, top, w, h) = t.rect(500., 100., 14.);
        assert!(left + w < 500. && 500. - left < TAG_ROOM, "{t:?}");
        assert!(top > 100. && top + h < 100. + line_h(14.));
    }
}
