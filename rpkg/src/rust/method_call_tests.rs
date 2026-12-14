//! Condition calls on class methods and trait impls (#1868).

use miniextendr_api::{ExternalPtr, defer_warning, miniextendr};

#[derive(ExternalPtr)]
pub struct CallScore(i32);

/// @noRd
#[miniextendr(r6, noexport)]
impl CallScore {
    #[miniextendr(call = none, preconditions, no_coerce)]
    pub fn new(score: i32) -> Self {
        Self(score)
    }

    #[miniextendr(call = none, choices(side = "left, right"))]
    pub fn choose(&self, side: String) -> Result<i32, String> {
        if side == "left" {
            return Err("left unavailable".into());
        }
        defer_warning!("using right");
        Ok(self.0)
    }

    #[miniextendr(r6(active))]
    pub fn score(&self) -> i32 {
        self.0
    }

    #[miniextendr(r6(setter, prop = "score"), call = none, no_na(n))]
    pub fn set_score(&mut self, n: i32) -> Result<(), String> {
        if n < 0 {
            return Err("negative score".into());
        }
        self.0 = n;
        Ok(())
    }

    pub fn checked(&self) -> Result<i32, String> {
        Err(format!("invalid score {}", self.0))
    }
}

#[miniextendr]
pub trait ScoreCheck {
    fn check(&self, value: i32) -> i32;
    fn check_default(&self, value: i32) -> i32 {
        self.check(value)
    }
}

#[miniextendr(r6, noexport, call = none, no_preconditions)]
impl ScoreCheck for CallScore {
    fn check(&self, value: i32) -> i32 {
        self.0.min(value)
    }
}

#[miniextendr]
pub trait ScoreLimit {
    fn limit(&self, value: i32) -> i32;
}

impl<T: ScoreCheck> ScoreLimit for T {
    fn limit(&self, value: i32) -> i32 {
        self.check(value)
    }
}

// Empty registrations use the trait's metadata macro.
#[miniextendr(r6, noexport, call = none, preconditions)]
impl ScoreLimit for CallScore {}
