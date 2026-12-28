use crate::opcua::{NodeId, NodeWrite, OpcUaClient};
use coreplc::{async_trait, Error, PlcDriver, Result};
use serde_json::Value;
use std::any::Any;
use std::str::FromStr;

pub enum NodeRequest {
    Read(Vec<NodeId>),
    Write(Vec<NodeWrite>),
}

pub fn parse_node_id(s: &str) -> Result<NodeId> {
    NodeId::from_str(s.trim()).map_err(|_| {
        Error::InvalidRequest(format!(
            "invalid node_id: {:?} (expected e.g. \"ns=2;s=Line1.Temp\" or \"ns=2;i=1001\")",
            s
        ))
    })
}

macro_rules! to_unsigned {
    ($value:expr, $signed:ty, $unsigned:ty) => {
        $value.as_i64().and_then(|n| {
            <$unsigned>::try_from(n).or_else(|_| <$signed>::try_from(n).map(|n| n as $unsigned)).ok()
        })
    };
}

impl OpcUaClient {
    async fn read_node(&mut self, device: &str) -> Result<(String, Vec<Value>)> {
        let node = self.read(&[parse_node_id(device)?]).await?.remove(0);
        if !node.ok {
            let reason = node.error.unwrap_or(node.status);
            return Err(Error::PlcResponse(format!("{}: {}", node.node_id, reason)));
        }
        let values = match node.value {
            Value::Array(values) => values,
            value => vec![value],
        };
        Ok((node.data_type.unwrap_or_default(), values))
    }

    async fn read_as<T>(
        &mut self,
        device: &str,
        count: usize,
        expected: &str,
        convert: impl Fn(&str, &Value) -> Option<T>,
    ) -> Result<Vec<T>> {
        let (data_type, values) = self.read_node(device).await?;
        if values.len() < count {
            return Err(Error::InvalidRequest(format!(
                "{} has {} value(s), requested {}",
                device,
                values.len(),
                count
            )));
        }
        values[..count]
            .iter()
            .map(|value| {
                convert(&data_type, value).ok_or_else(|| {
                    Error::InvalidRequest(format!(
                        "{} is not {}: data_type={}, value={}",
                        device, expected, data_type, value
                    ))
                })
            })
            .collect()
    }

    async fn write_node<T: Copy + Into<Value>>(&mut self, device: &str, values: &[T]) -> Result<()> {
        let value = match values {
            [value] => (*value).into(),
            _ => {
                let length = self.read_node(device).await?.1.len();
                if length != values.len() {
                    return Err(Error::InvalidRequest(format!(
                        "{} has {} value(s) and must be written as a whole, got {}",
                        device,
                        length,
                        values.len()
                    )));
                }
                Value::Array(values.iter().map(|&v| v.into()).collect())
            }
        };
        let result = self.write(&[NodeWrite { node_id: parse_node_id(device)?, value }]).await?.remove(0);
        if !result.ok {
            return Err(Error::PlcResponse(format!("{}: {}", result.node_id, result.status)));
        }
        Ok(())
    }

    async fn write_integers(&mut self, device: &str, unsigned: &[i64], signed: &[i64]) -> Result<()> {
        match self.write_node(device, unsigned).await {
            Err(Error::InvalidRequest(_)) if signed != unsigned => self.write_node(device, signed).await,
            result => result,
        }
    }
}

#[async_trait]
impl PlcDriver for OpcUaClient {
    async fn connect(&mut self) -> Result<()> {
        OpcUaClient::connect(self).await
    }

    async fn disconnect(&mut self) {
        self.close_session().await;
    }

    async fn keep_alive(&mut self) -> Result<()> {
        OpcUaClient::keep_alive(self).await
    }

    async fn read_words(&mut self, device: &str, count: usize) -> Result<Vec<u16>> {
        self.read_as(device, count, "a 16-bit integer", |ty, v| {
            (!ty.starts_with("Boolean")).then(|| to_unsigned!(v, i16, u16)).flatten()
        })
        .await
    }

    async fn write_words(&mut self, device: &str, values: &[u16]) -> Result<()> {
        let unsigned: Vec<i64> = values.iter().map(|&v| v.into()).collect();
        let signed: Vec<i64> = values.iter().map(|&v| (v as i16).into()).collect();
        self.write_integers(device, &unsigned, &signed).await
    }

    async fn read_dwords(&mut self, device: &str, count: usize) -> Result<Vec<u32>> {
        self.read_as(device, count, "a 32-bit integer", |ty, v| {
            (!ty.starts_with("Boolean")).then(|| to_unsigned!(v, i32, u32)).flatten()
        })
        .await
    }

    async fn write_dwords(&mut self, device: &str, values: &[u32]) -> Result<()> {
        let unsigned: Vec<i64> = values.iter().map(|&v| v.into()).collect();
        let signed: Vec<i64> = values.iter().map(|&v| (v as i32).into()).collect();
        self.write_integers(device, &unsigned, &signed).await
    }

    async fn read_bits(&mut self, device: &str, count: usize) -> Result<Vec<bool>> {
        self.read_as(device, count, "a Boolean", |ty, v| {
            ty.starts_with("Boolean").then(|| v.as_u64().map(|n| n != 0)).flatten()
        })
        .await
    }

    async fn write_bits(&mut self, device: &str, values: &[bool]) -> Result<()> {
        self.write_node(device, values).await
    }

    async fn read_string(&mut self, device: &str, count: usize) -> Result<String> {
        let text = self.read_as(device, 1, "a String", |_, v| v.as_str().map(String::from)).await?.remove(0);
        let mut end = text.len().min(count * 2);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        Ok(text[..end].to_string())
    }

    async fn read_clock(&mut self, fields: &[(String, usize)]) -> Result<Vec<u16>> {
        let nodes = fields.iter().map(|(node, _)| parse_node_id(node)).collect::<Result<Vec<_>>>()?;
        let values = self.read(&nodes).await?;
        values
            .iter()
            .map(|v| {
                let number = v.value.as_u64().filter(|_| v.ok).and_then(|n| u16::try_from(n).ok());
                number.ok_or_else(|| {
                    Error::PlcResponse(format!(
                        "time_sync {} is not a readable integer: status={}, value={}",
                        v.node_id, v.status, v.value
                    ))
                })
            })
            .collect()
    }

    async fn custom(&mut self, request: Box<dyn Any + Send>) -> Result<Box<dyn Any + Send>> {
        match request.downcast::<NodeRequest>().map(|r| *r) {
            Ok(NodeRequest::Read(nodes)) => Ok(Box::new(self.read(&nodes).await?)),
            Ok(NodeRequest::Write(values)) => Ok(Box::new(self.write(&values).await?)),
            Err(_) => Err(Error::Internal("Unexpected OPC-UA request type".to_string())),
        }
    }
}
