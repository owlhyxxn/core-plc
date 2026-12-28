use coreplc::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Table {
    Holding,
    Input,
    Coil,
    Discrete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Address {
    pub table: Table,
    pub number: u16,
}

impl Address {
    pub fn parse(device: &str) -> Result<Self> {
        let upper = device.trim().to_uppercase();
        let digits_at = upper.find(|c: char| c.is_ascii_digit()).unwrap_or(upper.len());
        let (name, number) = upper.split_at(digits_at);
        let table = match name {
            "" | "HR" => Table::Holding,
            "IR" => Table::Input,
            "C" => Table::Coil,
            "DI" => Table::Discrete,
            _ => return Err(Error::InvalidRequest(format!("Unsupported device type: {}", device))),
        };
        let number = number
            .parse()
            .map_err(|_| Error::InvalidRequest(format!("Invalid device address: {}", device)))?;
        Ok(Self { table, number })
    }

    pub fn checked_start(&self, count: usize) -> Result<u16> {
        if usize::from(self.number) + count > 0x1_0000 {
            return Err(Error::InvalidRequest(format!(
                "Address range is out of bounds: {} + {}",
                self.number, count
            )));
        }
        Ok(self.number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_addresses() {
        for (input, table, number) in [
            ("100", Table::Holding, 100),
            ("HR0", Table::Holding, 0),
            (" ir65535 ", Table::Input, 65535),
            ("C8", Table::Coil, 8),
            ("DI3", Table::Discrete, 3),
        ] {
            assert_eq!(Address::parse(input).unwrap(), Address { table, number }, "{input}");
        }
        for input in ["", "HR", "D100", "65536", "-1", "+1", "HR1.5", "1 0", "HR 1"] {
            assert!(matches!(Address::parse(input), Err(Error::InvalidRequest(_))), "{input}");
        }
    }

    #[test]
    fn range_must_fit_in_16_bits() {
        let address = Address::parse("65535").unwrap();
        assert_eq!(address.checked_start(1).unwrap(), 65535);
        assert!(address.checked_start(2).is_err());
    }
}
