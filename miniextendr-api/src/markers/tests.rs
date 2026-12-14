use super::FrameColumn::{Expanded, Name, Nested};
use super::{assert_flatten_columns, is_frame_column};

#[test]
fn nested_column_membership_follows_field_boundaries() {
    let group = [Name("id"), Expanded("sample_")];
    let child = [Nested("", &group), Name("λ")];
    let columns = [Nested("pos_", &child)];
    for key in ["pos_id", "pos_sample_1", "pos_sample_12", "pos_λ"] {
        assert!(is_frame_column(&columns, key), "{key}");
        assert!(Name(key).overlaps(columns[0], 0, 0), "{key}");
    }
    for key in [
        "id",
        "pos_",
        "pos_sample_",
        "pos_sample_0",
        "pos_sample_01",
        "pos_sample_3x",
        "pos_sample_note",
    ] {
        assert!(!is_frame_column(&columns, key), "{key}");
        assert!(!Name(key).overlaps(columns[0], 0, 0), "{key}");
    }
    assert_flatten_columns(&[
        Nested("", &group),
        Name("sample_note"),
        Nested("pos_", &group),
    ]);
}

#[test]
fn overlapping_nested_names_can_have_different_component_boundaries() {
    let keys = [Expanded("readings_")];
    let first = Nested("site_", &keys);
    let joined = [Expanded("site_readings_")];
    let second = Nested("", &joined);
    assert!(first.overlaps(second, 0, 0));
    assert!(second.overlaps(first, 0, 0));
    assert!(!first.overlaps(Nested("site_readings_", &keys), 0, 0));
}
