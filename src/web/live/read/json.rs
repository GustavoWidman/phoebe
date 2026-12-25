//! a line that is one JSON object, as pairs in the order it was written

use std::fmt;

use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, SeqAccess, Visitor},
};

/// a JSON value that keeps its keys in order
enum Value {
    Null,
    /// a string, a number or a truth, as text
    Text(String),
    List(Vec<serde_json::Value>),
    Object(Vec<(String, Value)>),
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Any)
    }
}

struct Any;

impl<'de> Visitor<'de> for Any {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Text(value.to_string()))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(Value::Text(value.to_string()))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(Value::Text(value.to_string()))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(Value::Text(value.to_string()))
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(Value::Text(value.to_owned()))
    }

    fn visit_string<E>(self, value: String) -> Result<Value, E> {
        Ok(Value::Text(value))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut list = Vec::new();
        while let Some(value) = seq.next_element()? {
            list.push(value);
        }
        Ok(Value::List(list))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut object = Vec::new();
        while let Some(entry) = map.next_entry()? {
            object.push(entry);
        }
        Ok(Value::Object(object))
    }
}

/// the object's values as text, those of an object within it named
/// `outer.inner`; nulls and empty values are left out
pub fn object(line: &str) -> Option<Vec<(String, String)>> {
    let Ok(Value::Object(object)) = serde_json::from_str(line) else {
        return None;
    };
    let mut pairs = Vec::with_capacity(object.len());
    flatten("", object, &mut pairs);
    Some(pairs)
}

fn flatten(outer: &str, object: Vec<(String, Value)>, pairs: &mut Vec<(String, String)>) {
    for (key, value) in object {
        let key = match outer {
            "" => key,
            outer => format!("{outer}.{key}"),
        };
        match value {
            Value::Null => {}
            Value::Text(text) if text.is_empty() => {}
            Value::Text(text) => pairs.push((key, text)),
            Value::List(list) if list.is_empty() => {}
            Value::List(list) => pairs.push((key, serde_json::Value::Array(list).to_string())),
            Value::Object(object) => flatten(&key, object, pairs),
        }
    }
}
