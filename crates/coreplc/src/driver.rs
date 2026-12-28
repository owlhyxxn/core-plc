use crate::error::{Error, Result};
use async_trait::async_trait;
use std::any::Any;

#[async_trait]
pub trait PlcDriver: Send {
    async fn connect(&mut self) -> Result<()>;
    async fn disconnect(&mut self);

    async fn keep_alive(&mut self) -> Result<()> {
        Ok(())
    }

    async fn read_words(&mut self, device: &str, count: usize) -> Result<Vec<u16>>;
    async fn write_words(&mut self, device: &str, values: &[u16]) -> Result<()>;
    async fn read_bits(&mut self, device: &str, count: usize) -> Result<Vec<bool>>;
    async fn write_bits(&mut self, device: &str, values: &[bool]) -> Result<()>;
    async fn read_string(&mut self, device: &str, count: usize) -> Result<String>;

    async fn read_dwords(&mut self, device: &str, count: usize) -> Result<Vec<u32>> {
        let words = self.read_words(device, count * 2).await?;
        Ok(words
            .chunks_exact(2)
            .map(|w| u32::from(w[0]) | u32::from(w[1]) << 16)
            .collect())
    }

    async fn write_dwords(&mut self, device: &str, values: &[u32]) -> Result<()> {
        let words: Vec<u16> = values
            .iter()
            .flat_map(|&v| [v as u16, (v >> 16) as u16])
            .collect();
        self.write_words(device, &words).await
    }

    async fn read_clock(&mut self, fields: &[(String, usize)]) -> Result<Vec<u16>> {
        let mut values = Vec::with_capacity(fields.len());
        for (device, count) in fields {
            let words = self.read_words(device, *count).await?;
            values.push(words.first().copied().unwrap_or(0));
        }
        Ok(values)
    }

    async fn custom(&mut self, _request: Box<dyn Any + Send>) -> Result<Box<dyn Any + Send>> {
        Err(Error::InvalidRequest("not supported by this protocol".to_string()))
    }
}

pub fn bytes_to_string(bytes: &[u8]) -> String {
    let bytes: Vec<u8> = bytes.iter().copied().filter(|&b| b != 0).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}
