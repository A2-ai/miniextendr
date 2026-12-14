use super::{RSerdeError, container_capacity, exact::to_r_exact, to_r, to_rvalue};
use crate::sexp_types::R_XLEN_T_MAX;
use ::serde::{Serialize, Serializer};

#[test]
fn reservations_are_bounded_by_bytes_and_large_values_can_grow() {
    let max = usize::try_from(R_XLEN_T_MAX).unwrap();
    assert_eq!(container_capacity::<u8>(0).unwrap(), 0);
    assert_eq!(container_capacity::<u32>(12).unwrap(), 12);
    assert_eq!(container_capacity::<u32>(max).unwrap(), 1024 * 1024 / 4);
    assert!(container_capacity::<u8>(max + 1).is_err());
    let len = container_capacity::<crate::RValue>(max).unwrap() + 1;
    let encoded = to_rvalue(&vec![42_i32; len]).unwrap();
    assert!(matches!(encoded, crate::RValue::Integer(values) if values == vec![Some(42); len]));
}

enum Oversized {
    Seq,
    Tuple,
    TupleStruct,
    TupleVariant,
    Map,
    Struct,
    StructVariant,
}

impl Serialize for Oversized {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let n = usize::MAX;
        match self {
            Self::Seq => {
                serializer.serialize_seq(Some(n))?;
            }
            Self::Tuple => {
                serializer.serialize_tuple(n)?;
            }
            Self::TupleStruct => {
                serializer.serialize_tuple_struct("T", n)?;
            }
            Self::TupleVariant => {
                serializer.serialize_tuple_variant("E", 0, "V", n)?;
            }
            Self::Map => {
                serializer.serialize_map(Some(n))?;
            }
            Self::Struct => {
                serializer.serialize_struct("S", n)?;
            }
            Self::StructVariant => {
                serializer.serialize_struct_variant("E", 0, "V", n)?;
            }
        }
        Err(::serde::ser::Error::custom("accepted impossible length"))
    }
}

#[test]
fn serializers_reject_impossible_container_lengths_before_allocation() {
    use Oversized::*;
    for value in [
        Seq,
        Tuple,
        TupleStruct,
        TupleVariant,
        Map,
        Struct,
        StructVariant,
    ] {
        for error in [
            to_r(&value).err(),
            to_rvalue(&value).err(),
            to_r_exact(&value).err(),
        ] {
            assert!(matches!(
                error,
                Some(RSerdeError::Overflow {
                    from: "container length",
                    to: "R_xlen_t"
                })
            ));
        }
    }
}

#[test]
fn tagged_error_payloads_also_check_the_buffers_they_allocate() {
    use Oversized::*;
    for value in [TupleVariant, Map, Struct, StructVariant] {
        assert!(matches!(
            super::rvalue_ser::tagged_parts(&value, "kind"),
            Err(RSerdeError::Overflow { .. })
        ));
    }
}
