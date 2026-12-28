use super::binary::{Reader, Writer};
use super::node_id::{Guid, NodeId};
use super::status::StatusCode;
use crate::error::Result;
use chrono::{DateTime, Utc};
use std::fmt;

macro_rules! builtin_types {
    ($($name:ident = $id:literal),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum BuiltinType { $($name = $id),* }

        impl BuiltinType {
            pub fn from_id(id: u32) -> Option<Self> {
                match id {
                    $($id => Some(Self::$name),)*
                    _ => None,
                }
            }
        }
    };
}

builtin_types! {
    Boolean = 1, SByte = 2, Byte = 3, Int16 = 4, UInt16 = 5, Int32 = 6, UInt32 = 7, Int64 = 8, UInt64 = 9,
    Float = 10, Double = 11, String = 12, DateTime = 13, Guid = 14, ByteString = 15, XmlElement = 16,
    NodeId = 17, ExpandedNodeId = 18, StatusCode = 19, QualifiedName = 20, LocalizedText = 21,
    ExtensionObject = 22, DataValue = 23, Variant = 24, DiagnosticInfo = 25,
}

impl fmt::Display for BuiltinType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Variant {
    Empty,
    Boolean(bool),
    SByte(i8),
    Byte(u8),
    Int16(i16),
    UInt16(u16),
    Int32(i32),
    UInt32(u32),
    Int64(i64),
    UInt64(u64),
    Float(f32),
    Double(f64),
    String(String),
    DateTime(UaDateTime),
    Guid(Guid),
    ByteString(Vec<u8>),
    XmlElement(String),
    NodeId(NodeId),
    ExpandedNodeId(String),
    StatusCode(StatusCode),
    QualifiedName(String),
    LocalizedText(String),
    Nested(Box<Variant>),
    Opaque(BuiltinType),
    Array(BuiltinType, Vec<Variant>),
}

impl Variant {
    pub fn builtin_type(&self) -> Option<BuiltinType> {
        use BuiltinType as T;
        Some(match self {
            Variant::Empty => return None,
            Variant::Boolean(_) => T::Boolean,
            Variant::SByte(_) => T::SByte,
            Variant::Byte(_) => T::Byte,
            Variant::Int16(_) => T::Int16,
            Variant::UInt16(_) => T::UInt16,
            Variant::Int32(_) => T::Int32,
            Variant::UInt32(_) => T::UInt32,
            Variant::Int64(_) => T::Int64,
            Variant::UInt64(_) => T::UInt64,
            Variant::Float(_) => T::Float,
            Variant::Double(_) => T::Double,
            Variant::String(_) => T::String,
            Variant::DateTime(_) => T::DateTime,
            Variant::Guid(_) => T::Guid,
            Variant::ByteString(_) => T::ByteString,
            Variant::XmlElement(_) => T::XmlElement,
            Variant::NodeId(_) => T::NodeId,
            Variant::ExpandedNodeId(_) => T::ExpandedNodeId,
            Variant::StatusCode(_) => T::StatusCode,
            Variant::QualifiedName(_) => T::QualifiedName,
            Variant::LocalizedText(_) => T::LocalizedText,
            Variant::Nested(_) => T::Variant,
            Variant::Opaque(ty) | Variant::Array(ty, _) => *ty,
        })
    }

    pub fn write(&self, w: &mut Writer) {
        let ty = self.builtin_type().map_or(0, |t| t as u8);
        match self {
            Variant::Array(_, values) => {
                w.u8(ty | 0x80);
                w.array(values, |w, v| v.write_scalar(w));
            }
            _ => {
                w.u8(ty);
                self.write_scalar(w);
            }
        }
    }

    fn write_scalar(&self, w: &mut Writer) {
        match self {
            Variant::Boolean(v) => w.bool(*v),
            Variant::SByte(v) => w.bytes(&v.to_le_bytes()),
            Variant::Byte(v) => w.u8(*v),
            Variant::Int16(v) => w.bytes(&v.to_le_bytes()),
            Variant::UInt16(v) => w.u16(*v),
            Variant::Int32(v) => w.i32(*v),
            Variant::UInt32(v) => w.u32(*v),
            Variant::Int64(v) => w.i64(*v),
            Variant::UInt64(v) => w.bytes(&v.to_le_bytes()),
            Variant::Float(v) => w.bytes(&v.to_le_bytes()),
            Variant::Double(v) => w.f64(*v),
            Variant::String(v) => w.string(v),
            Variant::DateTime(v) => w.i64(v.0),
            Variant::ByteString(v) => w.byte_string(Some(v)),
            Variant::Empty => {}
            other => unreachable!("writing {:?} is not supported", other.builtin_type()),
        }
    }

    pub fn read(r: &mut Reader) -> Result<Self> {
        r.nested(|r| {
            let encoding = r.u8()?;
            let id = encoding & 0x3F;
            if id == 0 {
                return Ok(Variant::Empty);
            }
            let ty = match id {
                26..=31 => BuiltinType::ByteString,
                _ => match BuiltinType::from_id(id.into()) {
                    Some(ty) => ty,
                    None => return r.invalid(format_args!("unknown data type {}", id)),
                },
            };
            if encoding & 0x80 == 0 {
                return Self::read_scalar(r, ty);
            }
            let values = r.array(|r| Self::read_scalar(r, ty))?;
            if encoding & 0x40 != 0 {
                r.array(|r| r.i32())?;
            }
            Ok(Variant::Array(ty, values))
        })
    }

    fn read_scalar(r: &mut Reader, ty: BuiltinType) -> Result<Self> {
        use BuiltinType as T;
        Ok(match ty {
            T::Boolean => Variant::Boolean(r.bool()?),
            T::SByte => Variant::SByte(r.i8()?),
            T::Byte => Variant::Byte(r.u8()?),
            T::Int16 => Variant::Int16(r.i16()?),
            T::UInt16 => Variant::UInt16(r.u16()?),
            T::Int32 => Variant::Int32(r.i32()?),
            T::UInt32 => Variant::UInt32(r.u32()?),
            T::Int64 => Variant::Int64(r.i64()?),
            T::UInt64 => Variant::UInt64(r.u64()?),
            T::Float => Variant::Float(r.f32()?),
            T::Double => Variant::Double(r.f64()?),
            T::String => Variant::String(r.string()?),
            T::DateTime => Variant::DateTime(UaDateTime(r.i64()?)),
            T::Guid => Variant::Guid(Guid(r.fixed()?)),
            T::ByteString => Variant::ByteString(r.byte_string()?),
            T::XmlElement => Variant::XmlElement(r.string()?),
            T::NodeId => Variant::NodeId(NodeId::read(r)?),
            T::ExpandedNodeId => Variant::ExpandedNodeId(NodeId::read_expanded(r)?),
            T::StatusCode => Variant::StatusCode(StatusCode(r.u32()?)),
            T::QualifiedName => {
                let namespace = r.u16()?;
                Variant::QualifiedName(format!("{}:{}", namespace, r.string()?))
            }
            T::LocalizedText => Variant::LocalizedText(read_localized_text(r)?),
            T::Variant => Variant::Nested(Box::new(Variant::read(r)?)),
            T::ExtensionObject => {
                skip_extension_object(r)?;
                Variant::Opaque(ty)
            }
            T::DataValue => {
                r.nested(DataValue::read)?;
                Variant::Opaque(ty)
            }
            T::DiagnosticInfo => {
                skip_diagnostic_info(r)?;
                Variant::Opaque(ty)
            }
        })
    }
}

pub fn read_localized_text(r: &mut Reader) -> Result<String> {
    let mask = r.u8()?;
    if mask & 0x01 != 0 {
        r.string()?;
    }
    if mask & 0x02 != 0 {
        return r.string();
    }
    Ok(String::new())
}

pub fn skip_extension_object(r: &mut Reader) -> Result<()> {
    NodeId::read(r)?;
    match r.u8()? {
        0 => {}
        1 | 2 => {
            r.byte_string()?;
        }
        other => return r.invalid(format_args!("unknown ExtensionObject encoding {}", other)),
    }
    Ok(())
}

pub fn skip_diagnostic_info(r: &mut Reader) -> Result<()> {
    r.nested(|r| {
        let mask = r.u8()?;
        for flag in [0x01, 0x02, 0x08, 0x04] {
            if mask & flag != 0 {
                r.i32()?;
            }
        }
        if mask & 0x10 != 0 {
            r.string()?;
        }
        if mask & 0x20 != 0 {
            r.u32()?;
        }
        if mask & 0x40 != 0 {
            skip_diagnostic_info(r)?;
        }
        Ok(())
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct DataValue {
    pub value: Variant,
    pub status: StatusCode,
    pub source_timestamp: Option<UaDateTime>,
}

impl DataValue {
    pub fn read(r: &mut Reader) -> Result<Self> {
        let mask = r.u8()?;
        let value = if mask & 0x01 != 0 { Variant::read(r)? } else { Variant::Empty };
        let status = if mask & 0x02 != 0 { StatusCode(r.u32()?) } else { StatusCode::GOOD };
        let source_timestamp = if mask & 0x04 != 0 { Some(UaDateTime(r.i64()?)) } else { None };
        if mask & 0x10 != 0 {
            r.u16()?;
        }
        if mask & 0x08 != 0 {
            r.i64()?;
        }
        if mask & 0x20 != 0 {
            r.u16()?;
        }
        Ok(Self {
            value,
            status,
            source_timestamp: source_timestamp.filter(|t| t.0 > 0),
        })
    }

    pub fn write_value_only(value: &Variant, w: &mut Writer) {
        w.u8(0x01);
        value.write(w);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UaDateTime(pub i64);

const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;
const TICKS_PER_SECOND: i64 = 10_000_000;

impl From<DateTime<Utc>> for UaDateTime {
    fn from(t: DateTime<Utc>) -> Self {
        let ticks = i128::from(t.timestamp()) * i128::from(TICKS_PER_SECOND)
            + i128::from(t.timestamp_subsec_nanos() / 100)
            + i128::from(UNIX_EPOCH_TICKS);
        Self(ticks.clamp(0, i64::MAX.into()) as i64)
    }
}

impl From<UaDateTime> for DateTime<Utc> {
    fn from(t: UaDateTime) -> Self {
        let ticks = t.0.saturating_sub(UNIX_EPOCH_TICKS);
        DateTime::from_timestamp(
            ticks.div_euclid(TICKS_PER_SECOND),
            ticks.rem_euclid(TICKS_PER_SECOND) as u32 * 100,
        )
        .unwrap_or(DateTime::<Utc>::UNIX_EPOCH)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(v: &Variant) -> Vec<u8> {
        let mut w = Writer::new();
        v.write(&mut w);
        w.buf
    }

    #[test]
    fn writable_types_round_trip() {
        use BuiltinType as T;
        for v in [
            Variant::Empty,
            Variant::Boolean(true),
            Variant::SByte(-1),
            Variant::Byte(200),
            Variant::Int16(-300),
            Variant::UInt16(65535),
            Variant::Int32(i32::MIN),
            Variant::UInt32(u32::MAX),
            Variant::Int64(i64::MIN),
            Variant::UInt64(u64::MAX),
            Variant::Float(-6.5),
            Variant::Double(1e300),
            Variant::String("라인".into()),
            Variant::DateTime(UaDateTime(UNIX_EPOCH_TICKS)),
            Variant::ByteString(vec![0, 255]),
            Variant::Array(T::Int16, vec![Variant::Int16(1), Variant::Int16(-1)]),
            Variant::Array(T::String, vec![]),
        ] {
            let data = encode(&v);
            let mut r = Reader::new(&data);
            assert_eq!(Variant::read(&mut r).unwrap(), v);
            assert!(r.rest().is_empty());
        }
        assert_eq!(encode(&Variant::Float(-6.5)), [10, 0x00, 0x00, 0xD0, 0xC0]);
        assert_eq!(encode(&Variant::Boolean(true)), [1, 1]);
    }

    #[test]
    fn data_value_field_order() {
        let mut w = Writer::new();
        w.u8(0x3F);
        Variant::UInt16(7).write(&mut w);
        w.u32(0x4000_0000);
        w.i64(UNIX_EPOCH_TICKS + 1);
        w.u16(1);
        w.i64(2);
        w.u16(3);
        let mut r = Reader::new(&w.buf);
        let v = DataValue::read(&mut r).unwrap();
        assert!(r.rest().is_empty());
        assert_eq!(v.value, Variant::UInt16(7));
        assert_eq!(v.status, StatusCode(0x4000_0000));
        assert_eq!(v.source_timestamp, Some(UaDateTime(UNIX_EPOCH_TICKS + 1)));
    }

    #[test]
    fn read_only_types_are_decoded_in_full() {
        let ext = [1, 0, 1, 0, 0x01, 2, 0, 0, 0, 9, 9];
        let diag = [0x7F, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 1, 0, 0, 0, b'x', 5, 0, 0, 0, 0x00];
        for (ty, item) in [
            (22u8, &ext[..]),
            (25, &diag[..]),
            (21, &[0x03, 1, 0, 0, 0, b'k', 1, 0, 0, 0, b'v'][..]),
            (20, &[1, 0, 1, 0, 0, 0, b'q'][..]),
            (24, &[5, 7, 0][..]),
            (23, &[0x01, 5, 7, 0][..]),
        ] {
            let data = [&[ty | 0x80, 2, 0, 0, 0][..], item, item].concat();
            let mut r = Reader::new(&data);
            match Variant::read(&mut r).unwrap() {
                Variant::Array(_, items) => assert_eq!(items.len(), 2),
                other => panic!("{other:?}"),
            }
            assert!(r.rest().is_empty(), "type {ty}");
        }
    }

    #[test]
    fn deep_nesting_is_rejected() {
        let data = vec![24u8; 100_000];
        assert!(Variant::read(&mut Reader::new(&data)).is_err());
        let data = vec![0x40u8; 100_000];
        assert!(skip_diagnostic_info(&mut Reader::new(&data)).is_err());
        let data = [0x01u8, 23].repeat(50_000);
        assert!(DataValue::read(&mut Reader::new(&data)).is_err());
    }

    #[test]
    fn date_time_conversion_and_range() {
        let t: DateTime<Utc> = "2026-02-11T07:55:30.1234567Z".parse().unwrap();
        assert_eq!(DateTime::from(UaDateTime::from(t)), t);
        let before: DateTime<Utc> = "1960-05-05T00:00:00.5Z".parse().unwrap();
        assert_eq!(DateTime::from(UaDateTime::from(before)), before);
        assert_eq!(UaDateTime::from("1500-01-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap()).0, 0);
        let _ = DateTime::<Utc>::from(UaDateTime(i64::MAX));
        let _ = DateTime::<Utc>::from(UaDateTime(i64::MIN));
    }
}
