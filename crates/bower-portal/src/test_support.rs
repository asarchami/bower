//! Shared test helpers for the portal backend.

use std::collections::HashMap;

use zbus::zvariant::OwnedValue;

/// Remove one result key and decode it.
pub fn take<T>(map: &mut HashMap<String, OwnedValue>, key: &str) -> T
where
    T: TryFrom<OwnedValue>,
    T::Error: std::fmt::Debug,
{
    let value = map.remove(key).expect("result key is present");
    T::try_from(value).unwrap()
}
