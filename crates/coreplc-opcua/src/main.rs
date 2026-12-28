use coreplc::Result;
use coreplc_opcua::{OpcUaConnectionConfig, CONFIG_FORMAT};

#[tokio::main]
async fn main() -> Result<()> {
    coreplc::run_with::<OpcUaConnectionConfig>("coreplc-opcua", &CONFIG_FORMAT).await
}
