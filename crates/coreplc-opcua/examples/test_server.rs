#[path = "../tests/common/mod.rs"]
mod common;

#[tokio::main]
async fn main() {
    let port = match std::env::args().nth(1) {
        Some(p) => p.parse().expect("the port must be an integer from 1 to 65535"),
        None => 4840,
    };
    let pki = std::env::temp_dir().join("coreplc-opcua-test-server-pki");
    let server = common::TestServer::start(port, &pki, 20).await;

    println!("OPC-UA simulator: {} (press Ctrl+C to stop)", server.endpoint_url());
    println!("Login: anonymous or {} / {}", common::USERNAME, common::PASSWORD);
    println!("Security: None or Basic256Sha256, Aes128-Sha256-RsaOaep, Aes256-Sha256-RsaPss (Sign, SignAndEncrypt)");
    println!("Nodes: ns=2;s=Line1.Word / Bit / DWord / Temp / Name / Array / NoValue / ReadOnly");
    println!("       ns=2;s=Clock.Year / Month / Day / Hour / Minute / Second / Millisecond");

    let _ = tokio::signal::ctrl_c().await;
    server.stop().await;
}
