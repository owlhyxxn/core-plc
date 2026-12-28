use coreplc::Result;
use coreplc_xgt::XgtConnectionConfig;

#[tokio::main]
async fn main() -> Result<()> {
    coreplc::run::<XgtConnectionConfig>("coreplc-xgt").await
}
