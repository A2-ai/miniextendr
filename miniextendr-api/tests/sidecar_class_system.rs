//! A sidecar derive and a class impl can be in separate modules (#2329).
use miniextendr_api::externalptr::RSidecar;
use miniextendr_api::{ExternalPtr, miniextendr};

miniextendr_api::miniextendr_init!(sidecar_class_system);

#[derive(ExternalPtr)]
#[externalptr(r6)]
pub struct Saved {
    #[r_data]
    _r: RSidecar,
    #[r_data]
    pub value: i32,
}

mod api {
    use super::*;

    #[miniextendr(s3(r_data_accessors = "read_only"))]
    impl Saved {
        pub fn new(value: i32) -> Self {
            Self {
                _r: RSidecar,
                value,
            }
        }
    }
}

#[test]
fn rejects_active_bindings_for_a_read_only_s3_class() {
    let result = std::panic::catch_unwind(miniextendr_api::registry::collect_r_wrappers);
    let error = match result {
        Err(err) => err,
        Ok(wrappers) => panic!(
            "wrapper generation accepted a mismatched class, emitted R6 setter: {}",
            wrappers
                .iter()
                .any(|text| text.contains(".rdata_active_bindings_Saved")
                    && text.contains("_set_Saved_value"))
        ),
    };
    let message = error.downcast_ref::<String>().expect("a writer diagnostic");
    assert!(
        message.contains("Saved") && message.contains("r6") && message.contains("s3"),
        "{message}"
    );
    assert_eq!(
        message.matches("sidecar_class_system.rs:").count(),
        2,
        "{message}"
    );
}
