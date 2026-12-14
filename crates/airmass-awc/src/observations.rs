//! Serde field helpers tolerating mixed numeric/text AWC JSON encodings.

use alloc::string::{String, ToString};

use serde::{Deserialize, Deserializer};

#[derive(Deserialize)]
#[serde(untagged)]
enum Field<T> {
    Number(T),
    Text(String),
}

pub(crate) fn wind_direction<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u16>, D::Error> {
    match Option::<Field<u16>>::deserialize(d)? {
        None => Ok(None),
        Some(Field::Number(v)) => Ok(Some(v)),
        Some(Field::Text(s)) if s == "VRB" => Ok(None),
        Some(Field::Text(s)) => s.parse().map(Some).map_err(serde::de::Error::custom),
    }
}

pub(crate) fn visibility<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Option::<Field<f64>>::deserialize(d)?.map(|v| match v {
        Field::Number(n) => n.to_string(),
        Field::Text(s) => s,
    }))
}
