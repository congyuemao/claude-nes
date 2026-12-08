//! Serde adapter for fixed byte arrays larger than 32 elements.
use serde::{Deserialize, Deserializer, Serializer};

pub fn serialize<S: Serializer, const N: usize>(bytes: &[u8; N], s: S) -> Result<S::Ok, S::Error> {
    s.serialize_bytes(bytes)
}

pub fn deserialize<'de, D: Deserializer<'de>, const N: usize>(d: D) -> Result<[u8; N], D::Error> {
    let bytes = <&[u8]>::deserialize(d)?;
    bytes.try_into().map_err(|_| {
        serde::de::Error::custom(format_args!("expected {N} bytes, got {}", bytes.len()))
    })
}
