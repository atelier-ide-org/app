use super::*;

#[test]
fn the_path_of_a_project_is_one_argument_even_with_spaces_or_at_the_root_of_a_drive() {
    assert_eq!(arguments(r"C:\Mes projets\app"), r#""C:\Mes projets\app""#);
    // Not `"D:\"`, where the quote would be escaped.
    assert_eq!(arguments(r"D:\"), r#""D:\\""#);
}
