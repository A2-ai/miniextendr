use super::*;

const INTEGERS: VctrsBase = VctrsBase::ListOf(&VctrsBase::Integer);

fn base<T: VctrsPayload>() -> VctrsBase {
    T::BASE
}

#[test]
fn a_vector_has_the_base_of_its_element() {
    assert_eq!(base::<Vec<f64>>(), VctrsBase::Double);
    assert_eq!(base::<Vec<Option<i32>>>(), VctrsBase::Integer);
    assert_eq!(base::<Box<[bool]>>(), VctrsBase::Logical);
    assert_eq!(base::<[u8; 4]>(), VctrsBase::Raw);
    assert_eq!(base::<&[Rcomplex]>(), VctrsBase::Complex);
    assert_eq!(base::<Cow<'_, [String]>>(), VctrsBase::Character);
    assert_eq!(base::<VecDeque<&str>>(), VctrsBase::Character);
}

#[test]
fn a_vector_of_vectors_is_a_list_of_them() {
    assert_eq!(base::<Vec<Vec<i32>>>(), INTEGERS);
    assert_eq!(base::<Vec<Option<[i32; 2]>>>(), INTEGERS);
    assert_eq!(base::<Vec<Vec<Vec<i32>>>>(), VctrsBase::ListOf(&INTEGERS));
}

#[test]
fn a_result_and_an_option_have_the_base_of_their_payload() {
    assert_eq!(base::<Result<Vec<i32>, String>>(), VctrsBase::Integer);
    assert_eq!(base::<Option<Vec<Vec<i32>>>>(), INTEGERS);
}

/// What `#[derive(IntoR)]` implements for a newtype, around an element and
/// around a whole payload.
#[test]
fn a_newtype_has_the_base_of_its_field() {
    struct Celsius;
    impl IntoRNewtype for Celsius {
        type Inner = f64;
        fn into_inner(self) -> f64 {
            0.0
        }
    }
    struct Readings;
    impl IntoRNewtype for Readings {
        type Inner = Vec<Celsius>;
        fn into_inner(self) -> Vec<Celsius> {
            vec![Celsius]
        }
    }
    assert_eq!(base::<Vec<Celsius>>(), VctrsBase::Double);
    assert_eq!(base::<Vec<Option<Celsius>>>(), VctrsBase::Double);
    assert_eq!(base::<Readings>(), VctrsBase::Double);
    assert_eq!(
        base::<Vec<Readings>>(),
        VctrsBase::ListOf(&VctrsBase::Double)
    );
}

#[test]
fn only_a_list_of_vectors_has_a_prototype() {
    assert_eq!(VctrsBase::Double.ptype(), None);
    assert_eq!(VctrsBase::Record.ptype(), None);
    assert_eq!(INTEGERS.ptype(), Some("integer()"));
    assert_eq!(VctrsBase::ListOf(&INTEGERS).ptype(), Some("list()"));
    assert_eq!(VctrsBase::ListOf(&VctrsBase::Record).ptype(), None);
}

/// The probe answers for a type without a base too.
#[test]
fn a_type_without_a_base_is_no_error_for_the_probe() {
    assert_eq!(<PayloadOf<Vec<i32>>>::__MX_BASE, Some(VctrsBase::Integer));
    assert_eq!(<PayloadOf<Vec<i64>>>::__MX_BASE, None);
    assert_eq!(<PayloadOf<crate::SEXP>>::__MX_BASE, None);
}
