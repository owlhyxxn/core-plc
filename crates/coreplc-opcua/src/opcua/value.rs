use super::variant::{BuiltinType, UaDateTime, Variant};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;

type ConvertResult<T> = std::result::Result<T, String>;

pub fn variant_to_json(v: &Variant) -> ConvertResult<Value> {
    Ok(match v {
        Variant::Empty => Value::Null,
        Variant::Boolean(b) => Value::from(u8::from(*b)),
        Variant::SByte(n) => Value::from(*n),
        Variant::Byte(n) => Value::from(*n),
        Variant::Int16(n) => Value::from(*n),
        Variant::UInt16(n) => Value::from(*n),
        Variant::Int32(n) => Value::from(*n),
        Variant::UInt32(n) => Value::from(*n),
        Variant::Int64(n) => Value::from(*n),
        Variant::UInt64(n) => Value::from(*n),
        Variant::Float(n) => finite(n.to_string().parse().unwrap_or(f64::NAN))?,
        Variant::Double(n) => finite(*n)?,
        Variant::String(s) => Value::from(s.as_str()),
        Variant::XmlElement(s) => Value::from(s.as_str()),
        Variant::DateTime(t) => {
            Value::from(DateTime::<Utc>::from(*t).to_rfc3339_opts(SecondsFormat::Millis, true))
        }
        Variant::Guid(g) => Value::from(g.to_string()),
        Variant::ByteString(b) => Value::from(BASE64.encode(b)),
        Variant::NodeId(n) => Value::from(n.to_string()),
        Variant::ExpandedNodeId(n) => Value::from(n.as_str()),
        Variant::StatusCode(s) => Value::from(s.to_string()),
        Variant::QualifiedName(q) => Value::from(q.as_str()),
        Variant::LocalizedText(t) => Value::from(t.as_str()),
        Variant::Nested(inner) => variant_to_json(inner)?,
        Variant::Array(_, values) => {
            Value::Array(values.iter().map(variant_to_json).collect::<ConvertResult<_>>()?)
        }
        Variant::Opaque(ty) => return Err(format!("unsupported data type: {}", ty)),
    })
}

fn finite(n: f64) -> ConvertResult<Value> {
    serde_json::Number::from_f64(n)
        .map(Value::Number)
        .ok_or_else(|| format!("{} cannot be represented in JSON", n))
}

pub fn type_name(v: &Variant) -> Option<String> {
    let scalar = v.builtin_type()?;
    Some(match v {
        Variant::Array(..) => format!("{}[]", scalar),
        _ => scalar.to_string(),
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TargetType {
    pub scalar: BuiltinType,
    pub shape: Shape,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    Scalar,
    Array,
    Any,
}

pub fn json_to_variant(json: &Value, target: TargetType) -> ConvertResult<Variant> {
    match (target.shape, json) {
        (Shape::Array | Shape::Any, Value::Array(items)) => {
            let values = items
                .iter()
                .enumerate()
                .map(|(i, v)| scalar(v, target.scalar).map_err(|e| format!("[{}] {}", i, e)))
                .collect::<ConvertResult<Vec<_>>>()?;
            Ok(Variant::Array(target.scalar, values))
        }
        (Shape::Array, _) => Err(format!("expected an array of {}, got {}", target.scalar, json)),
        _ => scalar(json, target.scalar),
    }
}

fn scalar(json: &Value, ty: BuiltinType) -> ConvertResult<Variant> {
    use BuiltinType as T;
    let mismatch = || format!("{} is not a valid {}", json, ty);

    Ok(match ty {
        T::Boolean => Variant::Boolean(match json {
            Value::Bool(b) => *b,
            _ => match json.as_u64() {
                Some(0) => false,
                Some(1) => true,
                _ => return Err(mismatch()),
            },
        }),
        T::SByte => Variant::SByte(integer(json).ok_or_else(mismatch)?),
        T::Byte => Variant::Byte(integer(json).ok_or_else(mismatch)?),
        T::Int16 => Variant::Int16(integer(json).ok_or_else(mismatch)?),
        T::UInt16 => Variant::UInt16(integer(json).ok_or_else(mismatch)?),
        T::Int32 => Variant::Int32(integer(json).ok_or_else(mismatch)?),
        T::UInt32 => Variant::UInt32(integer(json).ok_or_else(mismatch)?),
        T::Int64 => Variant::Int64(integer(json).ok_or_else(mismatch)?),
        T::UInt64 => Variant::UInt64(integer(json).ok_or_else(mismatch)?),
        T::Float => {
            let n = json.as_f64().ok_or_else(mismatch)? as f32;
            if !n.is_finite() {
                return Err(mismatch());
            }
            Variant::Float(n)
        }
        T::Double => Variant::Double(json.as_f64().ok_or_else(mismatch)?),
        T::String => Variant::String(json.as_str().ok_or_else(mismatch)?.to_string()),
        T::DateTime => {
            let s = json.as_str().ok_or_else(mismatch)?;
            let t = DateTime::parse_from_rfc3339(s).map_err(|_| mismatch())?;
            Variant::DateTime(UaDateTime::from(t.to_utc()))
        }
        T::ByteString => {
            let s = json.as_str().ok_or_else(mismatch)?;
            Variant::ByteString(BASE64.decode(s).map_err(|_| mismatch())?)
        }
        _ => return Err(format!("writing {} is not supported", ty)),
    })
}

fn integer<T: TryFrom<i128>>(json: &Value) -> Option<T> {
    let n = json
        .as_i64()
        .map(i128::from)
        .or_else(|| json.as_u64().map(i128::from))?;
    T::try_from(n).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn to(json: Value, scalar: BuiltinType, shape: Shape) -> ConvertResult<Variant> {
        json_to_variant(&json, TargetType { scalar, shape })
    }

    #[test]
    fn integers_are_range_checked() {
        use BuiltinType as T;
        assert_eq!(to(json!(65535), T::UInt16, Shape::Scalar), Ok(Variant::UInt16(65535)));
        assert!(to(json!(65536), T::UInt16, Shape::Scalar).is_err());
        assert!(to(json!(-1), T::UInt16, Shape::Scalar).is_err());
        assert_eq!(to(json!(-32768), T::Int16, Shape::Scalar), Ok(Variant::Int16(-32768)));
        assert!(to(json!(1.5), T::Int32, Shape::Scalar).is_err());
        assert!(to(json!("1"), T::Int32, Shape::Scalar).is_err());
        assert_eq!(to(json!(u64::MAX), T::UInt64, Shape::Scalar), Ok(Variant::UInt64(u64::MAX)));
        assert!(to(json!(u64::MAX), T::Int64, Shape::Scalar).is_err());
    }

    #[test]
    fn booleans_accept_zero_one_and_bool() {
        use BuiltinType::Boolean;
        assert_eq!(to(json!(1), Boolean, Shape::Scalar), Ok(Variant::Boolean(true)));
        assert_eq!(to(json!(false), Boolean, Shape::Scalar), Ok(Variant::Boolean(false)));
        assert!(to(json!(2), Boolean, Shape::Scalar).is_err());
        assert_eq!(variant_to_json(&Variant::Boolean(true)), Ok(json!(1)));
    }

    #[test]
    fn floats_keep_shortest_form_and_reject_non_finite() {
        use BuiltinType as T;
        assert_eq!(variant_to_json(&Variant::Float(1.1)), Ok(json!(1.1)));
        assert!(variant_to_json(&Variant::Double(f64::NAN)).is_err());
        assert!(variant_to_json(&Variant::Float(f32::INFINITY)).is_err());
        assert_eq!(to(json!(3), T::Double, Shape::Scalar), Ok(Variant::Double(3.0)));
        assert!(to(json!(1e300), T::Float, Shape::Scalar).is_err());
    }

    #[test]
    fn array_shape_must_match_node() {
        use BuiltinType::Int16;
        let v = to(json!([1, 2, 3]), Int16, Shape::Array).unwrap();
        assert_eq!(type_name(&v).as_deref(), Some("Int16[]"));
        assert_eq!(variant_to_json(&v), Ok(json!([1, 2, 3])));
        assert!(to(json!(1), Int16, Shape::Array).is_err());
        assert!(to(json!([1]), Int16, Shape::Scalar).is_err());
        assert!(to(json!([1]), Int16, Shape::Any).is_ok());
        assert!(to(json!(1), Int16, Shape::Any).is_ok());
        let e = to(json!([1, 99999]), Int16, Shape::Array).unwrap_err();
        assert!(e.starts_with("[1]"), "{e}");
    }

    #[test]
    fn text_types_round_trip() {
        use BuiltinType as T;
        for (ty, v) in [
            (T::String, json!("라인1")),
            (T::ByteString, json!("AQID")),
            (T::DateTime, json!("2026-02-11T07:55:00.000Z")),
        ] {
            let variant = to(v.clone(), ty, Shape::Scalar).unwrap();
            assert_eq!(variant_to_json(&variant), Ok(v));
        }
    }
}
