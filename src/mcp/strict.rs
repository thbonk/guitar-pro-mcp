//
//   strict.rs
//   guitar_pro_mcp::mcp::strict
//
//   Created by Thomas Bonk on 2026-12-27.
//   Copyright 2026 Thomas Bonk <thomas@meandmymac.de>
//
//   Licensed under the Apache License, Version 2.0 (the "License");
//   you may not use this file except in compliance with the License.
//   You may obtain a copy of the License at
//
//       http://www.apache.org/licenses/LICENSE-2.0
//
//   Unless required by applicable law or agreed to in writing, software
//   distributed under the License is distributed on an "AS IS" BASIS,
//   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
//   See the License for the specific language governing permissions and
//   limitations under the License.
//

//! Parameters whose errors name the place of the wrong value.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::de::Error;
use serde::{Deserialize, Deserializer};

/// Deserializes like `T`, but puts the path of a wrong value into the message, such as
/// `measures[0].beats[2].duration`.
#[derive(Debug)]
pub(crate) struct Strict<T>(pub(crate) T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Strict<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        serde_path_to_error::deserialize(deserializer)
            .map(Self)
            .map_err(|error| match error.path().to_string().as_str() {
                "." => D::Error::custom(error.inner()),
                path => D::Error::custom(format!("{path}: {}", error.inner())),
            })
    }
}

impl<T: JsonSchema> JsonSchema for Strict<T> {
    fn inline_schema() -> bool {
        T::inline_schema()
    }

    fn schema_name() -> Cow<'static, str> {
        T::schema_name()
    }

    fn schema_id() -> Cow<'static, str> {
        T::schema_id()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        T::json_schema(generator)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    #[expect(dead_code, reason = "only the messages matter")]
    struct Inner {
        duration: u8,
        dots: Option<u8>,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    #[expect(dead_code, reason = "only the messages matter")]
    struct Outer {
        song: String,
        beats: Vec<Inner>,
    }

    fn error(value: serde_json::Value) -> String {
        serde_json::from_value::<Strict<Outer>>(value)
            .unwrap_err()
            .to_string()
    }

    #[test]
    fn names_the_place_of_an_error() {
        assert_eq!(
            error(json!({"song": "s", "beats": [{"duration": 4}, {"duration": "quarter"}]})),
            "beats[1].duration: invalid type: string \"quarter\", expected u8"
        );
        assert_eq!(
            error(json!({"song": "s", "beats": [{"duration": 4, "dot": 1}]})),
            "beats[0].dot: unknown field `dot`, expected `duration` or `dots`"
        );
        assert_eq!(error(json!({"song": "s"})), "missing field `beats`");
    }
}
