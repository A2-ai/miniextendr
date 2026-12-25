//! The parents of types whose impl blocks are in other files.
use miniextendr_api::RSubclass;

impl RSubclass for super::Split {
    type Parent = super::parents::Animal;
}

impl RSubclass for super::Mixed {
    type Parent = super::parents::Shape;
}
