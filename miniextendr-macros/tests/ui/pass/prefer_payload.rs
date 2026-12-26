//! The Rust caller keeps the original signature. Row has no default IntoR.
use miniextendr_api::{DataFrameRow, ExternalPtr, IntoList, miniextendr};

#[derive(DataFrameRow, IntoList)]
pub struct Reading {
    pub id: i32,
}

#[derive(ExternalPtr)]
pub struct Sensor;

#[miniextendr(env)]
impl Sensor {
    pub fn new() -> Self { Self }

    #[miniextendr(prefer = "list")]
    pub fn first(&self) -> Option<Reading> { Some(Reading { id: 1 }) }

    #[miniextendr(prefer = "dataframe")]
    pub fn rows(&self) -> Result<Vec<Reading>, String> {
        Ok(self.first().into_iter().collect())
    }
}

#[miniextendr(prefer = "native")]
pub fn maybe_id() -> Result<i32, ()> { Ok(1) }

fn main() {
    let sensor = Sensor::new();
    let rows: Vec<Reading> = sensor.rows().unwrap();
    assert_eq!(rows[0].id, sensor.first().unwrap().id);
    assert_eq!(maybe_id(), Ok(1));
}
