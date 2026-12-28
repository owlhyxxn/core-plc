use coreplc::Result;
use coreplc_server::Connection;

#[tokio::main]
async fn main() -> Result<()> {
    coreplc::run::<Connection>("coreplc-server").await
}
