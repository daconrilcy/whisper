use super::super::*;

#[test]
fn vanished_original_is_matched_by_its_saved_extended_path() {
    let ordinary = r"C:\Media\meeting.wav";
    let extended = r"\\?\C:\Media\meeting.wav";

    assert!(source_path_matches(ordinary, extended));
    assert!(!source_path_matches(ordinary, r"C:\Media\other.wav"));
}
