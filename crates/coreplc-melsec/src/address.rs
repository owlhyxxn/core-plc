use coreplc::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Area {
    code: u8,
    is_bit: bool,
}

fn area(name: &str) -> Option<Area> {
    let word = |code| Some(Area { code, is_bit: false });
    let bit = |code| Some(Area { code, is_bit: true });
    match name {
        "D" => word(0xA8),
        "W" => word(0xB4),
        "SD" => word(0xA9),
        "Z" => word(0xCC),
        "R" => word(0xAF),
        "ZR" => word(0xB0),
        "M" => bit(0x90),
        "X" => bit(0x9C),
        "Y" => bit(0x9D),
        "L" => bit(0x92),
        "F" => bit(0x93),
        "V" => bit(0x94),
        "B" => bit(0xA0),
        "SM" => bit(0x91),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceAddress {
    area: Area,
    number: u32,
}

impl DeviceAddress {
    const MAX_NUMBER: u32 = 0xFF_FFFF;

    pub fn parse(device: &str) -> Result<Self> {
        let error = |message: &str| Error::InvalidRequest(format!("{}: {}", message, device));
        if device.is_empty() {
            return Err(Error::InvalidRequest("Device string is empty".to_string()));
        }

        let upper = device.to_uppercase();
        let digits_at = if upper.starts_with(['X', 'Y']) {
            1
        } else {
            upper
                .find(|c: char| !c.is_alphabetic())
                .ok_or_else(|| error("Invalid device format"))?
        };
        let (name, number) = upper.split_at(digits_at);
        let radix = if matches!(name, "X" | "Y") { 16 } else { 10 };
        let number = u32::from_str_radix(number.trim(), radix)
            .ok()
            .filter(|&n| n <= Self::MAX_NUMBER)
            .ok_or_else(|| error("Invalid device address"))?;
        if name.is_empty() {
            return Err(error("Invalid device format"));
        }
        let area = area(name)
            .ok_or_else(|| Error::InvalidRequest(format!("Unsupported device type: {}", name)))?;
        Ok(Self { area, number })
    }

    pub fn wire(&self, words: usize) -> Result<[u8; 4]> {
        let points = words * if self.area.is_bit { 16 } else { 1 };
        let number = self.number as usize + points;
        if number > Self::MAX_NUMBER as usize {
            return Err(Error::InvalidRequest("Device range is too large".to_string()));
        }
        let [a, b, c, _] = (number as u32).to_le_bytes();
        Ok([a, b, c, self.area.code])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_devices() {
        for (input, expected) in [
            ("D100", [100, 0, 0, 0xA8]),
            ("d100 ", [100, 0, 0, 0xA8]),
            ("ZR100000", [0xA0, 0x86, 0x01, 0xB0]),
            ("X1F", [0x1F, 0, 0, 0x9C]),
            ("Y10", [0x10, 0, 0, 0x9D]),
            ("YF", [0x0F, 0, 0, 0x9D]),
            ("Y0F", [0x0F, 0, 0, 0x9D]),
            ("XA0", [0xA0, 0, 0, 0x9C]),
            ("xff", [0xFF, 0, 0, 0x9C]),
            ("SM5", [5, 0, 0, 0x91]),
            ("W10", [10, 0, 0, 0xB4]),
            ("B10", [10, 0, 0, 0xA0]),
        ] {
            assert_eq!(DeviceAddress::parse(input).unwrap().wire(0).unwrap(), expected, "{input}");
        }
    }

    #[test]
    fn rejects_invalid_devices() {
        for input in ["", "D", "100", " D5", "D1.5", "D-1", "M1F", "X", "XG", "YM0", "Q0", "T0", "D16777216", "D99999999999"] {
            assert!(matches!(DeviceAddress::parse(input), Err(Error::InvalidRequest(_))), "{input}");
        }
    }

    #[test]
    fn bit_devices_advance_16_points_per_word() {
        assert_eq!(DeviceAddress::parse("D0").unwrap().wire(960).unwrap(), [0xC0, 0x03, 0, 0xA8]);
        assert_eq!(DeviceAddress::parse("M0").unwrap().wire(2).unwrap(), [32, 0, 0, 0x90]);
        assert!(DeviceAddress::parse("D16777215").unwrap().wire(1).is_err());
    }
}
