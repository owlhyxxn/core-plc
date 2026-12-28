use coreplc::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    segments: Vec<Segment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Segment {
    name: String,
    indices: Vec<u32>,
}

impl Tag {
    pub fn parse(device: &str) -> Result<Self> {
        let segments: Option<Vec<Segment>> = device.trim().split('.').map(Segment::parse).collect();
        segments.map(|segments| Self { segments }).ok_or_else(|| {
            Error::InvalidRequest(format!(
                "Invalid tag name: {} (examples: Speed, Program:Main.Speed, Table[3].Value)",
                device
            ))
        })
    }

    pub fn index(&self) -> Option<u32> {
        self.last().indices.last().copied()
    }

    pub fn with_index(&self, index: u32) -> Self {
        let mut tag = self.clone();
        let indices = &mut tag.segments.last_mut().expect("tag has a segment").indices;
        indices.pop();
        indices.push(index);
        tag
    }

    pub fn offset(&self, offset: usize) -> Result<Self> {
        if offset == 0 {
            return Ok(self.clone());
        }
        let index = self.index().ok_or_else(|| {
            Error::InvalidRequest("This request needs a start index, like Table[0]".to_string())
        })?;
        Ok(self.with_index(index + offset as u32))
    }

    pub fn path(&self) -> Vec<u8> {
        let mut path = Vec::new();
        for Segment { name, indices } in &self.segments {
            path.extend([0x91, name.len() as u8]);
            path.extend(name.as_bytes());
            if name.len() % 2 == 1 {
                path.push(0);
            }
            for &index in indices {
                if let Ok(index) = u8::try_from(index) {
                    path.extend([0x28, index]);
                } else if let Ok(index) = u16::try_from(index) {
                    path.extend([0x29, 0x00]);
                    path.extend(index.to_le_bytes());
                } else {
                    path.extend([0x2A, 0x00]);
                    path.extend(index.to_le_bytes());
                }
            }
        }
        path
    }

    fn last(&self) -> &Segment {
        self.segments.last().expect("tag has a segment")
    }
}

impl Segment {
    fn parse(text: &str) -> Option<Self> {
        let (name, indices) = match text.split_once('[') {
            None => (text, Vec::new()),
            Some((name, rest)) => {
                let indices: Option<Vec<u32>> = rest
                    .strip_suffix(']')?
                    .split(',')
                    .map(|i| {
                        let i = i.trim();
                        i.parse().ok().filter(|&n: &u32| n < 1 << 24 && !i.starts_with('+'))
                    })
                    .collect();
                (name, indices.filter(|i| i.len() <= 3)?)
            }
        };
        let starts_with_digit = name.starts_with(|c: char| c.is_ascii_digit());
        if name.is_empty()
            || name.len() > 255
            || starts_with_digit
            || name.contains(|c: char| c.is_whitespace() || c.is_control() || c == ']')
        {
            return None;
        }
        Some(Self { name: name.to_string(), indices })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coreplc::testing::hex;

    #[test]
    fn encodes_paths() {
        for (tag, path) in [
            ("Tag", "9103 546167 00"),
            ("Tags[5]", "9104 54616773 2805"),
            ("Tags[1,300]", "9104 54616773 2801 2900 2C01"),
            ("Tags[70000].AB", "9104 54616773 2A00 70110100 9102 4142"),
            ("Program:M.X", "9109 50726F6772616D3A4D 00 9101 58 00"),
        ] {
            assert_eq!(Tag::parse(tag).unwrap().path(), hex(path), "{tag}");
        }
    }

    #[test]
    fn moves_last_index() {
        let tag = Tag::parse("A[2].B[7]").unwrap();
        assert_eq!(tag.offset(3).unwrap(), Tag::parse("A[2].B[10]").unwrap());
        let scalar = Tag::parse("A").unwrap();
        assert_eq!(scalar.offset(0).unwrap(), scalar);
        assert!(scalar.offset(1).is_err());
    }

    #[test]
    fn rejects_invalid_tags() {
        for tag in ["", "A.", ".A", "A[", "A[]", "A[x]", "A[1]B", "A[-1]", "A[1,2,3,4]", "A B", "Status.5"] {
            assert!(matches!(Tag::parse(tag), Err(Error::InvalidRequest(_))), "{tag}");
        }
    }
}
