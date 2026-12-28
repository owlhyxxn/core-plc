use coreplc::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryArea {
    Cio,
    Work,
    Holding,
    Auxiliary,
    Dm,
    Em(u8),
    Timer,
    Counter,
}

impl MemoryArea {
    const MAX_EM_BANK: u8 = 0x0C;

    pub fn word_code(self) -> u8 {
        match self {
            MemoryArea::Cio => 0xB0,
            MemoryArea::Work => 0xB1,
            MemoryArea::Holding => 0xB2,
            MemoryArea::Auxiliary => 0xB3,
            MemoryArea::Dm => 0x82,
            MemoryArea::Em(bank) => 0xA0 + bank,
            MemoryArea::Timer | MemoryArea::Counter => 0x89,
        }
    }

    pub fn bit_code(self) -> u8 {
        match self {
            MemoryArea::Cio => 0x30,
            MemoryArea::Work => 0x31,
            MemoryArea::Holding => 0x32,
            MemoryArea::Auxiliary => 0x33,
            MemoryArea::Dm => 0x02,
            MemoryArea::Em(bank) => 0x20 + bank,
            MemoryArea::Timer | MemoryArea::Counter => 0x09,
        }
    }

    pub fn is_timer_counter(self) -> bool {
        matches!(self, MemoryArea::Timer | MemoryArea::Counter)
    }

    fn wire_base(self) -> u16 {
        match self {
            MemoryArea::Counter => 0x8000,
            _ => 0,
        }
    }

    fn capacity(self) -> usize {
        if self.is_timer_counter() {
            4096
        } else {
            0x1_0000
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceAddress {
    pub area: MemoryArea,
    pub word: u16,
    pub bit: Option<u8>,
}

impl DeviceAddress {
    pub fn parse(device: &str) -> Result<Self> {
        let invalid = || Error::InvalidRequest(format!("Invalid device address: {}", device));

        let upper = device.trim().to_uppercase();
        let digits_at = upper
            .find(|c: char| !c.is_ascii_alphabetic())
            .ok_or_else(invalid)?;
        let (prefix, rest) = upper.split_at(digits_at);

        let (area, rest) = if prefix.starts_with('E') {
            let (bank, rest) = upper[1..].split_once('_').ok_or_else(|| {
                Error::InvalidRequest(format!(
                    "EM device requires a bank number (e.g. E0_100): {}",
                    device
                ))
            })?;
            let bank = parse_digits(bank, 16)
                .filter(|&b| b <= u32::from(MemoryArea::MAX_EM_BANK))
                .ok_or_else(|| {
                    Error::InvalidRequest(format!("EM bank must be 0..C: {}", device))
                })?;
            (MemoryArea::Em(bank as u8), rest)
        } else {
            let area = match prefix {
                "" | "CIO" => MemoryArea::Cio,
                "W" => MemoryArea::Work,
                "H" => MemoryArea::Holding,
                "A" => MemoryArea::Auxiliary,
                "D" => MemoryArea::Dm,
                "T" => MemoryArea::Timer,
                "C" => MemoryArea::Counter,
                _ => {
                    return Err(Error::InvalidRequest(format!(
                        "Unsupported device type: {}",
                        device
                    )))
                }
            };
            (area, rest)
        };

        let (word, bit) = match rest.split_once('.') {
            Some((word, bit)) => (word, Some(bit)),
            None => (rest, None),
        };
        let word = parse_digits(word, 10)
            .filter(|&w| (w as usize) < area.capacity())
            .ok_or_else(invalid)?;
        let bit = match bit {
            Some(_) if area.is_timer_counter() => return Err(invalid()),
            Some(bit) => Some(
                parse_digits(bit, 10)
                    .filter(|&b| b <= 15)
                    .ok_or_else(|| {
                        Error::InvalidRequest(format!("Bit position must be 0..15: {}", device))
                    })? as u8,
            ),
            None => None,
        };

        Ok(Self {
            area,
            word: word as u16,
            bit,
        })
    }

    pub fn parse_word(device: &str) -> Result<Self> {
        let address = Self::parse(device)?;
        if address.bit.is_some() {
            return Err(Error::InvalidRequest(format!(
                "Word access does not accept a bit position: {}",
                device
            )));
        }
        Ok(address)
    }

    pub fn ensure_range(&self, count: usize) -> Result<()> {
        if self.word as usize + count > self.area.capacity() {
            return Err(Error::InvalidRequest(format!(
                "Address range exceeds the memory area: start={}, count={}",
                self.word, count
            )));
        }
        Ok(())
    }

    pub fn wire_word(&self, offset: usize) -> u16 {
        self.area.wire_base() + self.word + offset as u16
    }
}

fn parse_digits(s: &str, radix: u32) -> Option<u32> {
    if s.starts_with('+') {
        return None;
    }
    u32::from_str_radix(s, radix).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(area: MemoryArea, word: u16, bit: Option<u8>) -> DeviceAddress {
        DeviceAddress { area, word, bit }
    }

    #[test]
    fn parses_supported_devices() {
        for (input, expected) in [
            ("D100", addr(MemoryArea::Dm, 100, None)),
            (" d32767 ", addr(MemoryArea::Dm, 32767, None)),
            ("D100.3", addr(MemoryArea::Dm, 100, Some(3))),
            ("CIO10.05", addr(MemoryArea::Cio, 10, Some(5))),
            ("10.05", addr(MemoryArea::Cio, 10, Some(5))),
            ("0", addr(MemoryArea::Cio, 0, None)),
            ("W20.15", addr(MemoryArea::Work, 20, Some(15))),
            ("H5", addr(MemoryArea::Holding, 5, None)),
            ("A351", addr(MemoryArea::Auxiliary, 351, None)),
            ("E0_100", addr(MemoryArea::Em(0), 100, None)),
            ("EC_7.01", addr(MemoryArea::Em(0xC), 7, Some(1))),
            ("T10", addr(MemoryArea::Timer, 10, None)),
            ("C4095", addr(MemoryArea::Counter, 4095, None)),
        ] {
            assert_eq!(DeviceAddress::parse(input).unwrap(), expected, "{input}");
        }
    }

    #[test]
    fn rejects_invalid_devices() {
        for input in [
            "", "D", "CIO", "M100", "X0", "D-1", "D+1", "D65536", "D1.16", "D1.", "D1.2.3", "E100",
            "ED_0", "E_0", "E0_", "T4096", "T0.1", "D1 0", "디100",
        ] {
            assert!(
                matches!(DeviceAddress::parse(input), Err(Error::InvalidRequest(_))),
                "{input}"
            );
        }
        assert!(DeviceAddress::parse_word("D100.0").is_err());
    }

    #[test]
    fn counter_address_starts_at_0x8000() {
        assert_eq!(DeviceAddress::parse("T5").unwrap().wire_word(1), 0x0006);
        assert_eq!(DeviceAddress::parse("C5").unwrap().wire_word(1), 0x8006);
    }

    #[test]
    fn range_is_limited_to_area() {
        assert!(DeviceAddress::parse("T4095").unwrap().ensure_range(1).is_ok());
        assert!(DeviceAddress::parse("T4095").unwrap().ensure_range(2).is_err());
        assert!(DeviceAddress::parse("D65535").unwrap().ensure_range(2).is_err());
    }
}
