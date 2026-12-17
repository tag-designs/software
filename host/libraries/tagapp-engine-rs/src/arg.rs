//! Required arguments of a page command or query, read with a named error.
//!
//! The page sends each command's arguments as a JSON object. A handler that
//! needs one reads it here: a missing argument, or one of the wrong type,
//! is an [`ArgError`] that names it, which the application logs as a warning
//! against the command and then drops the command. Before this, a wrong name
//! on either side read as `""`, `false` or `0` and the command quietly did the
//! wrong thing.
//!
//! Only *required* arguments belong here. An argument the page may leave out
//! on purpose (a query's optional time, one of `set_endurance`'s two fields)
//! stays an `args.get(..)` with its documented default.
//!
//! ```
//! use serde_json::json;
//! use tagapp_engine::arg;
//!
//! let args = json!({ "path": "/tmp/log.txt", "on": true });
//! assert_eq!(arg::string(&args, "path"), Ok("/tmp/log.txt"));
//! assert_eq!(arg::boolean(&args, "on"), Ok(true));
//! let e = arg::number(&args, "hours").unwrap_err();
//! assert_eq!(e.to_string(), "argument \"hours\" is missing (expected a number)");
//! let e = arg::string(&args, "on").unwrap_err();
//! assert_eq!(e.to_string(), "argument \"on\" is a boolean (expected a string)");
//! ```

use std::fmt;

use serde_json::{Map, Value};

/// A required argument that was missing, or not of the type the handler reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgError {
    /// The argument's name in the page's JSON object.
    pub key: String,
    /// The JSON type the handler reads, as "a string", "a number", ...
    pub expected: &'static str,
    /// What was there: "missing" when the key was absent or `null`, else the
    /// JSON type found, as "is a boolean".
    pub found: &'static str,
}

impl fmt::Display for ArgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "argument \"{}\" {} (expected {})",
            self.key, self.found, self.expected
        )
    }
}

impl std::error::Error for ArgError {}

/// The argument `key`, or an [`ArgError`] naming what was there instead.
///
/// `args` that is not an object has no arguments, so every key is missing.
/// A `null` value counts as missing: it is what `NaN` and `undefined` become
/// on the way from the page.
///
/// # Errors
///
/// [`ArgError`] when `key` is absent or `null`, or when `read` rejects it.
fn read<'a, T>(
    args: &'a Value,
    key: &str,
    expected: &'static str,
    read: impl FnOnce(&'a Value) -> Option<T>,
) -> Result<T, ArgError> {
    let error = |found| ArgError {
        key: key.to_owned(),
        expected,
        found,
    };
    match args.get(key) {
        None | Some(Value::Null) => Err(error("is missing")),
        Some(v) => read(v).ok_or_else(|| error(kind(v))),
    }
}

/// "is a string" and so on, for the JSON type of `v`.
fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "is missing",
        Value::Bool(_) => "is a boolean",
        Value::Number(_) => "is a number",
        Value::String(_) => "is a string",
        Value::Array(_) => "is an array",
        Value::Object(_) => "is an object",
    }
}

/// A required string argument.
///
/// # Errors
///
/// [`ArgError`] when `key` is missing or not a string.
pub fn string<'a>(args: &'a Value, key: &str) -> Result<&'a str, ArgError> {
    read(args, key, "a string", Value::as_str)
}

/// A required boolean argument.
///
/// # Errors
///
/// [`ArgError`] when `key` is missing or not a boolean.
pub fn boolean(args: &Value, key: &str) -> Result<bool, ArgError> {
    read(args, key, "a boolean", Value::as_bool)
}

/// A required number argument, as `f64`. JSON cannot carry `NaN` or an
/// infinity, so the value is always finite.
///
/// # Errors
///
/// [`ArgError`] when `key` is missing or not a number.
pub fn number(args: &Value, key: &str) -> Result<f64, ArgError> {
    read(args, key, "a number", Value::as_f64)
}

/// A required array argument.
///
/// # Errors
///
/// [`ArgError`] when `key` is missing or not an array.
pub fn array<'a>(args: &'a Value, key: &str) -> Result<&'a Vec<Value>, ArgError> {
    read(args, key, "an array", Value::as_array)
}

/// A required object argument.
///
/// # Errors
///
/// [`ArgError`] when `key` is missing or not an object.
pub fn object<'a>(args: &'a Value, key: &str) -> Result<&'a Map<String, Value>, ArgError> {
    read(args, key, "an object", Value::as_object)
}

/// A required argument of any type but `null`, for a handler that accepts
/// several (a form field's value is a number, a boolean or a date string).
///
/// # Errors
///
/// [`ArgError`] when `key` is missing or `null`.
pub fn value<'a>(args: &'a Value, key: &str) -> Result<&'a Value, ArgError> {
    read(args, key, "a value", Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Each reader returns the value, or an error naming the key and what
    /// was there.
    #[test]
    fn reads_and_names_errors() {
        let args = json!({ "s": "x", "b": false, "n": 2.5, "a": [1], "o": {}, "z": null });
        assert_eq!(string(&args, "s"), Ok("x"));
        assert_eq!(boolean(&args, "b"), Ok(false));
        assert_eq!(number(&args, "n"), Ok(2.5));
        assert_eq!(array(&args, "a").map(Vec::len), Ok(1));
        assert!(object(&args, "o").is_ok());
        assert_eq!(value(&args, "b"), Ok(&json!(false)));

        let e = number(&args, "s").unwrap_err();
        assert_eq!(
            (e.key.as_str(), e.found, e.expected),
            ("s", "is a string", "a number")
        );
        assert_eq!(string(&args, "z").unwrap_err().found, "is missing");
        assert_eq!(value(&args, "absent").unwrap_err().found, "is missing");
        assert_eq!(string(&json!([]), "s").unwrap_err().found, "is missing");
    }
}
