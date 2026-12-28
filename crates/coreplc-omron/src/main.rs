use coreplc::Result;
use coreplc_omron::{OmronConnectionConfig, CONFIG_FORMAT};

#[tokio::main]
async fn main() -> Result<()> {
    coreplc::run_with::<OmronConnectionConfig>("coreplc-omron", &CONFIG_FORMAT).await
}
