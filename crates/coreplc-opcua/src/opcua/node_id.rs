use super::binary::{Reader, Writer};
use crate::error::Result;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeId {
    pub namespace: u16,
    pub identifier: Identifier,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Identifier {
    Numeric(u32),
    String(String),
    Guid(Guid),
    Opaque(Vec<u8>),
}

impl NodeId {
    pub const fn standard(id: u32) -> Self {
        Self {
            namespace: 0,
            identifier: Identifier::Numeric(id),
        }
    }

    pub const NULL: Self = Self::standard(0);

    pub fn write(&self, w: &mut Writer) {
        match &self.identifier {
            Identifier::Numeric(n) => match (self.namespace, *n) {
                (0, n @ 0..=0xFF) => {
                    w.u8(0x00);
                    w.u8(n as u8);
                }
                (ns @ 0..=0xFF, n @ 0..=0xFFFF) => {
                    w.u8(0x01);
                    w.u8(ns as u8);
                    w.u16(n as u16);
                }
                (ns, n) => {
                    w.u8(0x02);
                    w.u16(ns);
                    w.u32(n);
                }
            },
            Identifier::String(s) => {
                w.u8(0x03);
                w.u16(self.namespace);
                w.string(s);
            }
            Identifier::Guid(g) => {
                w.u8(0x04);
                w.u16(self.namespace);
                w.bytes(&g.0);
            }
            Identifier::Opaque(b) => {
                w.u8(0x05);
                w.u16(self.namespace);
                w.byte_string(Some(b));
            }
        }
    }

    pub fn read(r: &mut Reader) -> Result<Self> {
        let encoding = r.u8()?;
        Self::read_body(r, encoding)
    }

    fn read_body(r: &mut Reader, encoding: u8) -> Result<Self> {
        let (namespace, identifier) = match encoding {
            0x00 => (0, Identifier::Numeric(r.u8()?.into())),
            0x01 => (r.u8()?.into(), Identifier::Numeric(r.u16()?.into())),
            0x02 => (r.u16()?, Identifier::Numeric(r.u32()?)),
            0x03 => (r.u16()?, Identifier::String(r.string()?)),
            0x04 => (r.u16()?, Identifier::Guid(Guid(r.fixed()?))),
            0x05 => (r.u16()?, Identifier::Opaque(r.byte_string()?)),
            other => return r.invalid(format_args!("unknown NodeId encoding 0x{:02X}", other)),
        };
        Ok(Self { namespace, identifier })
    }

    pub fn read_expanded(r: &mut Reader) -> Result<String> {
        let encoding = r.u8()?;
        let node_id = Self::read_body(r, encoding & 0x3F)?;
        let mut text = node_id.to_string();
        if encoding & 0x80 != 0 {
            text = format!("nsu={};{}", r.string()?, node_id.identifier);
        }
        if encoding & 0x40 != 0 {
            text = format!("svr={};{}", r.u32()?, text);
        }
        Ok(text)
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.namespace != 0 {
            write!(f, "ns={};", self.namespace)?;
        }
        self.identifier.fmt(f)
    }
}

impl fmt::Display for Identifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Identifier::Numeric(n) => write!(f, "i={}", n),
            Identifier::String(s) => write!(f, "s={}", s),
            Identifier::Guid(g) => write!(f, "g={}", g),
            Identifier::Opaque(b) => write!(f, "b={}", BASE64.encode(b)),
        }
    }
}

impl FromStr for NodeId {
    type Err = ();

    fn from_str(s: &str) -> std::result::Result<Self, ()> {
        let (namespace, rest) = match s.strip_prefix("ns=") {
            Some(rest) => {
                let (ns, rest) = rest.split_once(';').ok_or(())?;
                (ns.parse().map_err(|_| ())?, rest)
            }
            None => (0, s),
        };
        let (kind, value) = rest.split_once('=').ok_or(())?;
        let identifier = match kind {
            "i" => Identifier::Numeric(value.parse().map_err(|_| ())?),
            "s" if !value.is_empty() => Identifier::String(value.to_string()),
            "g" => Identifier::Guid(value.parse()?),
            "b" => Identifier::Opaque(BASE64.decode(value).map_err(|_| ())?),
            _ => return Err(()),
        };
        Ok(Self { namespace, identifier })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guid(pub [u8; 16]);

const GUID_ORDER: [usize; 16] = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, &at) in GUID_ORDER.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                f.write_str("-")?;
            }
            write!(f, "{:02x}", self.0[at])?;
        }
        Ok(())
    }
}

impl FromStr for Guid {
    type Err = ();

    fn from_str(s: &str) -> std::result::Result<Self, ()> {
        let b = s.as_bytes();
        if b.len() != 36 || [8, 13, 18, 23].iter().any(|&i| b[i] != b'-') {
            return Err(());
        }
        let digits: Vec<u8> = b
            .iter()
            .filter(|&&c| c != b'-')
            .map(|&c| (c as char).to_digit(16).map(|d| d as u8).ok_or(()))
            .collect::<std::result::Result<_, _>>()?;
        if digits.len() != 32 {
            return Err(());
        }
        let mut out = [0; 16];
        for (pair, at) in digits.chunks_exact(2).zip(GUID_ORDER) {
            out[at] = pair[0] << 4 | pair[1];
        }
        Ok(Self(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(s: &str) -> Vec<u8> {
        let mut w = Writer::new();
        s.parse::<NodeId>().unwrap().write(&mut w);
        w.buf
    }

    #[test]
    fn encoding_matches_specification() {
        assert_eq!(encode("i=72"), [0x00, 0x48]);
        assert_eq!(encode("ns=5;i=1025"), [0x01, 0x05, 0x01, 0x04]);
        assert_eq!(
            encode("ns=1;s=Hot水"),
            [0x03, 0x01, 0x00, 0x06, 0x00, 0x00, 0x00, 0x48, 0x6F, 0x74, 0xE6, 0xB0, 0xB4]
        );
        assert_eq!(encode("ns=300;i=1"), [0x02, 0x2C, 0x01, 1, 0, 0, 0]);
        assert_eq!(encode("i=65536"), [0x02, 0, 0, 0, 0, 1, 0]);
        assert_eq!(
            encode("ns=1;g=72962b91-fa75-4ae6-8d28-b404dc7daf63")[3..],
            [0x91, 0x2B, 0x96, 0x72, 0x75, 0xFA, 0xE6, 0x4A, 0x8D, 0x28, 0xB4, 0x04, 0xDC, 0x7D, 0xAF, 0x63]
        );
    }

    #[test]
    fn text_and_binary_round_trip() {
        for s in [
            "i=2258",
            "ns=2;s=Line1.Word",
            r#"ns=3;s="Data block"."a=b;c""#,
            "ns=1;g=72962b91-fa75-4ae6-8d28-b404dc7daf63",
            "ns=4;b=AQID",
        ] {
            let id: NodeId = s.parse().unwrap();
            assert_eq!(id.to_string(), s);
            assert_eq!(NodeId::read(&mut Reader::new(&encode(s))).unwrap(), id);
        }
    }

    #[test]
    fn invalid_text_is_rejected() {
        for s in ["", "D100", "ns=2", "ns=2;", "ns=2;s=", "ns=70000;i=1", "ns=2;i=-1", "ns=2;x=1", "g=zz", "b=*",
            "g=+2962b91-fa75-4ae6-8d28-b404dc7daf63"]
        {
            assert!(s.parse::<NodeId>().is_err(), "{s}");
        }
    }

    #[test]
    fn expanded_node_ids() {
        let data = [0x80 | 0x40, 7, 1, 0, 0, 0, b'u', 9, 0, 0, 0];
        assert_eq!(NodeId::read_expanded(&mut Reader::new(&data)).unwrap(), "svr=9;nsu=u;i=7");
    }
}
