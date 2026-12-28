use coreplc::Result;
use coreplc_ethernetip::EipConnectionConfig;

#[tokio::main]
async fn main() -> Result<()> {
    coreplc::run::<EipConnectionConfig>("coreplc-ethernetip").await
}
