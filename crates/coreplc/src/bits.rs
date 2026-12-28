#[derive(Debug, PartialEq, Eq)]
pub enum BitWrite<'a> {
    Partial { unit: usize, bit: usize, values: &'a [bool] },
    Full { unit: usize, values: &'a [bool] },
}

pub fn split_bit_write(first_bit: usize, values: &[bool], unit_bits: usize) -> Vec<BitWrite<'_>> {
    let head_len = if first_bit == 0 { 0 } else { (unit_bits - first_bit).min(values.len()) };
    let (head, rest) = values.split_at(head_len);
    let (full, tail) = rest.split_at(rest.len() / unit_bits * unit_bits);

    let mut steps = Vec::new();
    let mut unit = 0;
    if !head.is_empty() {
        steps.push(BitWrite::Partial { unit, bit: first_bit, values: head });
        unit += 1;
    }
    if !full.is_empty() {
        steps.push(BitWrite::Full { unit, values: full });
        unit += full.len() / unit_bits;
    }
    if !tail.is_empty() {
        steps.push(BitWrite::Partial { unit, bit: 0, values: tail });
    }
    steps
}

pub fn pack_bytes(bits: &[bool]) -> Vec<u8> {
    bits.chunks(8)
        .map(|chunk| {
            chunk
                .iter()
                .enumerate()
                .fold(0, |byte, (i, &on)| byte | u8::from(on) << i)
        })
        .collect()
}

pub fn unpack_bytes(bytes: &[u8], first_bit: usize, count: usize) -> Vec<bool> {
    (first_bit..first_bit + count)
        .map(|i| bytes[i / 8] & (1 << (i % 8)) != 0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_partial_and_full_units() {
        let values = [true; 40];
        assert_eq!(
            split_bit_write(12, &values, 16),
            [
                BitWrite::Partial { unit: 0, bit: 12, values: &values[..4] },
                BitWrite::Full { unit: 1, values: &values[..32] },
                BitWrite::Partial { unit: 3, bit: 0, values: &values[..4] },
            ]
        );
        assert_eq!(
            split_bit_write(3, &values[..2], 8),
            [BitWrite::Partial { unit: 0, bit: 3, values: &values[..2] }]
        );
        assert_eq!(
            split_bit_write(0, &values[..8], 8),
            [BitWrite::Full { unit: 0, values: &values[..8] }]
        );
    }

    #[test]
    fn packs_lsb_first() {
        let mut bits = [false; 16];
        bits[0] = true;
        bits[15] = true;
        assert_eq!(pack_bytes(&bits), [0x01, 0x80]);
        assert_eq!(unpack_bytes(&[0x01, 0x80], 0, 16), bits);
        assert_eq!(unpack_bytes(&[0x00, 0x81], 7, 3), [false, true, false]);
    }
}
