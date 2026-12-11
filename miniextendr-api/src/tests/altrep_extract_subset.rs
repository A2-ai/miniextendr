//! A class that declines an optimized subset gets R's default subsetting.
use super::r_test_utils;

use miniextendr_api::IntoR;
use miniextendr_api::altrep_traits::AltVec;
use miniextendr_api::gc_protect::OwnedProtect;

#[derive(miniextendr_api::AltrepInteger)]
#[altrep(manual, subset, class = "DecliningSubset")]
pub struct DecliningSubset(Vec<i32>);

impl miniextendr_api::altrep_data::AltrepLen for DecliningSubset {
    fn altrep_len(&self) -> usize {
        self.0.len()
    }
}
impl miniextendr_api::altrep_data::AltIntegerData for DecliningSubset {
    fn elt(&self, i: usize) -> i32 {
        self.0[i]
    }
}
impl miniextendr_api::altrep_data::AltrepExtractSubset for DecliningSubset {
    fn extract_subset(&self, _: &[i32]) -> Option<miniextendr_api::SEXP> {
        None
    }
}

#[test]
fn declined_subset_uses_r_default_subsetting() {
    r_test_utils::with_r_thread(|| {
        let x = unsafe { OwnedProtect::new(DecliningSubset(vec![7, 11]).into_sexp()) };
        let indices = unsafe { OwnedProtect::new(vec![2i32].into_sexp()) };
        let result = unsafe {
            OwnedProtect::new(
                miniextendr_api::expression::RCall::new("[")
                    .arg(x.get())
                    .arg(indices.get())
                    .eval_base()
                    .expect("R subsetting succeeds"),
            )
        };
        let actual = <Vec<i32> as miniextendr_api::TryFromSexp>::try_from_sexp(result.get())
            .expect("declining the optimized subset still returns an integer vector");
        assert_eq!(actual, vec![11]);
        assert!(
            <DecliningSubset as AltVec>::extract_subset(
                x.get(),
                indices.get(),
                miniextendr_api::SEXP::nil()
            )
            .is_null_ptr()
        );
    });
}

#[test]
fn generated_views_and_altrep_callbacks_share_the_data1_borrow() {
    use miniextendr_api::TryFromSexp;
    use miniextendr_api::altrep_data::AltrepExtract;
    use miniextendr_api::condition::catch_condition;

    r_test_utils::with_r_thread(|| unsafe {
        let x = OwnedProtect::new(DecliningSubset(vec![7, 11]).into_sexp());
        assert!(miniextendr_api::altrep_data2_as::<DecliningSubset>(x.get()).is_none());
        assert!(miniextendr_api::altrep_data2_as_unchecked::<DecliningSubset>(x.get()).is_none());
        let reader = DecliningSubsetRef::try_from_sexp(x.get()).unwrap();
        let writer = DecliningSubsetMut::try_from_sexp(x.get()).unwrap();
        {
            let read = reader.borrow();
            assert_eq!(
                DecliningSubset::with_altrep_data(x.get(), |data| data.0[1]),
                read.0[1]
            );
            let error = catch_condition(|| DecliningSubset::with_altrep_data_mut(x.get(), |_| ()))
                .unwrap_err();
            assert!(
                error
                    .into_parts()
                    .1
                    .class
                    .iter()
                    .any(|c| c == "miniextendr_borrow_conflict")
            );
        }
        {
            let mut write = writer.borrow_mut();
            let error =
                catch_condition(|| DecliningSubset::with_altrep_data(x.get(), |_| ())).unwrap_err();
            assert!(
                error
                    .into_parts()
                    .1
                    .class
                    .iter()
                    .any(|c| c == "miniextendr_borrow_conflict")
            );
            write.0[1] = 23;
        }
        assert_eq!(
            <DecliningSubset as miniextendr_api::altrep_traits::AltInteger>::elt(x.get(), 1),
            23
        );
    });
}
