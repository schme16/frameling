//! JSON out, the way JavaScript's `JSON.stringify` writes it.
//!
//! The file promises that the drawing that comes back is the drawing that was saved, to the last decimal place, and
//! today's Frameling (and every older one) reads what we write. serde_json's own number printing differs from
//! JavaScript's in small ways (`3.0` against `3`, `1e21` against `1e+21`, `-0.0` against `0`), so numbers go through
//! ryu-js, which prints the shortest digits that read back as the same number, in JavaScript's own layout.

use serde::Serialize;
use serde_json::ser::{CompactFormatter, Formatter, PrettyFormatter};
use std::io;

/// Writes floats as JavaScript does; everything else as serde_json's compact or pretty formatter does.
pub struct JsFormatter<F> {
    inner: F,
}

fn write_js_f64<W: ?Sized + io::Write>(w: &mut W, v: f64) -> io::Result<()> {
    if !v.is_finite() {
        // JSON.stringify writes NaN and the infinities as null.
        return w.write_all(b"null");
    }
    if v == 0.0 {
        // -0 too: JSON.stringify(-0) is "0".
        return w.write_all(b"0");
    }
    let mut buf = ryu_js::Buffer::new();
    w.write_all(buf.format_finite(v).as_bytes())
}

macro_rules! forward {
    ($($name:ident($($arg:ident: $ty:ty),*);)*) => {
        $(fn $name<W: ?Sized + io::Write>(&mut self, w: &mut W $(, $arg: $ty)*) -> io::Result<()> { self.inner.$name(w $(, $arg)*) })*
    };
}

impl<F: Formatter> Formatter for JsFormatter<F> {
    fn write_f64<W: ?Sized + io::Write>(&mut self, w: &mut W, v: f64) -> io::Result<()> {
        write_js_f64(w, v)
    }
    fn write_f32<W: ?Sized + io::Write>(&mut self, w: &mut W, v: f32) -> io::Result<()> {
        write_js_f64(w, v as f64)
    }
    forward! {
        begin_array();
        end_array();
        begin_array_value(first: bool);
        end_array_value();
        begin_object();
        end_object();
        begin_object_key(first: bool);
        end_object_key();
        begin_object_value();
        end_object_value();
    }
}

/// `JSON.stringify(value)`.
pub fn to_vec<T: Serialize + ?Sized>(value: &T) -> serde_json::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(4096);
    let mut ser = serde_json::Serializer::with_formatter(&mut out, JsFormatter { inner: CompactFormatter });
    value.serialize(&mut ser)?;
    Ok(out)
}

/// `JSON.stringify(value, null, 2)`, as the manifest is written.
pub fn to_vec_pretty<T: Serialize + ?Sized>(value: &T) -> serde_json::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(512);
    let mut ser = serde_json::Serializer::with_formatter(&mut out, JsFormatter { inner: PrettyFormatter::with_indent(b"  ") });
    value.serialize(&mut ser)?;
    Ok(out)
}

pub fn to_string<T: Serialize + ?Sized>(value: &T) -> serde_json::Result<String> {
    // The formatter only ever writes valid UTF-8.
    to_vec(value).map(|v| String::from_utf8(v).expect("JSON is UTF-8"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_print_as_javascript_prints_them() {
        let cases: &[(f64, &str)] = &[
            (3.0, "3"),
            (-0.0, "0"),
            (0.1 + 0.2, "0.30000000000000004"),
            (1e21, "1e+21"),
            (1e20, "100000000000000000000"),
            (1e-7, "1e-7"),
            (0.000001, "0.000001"),
            (123.456, "123.456"),
            (-1.5, "-1.5"),
            (5e-324, "5e-324"),
            (f64::NAN, "null"),
        ];
        for &(v, want) in cases {
            assert_eq!(to_string(&v).unwrap(), want, "{v:?}");
        }
    }

    #[test]
    fn objects_and_arrays_are_compact() {
        let v = json!({"a": [1, 2.5, "x"], "b": null, "c": {"d": true}});
        assert_eq!(to_string(&v).unwrap(), r#"{"a":[1,2.5,"x"],"b":null,"c":{"d":true}}"#);
    }

    #[test]
    fn pretty_matches_two_space_indent() {
        let v = json!({"format": "frameling", "version": 5});
        assert_eq!(String::from_utf8(to_vec_pretty(&v).unwrap()).unwrap(), "{\n  \"format\": \"frameling\",\n  \"version\": 5\n}");
    }

    #[test]
    fn strings_escape_as_javascript_does() {
        // JSON.stringify leaves non-ASCII as is and escapes control characters as \uXXXX or the short forms.
        let v = json!("a\"b\\c\n\t\u{1}é😀");
        assert_eq!(to_string(&v).unwrap(), "\"a\\\"b\\\\c\\n\\t\\u0001é😀\"");
    }
}
