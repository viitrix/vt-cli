//! Common helper functions for API types

use serde::de::{self, Visitor};
use serde::Deserializer;
use std::fmt;

/// Default page number for list requests
pub fn default_page() -> u32 {
    1
}

/// Default page size for list requests
pub fn default_page_size() -> u32 {
    10
}

/// Deserialize an i64 that proto3 JSON may encode as a string.
/// Proto3 encodes int64/uint64/sint64 as strings in JSON.
pub fn deserialize_i64_flex<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<i64, D::Error> {
    struct I64Flex;
    impl<'de> Visitor<'de> for I64Flex {
        type Value = i64;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("an integer or a string containing an integer")
        }
        fn visit_i64<E: de::Error>(self, v: i64) -> std::result::Result<i64, E> {
            Ok(v)
        }
        fn visit_u64<E: de::Error>(self, v: u64) -> std::result::Result<i64, E> {
            Ok(v as i64)
        }
        fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<i64, E> {
            v.parse().map_err(de::Error::custom)
        }
    }
    d.deserialize_any(I64Flex)
}
