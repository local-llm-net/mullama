//! Structured output generation via JSON Schema
//!
//! This module converts JSON Schema definitions to GBNF grammars for constrained
//! generation, enabling the model to produce output that conforms to a schema.
//!
//! The conversion is done by llama.cpp's own JSON-schema converter
//! (`common/json-schema-to-grammar`), the one llama-server uses for
//! `response_format` and `json_schema`, so the grammar is always one
//! llama.cpp's grammar parser accepts.
//!
//! ## Supported JSON Schema Features
//!
//! Everything llama.cpp's converter supports, including:
//!
//! - **Types**: `object`, `array`, `string`, `number`, `integer`, `boolean`, `null`
//! - **Object properties**: `properties`, `required`, `additionalProperties`
//! - **Arrays**: `items`, `prefixItems`, `minItems`, `maxItems`
//! - **Enums and constants**: `enum`, `const`
//! - **String constraints**: `minLength`, `maxLength`, `pattern`, and the
//!   `date`, `time`, `date-time` and `uuid` formats
//! - **Numeric constraints**: `minimum`, `maximum`, `exclusiveMinimum`, `exclusiveMaximum`
//! - **Combinations**: `oneOf`, `anyOf`, `allOf`
//! - **References**: `$ref` to `#/definitions/...` and `#/$defs/...`
//!
//! ## Unsupported Features
//!
//! - `not`, `patternProperties`
//! - other `format` values are ignored
//!
//! ## Example
//!
//! ```rust,no_run
//! use mullama::structured_output::JsonSchemaConverter;
//! use serde_json::json;
//!
//! let schema = json!({
//!     "type": "object",
//!     "properties": {
//!         "name": { "type": "string" },
//!         "age": { "type": "integer", "minimum": 0 }
//!     },
//!     "required": ["name", "age"]
//! });
//!
//! let grammar = JsonSchemaConverter::convert(&schema).unwrap();
//! ```

use crate::grammar::Grammar;
use crate::MullamaError;
use serde_json::Value;

/// Error types for structured output conversion
#[derive(Debug, Clone)]
pub enum StructuredOutputError {
    /// Schema uses an unsupported feature
    UnsupportedFeature(String),
    /// Schema is invalid or malformed
    InvalidSchema(String),
    /// Grammar compilation failed
    GrammarError(String),
}

impl std::fmt::Display for StructuredOutputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedFeature(msg) => write!(f, "Unsupported schema feature: {}", msg),
            Self::InvalidSchema(msg) => write!(f, "Invalid schema: {}", msg),
            Self::GrammarError(msg) => write!(f, "Grammar error: {}", msg),
        }
    }
}

impl std::error::Error for StructuredOutputError {}

impl From<StructuredOutputError> for MullamaError {
    fn from(e: StructuredOutputError) -> Self {
        MullamaError::GrammarError(e.to_string())
    }
}

/// Converts JSON Schema to GBNF grammar
pub struct JsonSchemaConverter {
    _private: (),
}

impl JsonSchemaConverter {
    pub fn new() -> Self {
        Self { _private: () }
    }

    /// Convert a JSON Schema to a Grammar
    ///
    /// # Arguments
    ///
    /// * `schema` - The JSON Schema to convert
    ///
    /// # Returns
    ///
    /// A Grammar that constrains output to match the schema
    pub fn convert(schema: &Value) -> Result<Grammar, StructuredOutputError> {
        let gbnf = json_schema_to_gbnf(schema)?;
        Grammar::from_gbnf_text(&gbnf)
            .map_err(|e| StructuredOutputError::GrammarError(e.to_string()))
    }

    /// Validate that a schema is supported
    pub fn validate_schema(schema: &Value) -> Result<(), StructuredOutputError> {
        Self::validate_schema_recursive(schema)
    }

    fn validate_schema_recursive(schema: &Value) -> Result<(), StructuredOutputError> {
        let obj = schema.as_object().ok_or_else(|| {
            StructuredOutputError::InvalidSchema("Schema must be an object".into())
        })?;

        for key in obj.keys() {
            match key.as_str() {
                "type"
                | "properties"
                | "required"
                | "additionalProperties"
                | "items"
                | "enum"
                | "minimum"
                | "maximum"
                | "minLength"
                | "maxLength"
                | "description"
                | "title"
                | "default"
                | "examples"
                | "const"
                | "oneOf"
                | "anyOf"
                | "$ref"
                | "pattern"
                | "definitions"
                | "$defs"
                | "minItems"
                | "maxItems" => {}
                "not" => {
                    return Err(StructuredOutputError::UnsupportedFeature(format!(
                        "'{}' is not supported",
                        key
                    )));
                }
                "patternProperties" => {
                    return Err(StructuredOutputError::UnsupportedFeature(
                        "'patternProperties' is not supported".into(),
                    ));
                }
                "format" => {}
                _ => {}
            }
        }

        if let Some(properties) = obj.get("properties") {
            if let Some(props) = properties.as_object() {
                for prop_schema in props.values() {
                    Self::validate_schema_recursive(prop_schema)?;
                }
            }
        }

        if let Some(items) = obj.get("items") {
            Self::validate_schema_recursive(items)?;
        }

        if let Some(one_of) = obj.get("oneOf") {
            if let Some(arr) = one_of.as_array() {
                for sub_schema in arr {
                    Self::validate_schema_recursive(sub_schema)?;
                }
            }
        }

        if let Some(any_of) = obj.get("anyOf") {
            if let Some(arr) = any_of.as_array() {
                for sub_schema in arr {
                    Self::validate_schema_recursive(sub_schema)?;
                }
            }
        }

        if let Some(defs) = obj.get("definitions") {
            if let Some(defs_obj) = defs.as_object() {
                for def_schema in defs_obj.values() {
                    Self::validate_schema_recursive(def_schema)?;
                }
            }
        }

        if let Some(defs) = obj.get("$defs") {
            if let Some(defs_obj) = defs.as_object() {
                for def_schema in defs_obj.values() {
                    Self::validate_schema_recursive(def_schema)?;
                }
            }
        }

        Ok(())
    }
}

impl Default for JsonSchemaConverter {
    fn default() -> Self {
        Self::new()
    }
}

/// Convert a JSON schema to GBNF text with llama.cpp's JSON-schema converter.
///
/// The result is ready to pass to llama.cpp (for example to
/// [`crate::sampling::Sampler::grammar`]) with `root` as the root rule.
pub fn json_schema_to_gbnf(schema: &Value) -> Result<String, StructuredOutputError> {
    use std::ffi::{CStr, CString};

    let schema_json = CString::new(schema.to_string())
        .map_err(|_| StructuredOutputError::InvalidSchema("schema contains a NUL byte".into()))?;
    let mut err: *mut std::os::raw::c_char = std::ptr::null_mut();
    let out = unsafe { crate::sys::mullama_json_schema_to_grammar(schema_json.as_ptr(), &mut err) };
    if out.is_null() {
        let msg = if err.is_null() {
            "unknown error".to_string()
        } else {
            let msg = unsafe { CStr::from_ptr(err) }
                .to_string_lossy()
                .into_owned();
            unsafe { crate::sys::mullama_chat_string_free(err) };
            msg
        };
        return Err(StructuredOutputError::InvalidSchema(msg));
    }
    let gbnf = unsafe { CStr::from_ptr(out) }
        .to_string_lossy()
        .into_owned();
    unsafe { crate::sys::mullama_chat_string_free(out) };
    Ok(gbnf)
}

/// Get a grammar for generic JSON output
pub fn json_grammar() -> Result<Grammar, MullamaError> {
    crate::grammar::presets::json()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_simple_object_schema() {
        let schema = json!({
            "type": "object",
            "properties": {
                "name": { "type": "string" },
                "age": { "type": "integer" }
            },
            "required": ["name"]
        });

        let result = JsonSchemaConverter::convert(&schema);
        assert!(result.is_ok());
    }

    #[test]
    fn test_enum_schema() {
        let schema = json!({
            "type": "string",
            "enum": ["red", "green", "blue"]
        });

        let result = JsonSchemaConverter::convert(&schema);
        assert!(result.is_ok());
    }

    #[test]
    fn test_array_schema() {
        let schema = json!({
            "type": "array",
            "items": { "type": "string" }
        });

        let result = JsonSchemaConverter::convert(&schema);
        assert!(result.is_ok());
    }

    #[test]
    fn test_nested_object() {
        let schema = json!({
            "type": "object",
            "properties": {
                "person": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" }
                    }
                }
            }
        });

        let result = JsonSchemaConverter::convert(&schema);
        assert!(result.is_ok());
    }

    #[test]
    fn test_unsupported_feature_ref() {
        // $ref is now supported when definitions are provided
        let schema = json!({
            "$ref": "#/definitions/Person",
            "definitions": {
                "Person": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" }
                    }
                }
            }
        });

        let result = JsonSchemaConverter::convert(&schema);
        assert!(result.is_ok());
    }

    #[test]
    fn test_ref_not_found() {
        let schema = json!({
            "$ref": "#/definitions/NonExistent"
        });

        let result = JsonSchemaConverter::convert(&schema);
        assert!(result.is_err());
    }

    #[test]
    fn test_oneof_schema() {
        let schema = json!({
            "oneOf": [
                { "type": "string" },
                { "type": "number" }
            ]
        });

        let result = JsonSchemaConverter::convert(&schema);
        assert!(result.is_ok());
    }

    #[test]
    fn test_anyof_schema() {
        let schema = json!({
            "anyOf": [
                { "type": "string" },
                { "type": "integer" }
            ]
        });

        let result = JsonSchemaConverter::convert(&schema);
        assert!(result.is_ok());
    }

    #[test]
    fn test_pattern_string() {
        let schema = json!({
            "type": "string",
            "pattern": "^[0-9]+$"
        });

        let result = JsonSchemaConverter::convert(&schema);
        assert!(result.is_ok());
    }

    #[test]
    fn test_unsupported_not() {
        let schema = json!({
            "not": { "type": "string" }
        });

        let result = JsonSchemaConverter::validate_schema(&schema);
        assert!(result.is_err());
    }

    /// Every schema the OpenAI route is commonly sent must produce a grammar
    /// llama.cpp's own GBNF parser accepts (v0.5.1 produced rule names such
    /// as `root_prop_1`, which llama.cpp rejects, so every request failed).
    #[test]
    fn test_generated_grammars_parse_in_llama_cpp() {
        let schemas = [
            json!({}),
            json!({"type": "object"}),
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string"},
                    "age": {"type": "integer", "minimum": 0}
                },
                "required": ["name", "age"],
                "additionalProperties": false
            }),
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string"},
                    "nickname": {"type": "string"}
                },
                "required": ["name"]
            }),
            json!({"type": "array", "items": {"type": "integer"}, "minItems": 1, "maxItems": 3}),
            json!({"type": "string", "enum": ["red", "green", "blue"]}),
            json!({
                "type": "object",
                "properties": {
                    "person": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string"},
                            "tags": {"type": "array", "items": {"type": "string"}}
                        },
                        "required": ["name", "tags"]
                    }
                },
                "required": ["person"]
            }),
            json!({"type": "string", "minLength": 2, "maxLength": 5}),
            json!({"type": "number"}),
            json!({"type": "boolean"}),
            json!({"type": "string", "pattern": "^[0-9]+$"}),
            json!({"type": "string", "format": "date"}),
            json!({"anyOf": [{"type": "string"}, {"type": "null"}]}),
            json!({"allOf": [
                {"type": "object", "properties": {"a": {"type": "string"}}, "required": ["a"]},
                {"type": "object", "properties": {"b": {"type": "number"}}, "required": ["b"]}
            ]}),
            json!({"const": "fixed_value"}),
        ];
        for schema in &schemas {
            let gbnf =
                json_schema_to_gbnf(schema).unwrap_or_else(|e| panic!("convert {}: {}", schema, e));
            crate::grammar::validate_gbnf(&gbnf).unwrap_or_else(|e| {
                panic!("llama.cpp rejected grammar for {}: {}\n{}", schema, e, gbnf)
            });
            let grammar = JsonSchemaConverter::convert(schema).unwrap();
            assert_eq!(grammar.to_gbnf(), gbnf);
        }
    }

    #[test]
    fn test_property_names_are_literals() {
        let gbnf = json_schema_to_gbnf(&json!({
            "type": "object",
            "properties": {"first_name": {"type": "string"}},
            "required": ["first_name"]
        }))
        .unwrap();
        assert!(gbnf.contains("first_name"), "{}", gbnf);
    }

    #[test]
    fn test_invalid_schema_is_an_error() {
        // Unknown $ref and a type llama.cpp doesn't know.
        assert!(json_schema_to_gbnf(&json!({"$ref": "#/definitions/Missing"})).is_err());
        assert!(JsonSchemaConverter::convert(&json!({"type": "not-a-type"})).is_err());
    }

    #[test]
    fn test_integer_range() {
        let schema = json!({
            "type": "integer",
            "minimum": 1,
            "maximum": 10
        });

        let result = JsonSchemaConverter::convert(&schema);
        assert!(result.is_ok());
    }

    #[test]
    fn test_boolean_schema() {
        let schema = json!({
            "type": "boolean"
        });

        let result = JsonSchemaConverter::convert(&schema);
        assert!(result.is_ok());
    }

    #[test]
    fn test_const_schema() {
        let schema = json!({
            "const": "fixed_value"
        });

        let result = JsonSchemaConverter::convert(&schema);
        assert!(result.is_ok());
    }
}
