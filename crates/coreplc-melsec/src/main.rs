use coreplc::{ConfigFormat, Result};
use coreplc_melsec::MelsecConnectionConfig;

const FORMAT: ConfigFormat = ConfigFormat { env: &[], ..ConfigFormat::STANDARD };

#[tokio::main]
async fn main() -> Result<()> {
    coreplc::run_with::<MelsecConnectionConfig>("coreplc-melsec", &FORMAT).await
}
