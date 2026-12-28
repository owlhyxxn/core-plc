use coreplc::Result;
use coreplc_s7::S7ConnectionConfig;

#[tokio::main]
async fn main() -> Result<()> {
    coreplc::run::<S7ConnectionConfig>("coreplc-s7").await
}
