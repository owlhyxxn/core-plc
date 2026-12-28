#[path = "../tests/common/mod.rs"]
mod common;

#[tokio::main]
async fn main() {
    let port = match std::env::args().nth(1) {
        Some(p) => p.parse().expect("포트는 1~65535 사이 정수여야 합니다"),
        None => 4840,
    };
    let pki = std::env::temp_dir().join("coreplc-opcua-test-server-pki");
    let server = common::TestServer::start(port, &pki, 20).await;

    println!("가상 OPC-UA 서버: {} (Ctrl+C로 종료)", server.endpoint_url());
    println!("접속: 익명 또는 {} / {}", common::USERNAME, common::PASSWORD);
    println!("보안: None 또는 Basic256Sha256, Aes128-Sha256-RsaOaep, Aes256-Sha256-RsaPss (Sign, SignAndEncrypt)");
    println!("노드: ns=2;s=Line1.Word / Bit / DWord / Temp / Name / Array / NoValue / ReadOnly");
    println!("      ns=2;s=Clock.Year / Month / Day / Hour / Minute / Second / Millisecond");

    let _ = tokio::signal::ctrl_c().await;
    server.stop().await;
}
