use coreplc::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Input,
    Output,
    Memory,
    Db(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bit(u8),
    Byte,
    Word,
    Dword,
    String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct S7Address {
    pub area: Area,
    pub kind: Kind,
    pub byte: usize,
}

const AREA_SIZE: usize = 65536;

impl S7Address {
    pub fn parse(device: &str) -> Result<Self> {
        let upper = device.trim().to_uppercase();
        let address = if let Some(rest) = upper.strip_prefix("DB") {
            Self::parse_db(rest)
        } else {
            Self::parse_simple(&upper)
        };
        address
            .filter(|a| a.byte < AREA_SIZE)
            .ok_or_else(|| {
                Error::InvalidRequest(format!(
                    "Invalid S7 address: {} (examples: DB1.DBW10, DB1.DBD10, DB1.DBX10.3, MW10, M10.3)",
                    device
                ))
            })
    }

    fn parse_db(rest: &str) -> Option<Self> {
        let (db, item) = rest.split_once('.')?;
        let db = number(db)?;
        let area = Area::Db(u16::try_from(db).ok().filter(|&n| n > 0)?);

        if let Some(byte) = item.strip_prefix("STRING") {
            return Some(Self { area, kind: Kind::String, byte: number(byte)? });
        }
        let item = item.strip_prefix("DB")?;
        match item.strip_prefix('X') {
            Some(position) => Self::bit(area, position),
            None => Self::sized(area, item),
        }
    }

    fn parse_simple(text: &str) -> Option<Self> {
        let area = match text.chars().next()? {
            'I' => Area::Input,
            'Q' => Area::Output,
            'M' => Area::Memory,
            _ => return None,
        };
        let item = &text[1..];
        if item.contains('.') {
            Self::bit(area, item)
        } else {
            Self::sized(area, item)
        }
    }

    fn sized(area: Area, item: &str) -> Option<Self> {
        let kind = match item.chars().next()? {
            'B' => Kind::Byte,
            'W' => Kind::Word,
            'D' => Kind::Dword,
            _ => return None,
        };
        Some(Self { area, kind, byte: number(&item[1..])? })
    }

    fn bit(area: Area, position: &str) -> Option<Self> {
        let (byte, bit) = position.split_once('.')?;
        let bit = number(bit).filter(|&b| b < 8)?;
        Some(Self { area, kind: Kind::Bit(bit as u8), byte: number(byte)? })
    }

    pub fn check_range(&self, len: usize) -> Result<()> {
        if self.byte + len > AREA_SIZE {
            return Err(Error::InvalidRequest(format!(
                "Request exceeds the 64 KB area limit: start byte {}, length {}",
                self.byte, len
            )));
        }
        Ok(())
    }
}

fn number(text: &str) -> Option<usize> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_addresses() {
        for (input, area, kind, byte) in [
            ("DB1.DBW10", Area::Db(1), Kind::Word, 10),
            (" db100.dbd4 ", Area::Db(100), Kind::Dword, 4),
            ("DB1.DBX10.3", Area::Db(1), Kind::Bit(3), 10),
            ("DB1.DBB7", Area::Db(1), Kind::Byte, 7),
            ("DB1.STRING20", Area::Db(1), Kind::String, 20),
            ("MW10", Area::Memory, Kind::Word, 10),
            ("M10.3", Area::Memory, Kind::Bit(3), 10),
            ("I0.0", Area::Input, Kind::Bit(0), 0),
            ("QD8", Area::Output, Kind::Dword, 8),
        ] {
            assert_eq!(S7Address::parse(input).unwrap(), S7Address { area, kind, byte }, "{input}");
        }
    }

    #[test]
    fn rejects_invalid_addresses() {
        for input in [
            "", "DB1", "DB0.DBW0", "DB1.DBX10", "DB1.DBX10.8", "DB1.DBW", "DB1.W10", "DB70000.DBW0",
            "DB1.DBW65536", "M10", "M10.", "MX1.0", "T5", "C5", "D100", "한글",
        ] {
            assert!(
                matches!(S7Address::parse(input), Err(Error::InvalidRequest(_))),
                "{input}"
            );
        }
        assert!(S7Address::parse("DB1.DBW65534").unwrap().check_range(4).is_err());
    }
}
