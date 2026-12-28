use crate::error::{Error, Result};
use socket2::{SockRef, TcpKeepalive};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

pub async fn connect(host: &str, port: u16, limit: Duration) -> Result<TcpStream> {
    let stream = timeout(limit, TcpStream::connect((host, port)))
        .await
        .map_err(|_| Error::Timeout("TCP connection timeout".to_string()))?
        .map_err(|e| Error::Connection(format!("TCP connection failed: {}", e)))?;

    let keepalive = TcpKeepalive::new()
        .with_time(Duration::from_secs(10))
        .with_interval(Duration::from_secs(5));
    stream
        .set_nodelay(true)
        .and_then(|_| SockRef::from(&stream).set_tcp_keepalive(&keepalive))
        .map_err(|e| Error::Connection(format!("Failed to configure socket: {}", e)))?;
    Ok(stream)
}

pub struct PlcStream {
    stream: TcpStream,
    timeout: Duration,
}

impl PlcStream {
    pub async fn connect(host: &str, port: u16, limit: Duration) -> Result<Self> {
        Ok(Self { stream: connect(host, port, limit).await?, timeout: limit })
    }

    pub async fn send(&mut self, frame: &[u8]) -> Result<()> {
        timeout(self.timeout, self.stream.write_all(frame))
            .await
            .map_err(|_| Error::PlcCommunication("Timed out sending request".to_string()))?
            .map_err(|e| Error::PlcCommunication(format!("Failed to send request: {}", e)))
    }

    pub async fn recv(&mut self, len: usize) -> Result<Vec<u8>> {
        let mut buffer = vec![0u8; len];
        timeout(self.timeout, self.stream.read_exact(&mut buffer))
            .await
            .map_err(|_| Error::PlcCommunication("Timed out waiting for response".to_string()))?
            .map_err(|e| Error::PlcCommunication(format!("Failed to read response: {}", e)))?;
        Ok(buffer)
    }
}
