use super::*;
#[test]
fn book_excludes_unrecognized_and_private_notes() {
    assert_eq!(family_note(Some(r#"{"edayaLogbook":{"content":" Hello ","objectives":[" 1 ",null],"homework":" done","private":"secret"}}"#)).as_deref(),Some("Hello\n1\ndone"));
    assert_eq!(
        family_note(Some(r#"{"edayaLogbook":{"private":"secret"}}"#)),
        None
    );
    assert_eq!(family_note(Some(r#"{"edayaLogbook":bad}"#)), None);
}
