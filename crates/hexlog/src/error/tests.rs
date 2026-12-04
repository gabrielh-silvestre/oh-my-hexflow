use crate::pointer_segment;

#[test]
fn it_should_escape_pointer_segments_per_rfc_6901() {
    let cases = [
        ("plain", "plain"),
        ("a/b", "a~1b"),
        ("a~b", "a~0b"),
        ("a/b~c", "a~1b~0c"),
        ("~1", "~01"),
        ("", ""),
    ];

    for (segment, escaped) in cases {
        assert_eq!(pointer_segment(segment), escaped, "segment {segment:?}");
    }
}
