use crate::error::{Error, Result};

const MAX_DEPTH: u32 = 32;

fn invalid(what: impl std::fmt::Display) -> Error {
    Error::PlcResponse(format!("Invalid OPC-UA response: {}", what))
}

#[derive(Default)]
pub struct Writer {
    pub buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bytes(&mut self, v: &[u8]) {
        self.buf.extend_from_slice(v);
    }

    pub fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn bool(&mut self, v: bool) {
        self.u8(v.into());
    }

    pub fn u16(&mut self, v: u16) {
        self.bytes(&v.to_le_bytes());
    }

    pub fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }

    pub fn i32(&mut self, v: i32) {
        self.bytes(&v.to_le_bytes());
    }

    pub fn i64(&mut self, v: i64) {
        self.bytes(&v.to_le_bytes());
    }

    pub fn f64(&mut self, v: f64) {
        self.bytes(&v.to_le_bytes());
    }

    pub fn byte_string(&mut self, v: Option<&[u8]>) {
        match v {
            Some(v) => {
                self.i32(v.len() as i32);
                self.bytes(v);
            }
            None => self.i32(-1),
        }
    }

    pub fn string(&mut self, v: &str) {
        self.byte_string(Some(v.as_bytes()));
    }

    pub fn null(&mut self) {
        self.byte_string(None);
    }

    pub fn array<T>(&mut self, items: &[T], mut write: impl FnMut(&mut Self, &T)) {
        self.i32(items.len() as i32);
        for item in items {
            write(self, item);
        }
    }
}

pub struct Reader<'a> {
    data: &'a [u8],
    depth: u32,
}

macro_rules! read_number {
    ($($name:ident),*) => {$(
        pub fn $name(&mut self) -> Result<$name> {
            Ok($name::from_le_bytes(self.fixed()?))
        }
    )*};
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, depth: 0 }
    }

    pub fn rest(&self) -> &'a [u8] {
        self.data
    }

    pub fn bytes(&mut self, len: usize) -> Result<&'a [u8]> {
        if len > self.data.len() {
            return Err(invalid(format_args!("{} bytes expected, {} left", len, self.data.len())));
        }
        let (head, tail) = self.data.split_at(len);
        self.data = tail;
        Ok(head)
    }

    pub fn fixed<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut out = [0; N];
        out.copy_from_slice(self.bytes(N)?);
        Ok(out)
    }

    read_number!(u8, i8, u16, i16, u32, i32, u64, i64, f32, f64);

    pub fn bool(&mut self) -> Result<bool> {
        Ok(self.u8()? != 0)
    }

    pub fn len(&mut self) -> Result<usize> {
        let len = self.i32()?.max(0) as usize;
        if len > self.data.len() {
            return Err(invalid(format_args!("length {} exceeds the message", len)));
        }
        Ok(len)
    }

    pub fn byte_string(&mut self) -> Result<Vec<u8>> {
        let len = self.len()?;
        Ok(self.bytes(len)?.to_vec())
    }

    pub fn string(&mut self) -> Result<String> {
        let len = self.len()?;
        Ok(String::from_utf8_lossy(self.bytes(len)?).into_owned())
    }

    pub fn array<T>(&mut self, mut read: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        let len = self.len()?;
        let mut items = Vec::with_capacity(len.min(1024));
        for _ in 0..len {
            items.push(read(self)?);
        }
        Ok(items)
    }

    pub fn nested<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.depth == MAX_DEPTH {
            return Err(invalid("value is nested too deeply"));
        }
        self.depth += 1;
        let result = read(self);
        self.depth -= 1;
        result
    }

    pub fn invalid<T>(&self, what: impl std::fmt::Display) -> Result<T> {
        Err(invalid(what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_and_arrays() {
        let mut w = Writer::new();
        w.string("水Boy");
        w.null();
        w.array(&[1u16, 2], |w, v| w.u16(*v));
        assert_eq!(w.buf[..10], [6, 0, 0, 0, 0xE6, 0xB0, 0xB4, 0x42, 0x6F, 0x79]);

        let mut r = Reader::new(&w.buf);
        assert_eq!(r.string().unwrap(), "水Boy");
        assert_eq!(r.string().unwrap(), "");
        assert_eq!(r.array(|r| r.u16()).unwrap(), [1, 2]);
        assert!(r.rest().is_empty());
    }

    #[test]
    fn truncated_or_oversized_data_is_an_error() {
        assert!(Reader::new(&[1, 2, 3]).u32().is_err());
        assert!(Reader::new(&[0xFF, 0xFF, 0xFF, 0x7F, 0]).string().is_err());
        assert!(Reader::new(&[0xFF, 0xFF, 0xFF, 0x7F, 0]).array(|r| r.u8()).is_err());
    }

    #[test]
    fn non_utf8_text_is_kept_readable() {
        assert_eq!(Reader::new(&[3, 0, 0, 0, b'A', 0xB0, b'B']).string().unwrap(), "A\u{FFFD}B");
    }
}
