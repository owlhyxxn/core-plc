use coreplc::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceAddress {
    pub area: char,
    pub word: u32,
    pub bit: Option<u8>,
}

const AREAS: &str = "PMLKFTCDNR";
const MAX_WORD: u32 = 999_999;

impl DeviceAddress {
    pub fn parse(device: &str) -> Result<Self> {
        let invalid = || {
            Error::InvalidRequest(format!(
                "Invalid device address: {} (examples: D100, M172, M172.C)",
                device
            ))
        };

        let upper = device.trim().to_uppercase();
        let area = upper.chars().next().ok_or_else(invalid)?;
        if !AREAS.contains(area) {
            return Err(Error::InvalidRequest(format!("Unsupported device type: {}", device)));
        }

        let (word, bit) = match upper[1..].split_once('.') {
            Some((word, bit)) => (word, Some(bit)),
            None => (&upper[1..], None),
        };
        if word.is_empty() || !word.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalid());
        }
        let word = word.parse().ok().filter(|&w| w <= MAX_WORD).ok_or_else(invalid)?;

        let is_timer_counter = matches!(area, 'T' | 'C');
        let bit = match bit {
            None => None,
            Some(b) if b.len() == 1 && !is_timer_counter => {
                Some(u8::from_str_radix(b, 16).map_err(|_| invalid())?)
            }
            Some(_) => return Err(invalid()),
        };
        Ok(Self { area, word, bit })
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

    pub fn is_timer_counter(&self) -> bool {
        matches!(self.area, 'T' | 'C')
    }

    pub fn byte_variable(&self, byte_offset: usize) -> String {
        format!("%{}B{}", self.area, self.word as usize * 2 + byte_offset)
    }

    pub fn bit_variable(&self, bit_offset: usize, hex_bit: bool) -> String {
        let index = self.word as usize * 16 + bit_offset;
        if hex_bit {
            format!("%{}X{}{:X}", self.area, index / 16, index % 16)
        } else {
            format!("%{}X{}", self.area, index)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_devices() {
        for (input, area, word, bit) in [
            ("D100", 'D', 100, None),
            (" d00100 ", 'D', 100, None),
            ("M172.C", 'M', 172, Some(12)),
            ("P0.0", 'P', 0, Some(0)),
            ("T5", 'T', 5, None),
        ] {
            assert_eq!(
                DeviceAddress::parse(input).unwrap(),
                DeviceAddress { area, word, bit },
                "{input}"
            );
        }
    }

    #[test]
    fn rejects_invalid_devices() {
        for input in ["", "D", "X0", "%DW100", "M172C", "D1.10", "D1.G", "D1.", "D+1", "T0.1", "한1"] {
            assert!(
                matches!(DeviceAddress::parse(input), Err(Error::InvalidRequest(_))),
                "{input}"
            );
        }
        assert!(DeviceAddress::parse_word("D100.0").is_err());
    }

    #[test]
    fn variable_names_match_ls_manual() {
        let m172 = DeviceAddress::parse("M172").unwrap();
        assert_eq!(m172.bit_variable(12, false), "%MX2764");
        assert_eq!(m172.bit_variable(12, true), "%MX172C");
        assert_eq!(DeviceAddress::parse("D1234").unwrap().byte_variable(0), "%DB2468");
    }
}
