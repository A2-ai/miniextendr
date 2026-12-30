//! Class lambdas raise what the Rust side refuses (#1675).
//!
//! S7 calls a property's setter without checking the value's class first, so a
//! setter lambda that dropped the `.Call()` result left `o@level <- 3.5`
//! unchanged without a word, and a getter lambda handed R the condition object
//! as the property's value. R6's private `deep_clone` stored it in the clone.

use miniextendr_api::externalptr::RSidecar;
use miniextendr_api::{ExternalPtr, IntoR, SEXP, miniextendr};

/// An S7 class with an integer property and a fallible one.
#[derive(ExternalPtr)]
pub struct S7Gauge {
    level: i32,
}

/// @noRd
#[miniextendr(s7, noexport)]
impl S7Gauge {
    pub fn new(level: i32) -> Self {
        Self { level }
    }

    #[miniextendr(s7(getter))]
    pub fn level(&self) -> i32 {
        self.level
    }

    #[miniextendr(s7(setter, prop = "level"))]
    pub fn set_level(&mut self, value: i32) {
        self.level = value;
    }

    /// The level, refused while it is negative.
    #[miniextendr(s7(getter))]
    pub fn checked(&self) -> Result<i32, String> {
        if self.level < 0 {
            Err(format!("level {} is negative", self.level))
        } else {
            Ok(self.level)
        }
    }
}

/// An S7 class with one property per way of setting it, and a validator.
#[derive(ExternalPtr)]
pub struct S7Steps {
    steps: Vec<String>,
}

/// @noRd
#[miniextendr(s7(field_syntax), noexport)]
impl S7Steps {
    pub fn new(steps: Vec<String>) -> Self {
        Self { steps }
    }

    #[miniextendr(s7(getter))]
    pub fn steps(&self) -> Vec<String> {
        self.steps.clone()
    }

    /// Changes the shared value.
    #[miniextendr(s7(setter, prop = "steps"))]
    pub fn set_steps(&mut self, value: Vec<String>) {
        self.steps = value;
    }

    #[miniextendr(s7(validate, prop = "steps"))]
    pub fn check_steps(value: Vec<String>) -> Result<(), String> {
        if value.is_empty() {
            Err("steps must not be empty".into())
        } else {
            Ok(())
        }
    }

    #[miniextendr(s7(getter, prop = "own_steps"))]
    pub fn own_steps(&self) -> Vec<String> {
        self.steps.clone()
    }

    /// Leaves the other copies of the object as they are.
    #[miniextendr(s7(setter, prop = "own_steps"))]
    pub fn with_steps(&self, new_steps: Vec<String>) -> Result<Self, String> {
        if new_steps.len() > 3 {
            return Err("at most three steps".into());
        }
        Ok(Self { steps: new_steps })
    }
}

/// The value behind both S7 classes with field syntax.
#[derive(ExternalPtr)]
pub struct S7Fields {
    label: String,
    size: i32,
}

/// @title S7 class read with `$`
/// @description A label and a size, read as properties or as list fields.
#[miniextendr(s7(field_syntax), internal)]
impl S7Fields {
    /// @param label A label.
    /// @param size A size.
    pub fn new(label: String, size: i32) -> Self {
        Self { label, size }
    }

    /// The label.
    #[miniextendr(s7(getter))]
    pub fn label(&self) -> String {
        self.label.clone()
    }

    #[miniextendr(s7(setter, prop = "label"))]
    pub fn with_label(&self, value: String) -> Self {
        Self {
            label: value,
            size: self.size,
        }
    }

    /// The size, read-only.
    #[miniextendr(s7(getter))]
    pub fn size(&self) -> i32 {
        self.size
    }
}

/// Field syntax over a `#[r_data]` field and a getter.
#[derive(ExternalPtr)]
#[externalptr(s7)]
pub struct S7Slots {
    #[r_data]
    _r: RSidecar,
    #[r_data]
    pub width: i32,
}

/// @noRd
#[miniextendr(s7(r_data_accessors, field_syntax), noexport)]
impl S7Slots {
    pub fn new(width: i32) -> Self {
        Self {
            _r: RSidecar,
            width,
        }
    }

    #[miniextendr(s7(getter))]
    pub fn double_width(&self) -> i32 {
        self.width * 2
    }
}

/// The value behind an S7 class without a package in its class attribute.
#[derive(ExternalPtr)]
pub struct S7Unqualified {
    x: f64,
}

/// @title S7 class with a short class attribute
/// @description A point that `inherits()` knows by its short name.
#[miniextendr(s7(unqualified_class, field_syntax), internal)]
impl S7Unqualified {
    /// @param x The coordinate.
    pub fn new(x: f64) -> Self {
        Self { x }
    }

    /// The coordinate.
    #[miniextendr(s7(getter))]
    pub fn x(&self) -> f64 {
        self.x
    }
}

/// An R6 class whose deep-clone handler refuses a negative value.
#[derive(ExternalPtr)]
pub struct R6CloneRefusal {
    value: i32,
}

/// @noRd
#[miniextendr(r6(cloneable), noexport)]
impl R6CloneRefusal {
    pub fn new(value: i32) -> Self {
        Self { value }
    }

    pub fn value(&self) -> i32 {
        self.value
    }

    #[miniextendr(r6(deep_clone))]
    pub fn clone_field(&self, name: &str, value: SEXP) -> Result<SEXP, String> {
        if name != ".ptr" {
            Ok(value)
        } else if self.value < 0 {
            Err(format!("value {} is not cloned", self.value))
        } else {
            Ok(ExternalPtr::new(Self { value: self.value }).into_sexp())
        }
    }
}
