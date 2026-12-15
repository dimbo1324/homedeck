//! Arguments of a tool call against the tool's JSON schema. Only the keywords the tools use are
//! understood; anything else in a schema is ignored, never trusted.

use regex::Regex;
use serde_json::Value;

pub fn validate(schema: &Value, value: &Value) -> Result<(), String> {
    check(schema, value, "arguments")
}

fn check(schema: &Value, value: &Value, path: &str) -> Result<(), String> {
    if let Some(kind) = schema["type"].as_str() {
        let fits = match kind {
            "object" => value.is_object(),
            "string" => value.is_string(),
            "boolean" => value.is_boolean(),
            "array" => value.is_array(),
            "integer" => {
                value.is_i64()
                    || value.is_u64()
                    || value.as_f64().is_some_and(|number| number.fract() == 0.0)
            }
            "number" => value.is_number(),
            _ => true,
        };
        if !fits {
            return Err(format!("{path} must be {kind}"));
        }
    }
    if let Some(allowed) = schema["enum"].as_array()
        && !allowed.contains(value)
    {
        let names: Vec<String> = allowed.iter().map(Value::to_string).collect();
        return Err(format!("{path} must be one of {}", names.join(", ")));
    }
    match value {
        Value::String(text) => check_string(schema, text, path),
        Value::Number(number) => {
            let number = number.as_f64().unwrap_or(0.0);
            if schema["minimum"].as_f64().is_some_and(|min| number < min) {
                return Err(format!("{path} is below the minimum {}", schema["minimum"]));
            }
            if schema["maximum"].as_f64().is_some_and(|max| number > max) {
                return Err(format!("{path} is above the maximum {}", schema["maximum"]));
            }
            Ok(())
        }
        Value::Array(items) => {
            if schema["maxItems"]
                .as_u64()
                .is_some_and(|max| items.len() as u64 > max)
            {
                return Err(format!("{path} has more than {} items", schema["maxItems"]));
            }
            for (index, item) in items.iter().enumerate() {
                check(&schema["items"], item, &format!("{path}[{index}]"))?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for name in schema["required"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if !map.contains_key(name) {
                    return Err(format!("{path}.{name} is required"));
                }
            }
            let properties = schema["properties"].as_object();
            for (name, item) in map {
                match properties.and_then(|known| known.get(name)) {
                    Some(sub) => check(sub, item, &format!("{path}.{name}"))?,
                    None if schema["additionalProperties"] == Value::Bool(false) => {
                        return Err(format!("{path}.{name} is not an argument of this tool"));
                    }
                    None => {}
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn check_string(schema: &Value, text: &str, path: &str) -> Result<(), String> {
    let length = text.chars().count() as u64;
    if schema["minLength"].as_u64().is_some_and(|min| length < min) {
        return Err(format!(
            "{path} is shorter than {} characters",
            schema["minLength"]
        ));
    }
    if schema["maxLength"].as_u64().is_some_and(|max| length > max) {
        return Err(format!(
            "{path} is longer than {} characters",
            schema["maxLength"]
        ));
    }
    if let Some(pattern) = schema["pattern"].as_str()
        && Regex::new(pattern).is_ok_and(|regex| !regex.is_match(text))
    {
        return Err(format!("{path} does not match the form {pattern}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "maxLength": 5 },
                "limit": { "type": "integer", "minimum": 1, "maximum": 50 },
                "sort": { "type": "string", "enum": ["newest", "oldest"] },
                "chats": { "type": "array", "items": { "type": "string" }, "maxItems": 2 },
                "ref": { "type": "string", "pattern": "^c:-?[0-9]+:[0-9]+$" }
            },
            "required": ["query"],
            "additionalProperties": false
        })
    }

    #[test]
    fn good_arguments_pass() {
        let good = json!({ "query": "bank", "limit": 20, "sort": "newest", "chats": ["a"], "ref": "c:-1:2" });
        assert_eq!(validate(&schema(), &good), Ok(()));
        assert_eq!(
            validate(&schema(), &json!({ "query": "x", "limit": 20.0 })),
            Ok(())
        );
    }

    #[test]
    fn every_kind_of_mistake_is_named() {
        let cases = [
            (json!("text"), "must be object"),
            (json!({}), "query is required"),
            (json!({ "query": 5 }), "query must be string"),
            (json!({ "query": "toolong" }), "longer than 5"),
            (json!({ "query": "a", "limit": 0 }), "below the minimum"),
            (json!({ "query": "a", "limit": 51 }), "above the maximum"),
            (
                json!({ "query": "a", "limit": 1.5 }),
                "limit must be integer",
            ),
            (json!({ "query": "a", "sort": "random" }), "one of"),
            (
                json!({ "query": "a", "chats": ["a", "b", "c"] }),
                "more than 2 items",
            ),
            (
                json!({ "query": "a", "chats": [1] }),
                "chats[0] must be string",
            ),
            (json!({ "query": "a", "ref": "nope" }), "does not match"),
            (json!({ "query": "a", "extra": 1 }), "not an argument"),
        ];
        for (value, expected) in cases {
            let error = validate(&schema(), &value).unwrap_err();
            assert!(error.contains(expected), "{value}: {error}");
        }
    }
}
