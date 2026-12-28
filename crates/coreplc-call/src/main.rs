use reqwest::blocking::Client;
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION};
use serde::{Deserialize, Serialize};
use std::env;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Protocol {
    Plc,
    Omron,
    Xgt,
    S7,
    Eip,
    Modbus,
    OpcUa,
}

impl Protocol {
    fn examples(self) -> [&'static str; 4] {
        match self {
            Protocol::S7 => ["DB1.DBW10", "DB1.DBD10", "DB1.STRING10", "DB1.DBX10.3"],
            Protocol::Eip => ["Speed", "Position", "Name", "Running"],
            Protocol::Omron => ["D100", "D100", "D100", "W10.00"],
            Protocol::Xgt => ["D100", "D100", "D100", "M100.0"],
            Protocol::Modbus => ["0", "0", "0", "0"],
            _ => ["D100", "D100", "D100", "M100"],
        }
    }
}

const API_PREFIX: &str = "/api/v1";
const PROMPT: &str = "> ";
const TIMEOUT_QUICK: u64 = 2;
const TIMEOUT_PLC: u64 = 5;
const TIMEOUT_OPCUA: u64 = 10;

#[derive(Debug, Deserialize)]
struct Config {
    #[serde(default)]
    api: Option<ApiSection>,
    #[serde(default)]
    server: Option<ApiSection>,
}

#[derive(Debug, Deserialize)]
struct ApiSection {
    host: Option<String>,
    port: Option<u16>,
    token: Option<String>,
    plc: Option<String>,
}

fn config_path() -> PathBuf {
    let exe = std::env::current_exe().ok();
    let current = std::env::current_dir().ok();
    let candidates = [
        current.map(|p| p.join("res").join("config.yml")),
        exe.as_ref().and_then(|p| p.parent().map(|d| d.join("res").join("config.yml"))),
    ];
    for opt in &candidates {
        if let Some(ref p) = opt {
            if p.is_file() {
                return p.clone();
            }
        }
    }
    PathBuf::from("res").join("config.yml")
}

fn plc_argument() -> Option<String> {
    let mut args = env::args().skip_while(|arg| arg != "--plc");
    args.next()?;
    let name = args.next().filter(|name| !name.starts_with("--"));
    if name.is_none() {
        eprintln!("--plc 뒤에 PLC 이름을 적어 주세요. 예: coreplc-call --plc press1");
        std::process::exit(2);
    }
    name
}

fn load_server() -> (String, Option<String>) {
    let env_token = env::var("API_TOKEN").ok().filter(|t| !t.is_empty());
    let argument = plc_argument();
    let with_plc = |base: String, plc: Option<String>| match plc {
        Some(plc) => format!("{}/{}", base, plc),
        None => base,
    };
    let path = config_path();
    let default = "http://localhost:8000".to_string();
    let Ok(data) = std::fs::read_to_string(&path) else {
        return (with_plc(default, argument), env_token);
    };
    let cfg: Config = match serde_yaml::from_str(&data) {
        Ok(c) => c,
        Err(_) => return (with_plc(default, argument), env_token),
    };
    let api = cfg.api.or(cfg.server);
    let api = match api {
        Some(a) => a,
        None => return (with_plc(default, argument), env_token),
    };
    let host = api.host.as_deref().unwrap_or("localhost");
    let port = api.port.unwrap_or(8000);
    (with_plc(format!("http://{}:{}", host, port), argument.or(api.plc)), env_token.or(api.token))
}

fn http_client(token: Option<&str>) -> Client {
    let mut headers = HeaderMap::new();
    if let Some(token) = token {
        let mut value = HeaderValue::from_str(&format!("Bearer {}", token)).expect("API token");
        value.set_sensitive(true);
        headers.insert(AUTHORIZATION, value);
    }
    Client::builder().default_headers(headers).build().expect("HTTP client")
}

fn trim_base(base: &str) -> &str {
    base.trim_end_matches('/')
}

fn call_health(client: &Client, base: &str) -> Result<serde_json::Value, reqwest::Error> {
    let url = format!("{}{}/health", trim_base(base), API_PREFIX);
    let r = client
        .get(&url)
        .timeout(Duration::from_secs(TIMEOUT_QUICK))
        .send()?;
    r.json()
}

fn call_status(client: &Client, base: &str, proto: Protocol) -> Result<serde_json::Value, reqwest::Error> {
    let path = match proto {
        Protocol::Plc | Protocol::Omron | Protocol::Xgt | Protocol::S7 | Protocol::Eip => "plc/status",
        Protocol::Modbus => "modbus/status",
        Protocol::OpcUa => "opcua/status",
    };
    let url = format!("{}{}/{}", trim_base(base), API_PREFIX, path);
    let r = client
        .get(&url)
        .timeout(Duration::from_secs(TIMEOUT_QUICK))
        .send()?;
    r.json()
}

#[derive(Serialize)]
struct ReadBody {
    device: String,
    count: u16,
}

fn call_read(
    client: &Client,
    base: &str,
    device: &str,
    count: u16,
) -> Result<serde_json::Value, reqwest::Error> {
    let url = format!("{}{}/plc/read/word", trim_base(base), API_PREFIX);
    let body = ReadBody {
        device: device.to_string(),
        count,
    };
    let r = client
        .post(&url)
        .json(&body)
        .timeout(Duration::from_secs(TIMEOUT_PLC))
        .send()?;
    r.json()
}

#[derive(Serialize)]
struct ModbusReadBody {
    address: u16,
    count: u16,
}

fn call_modbus_read(
    client: &Client,
    base: &str,
    address: u16,
    count: u16,
) -> Result<serde_json::Value, reqwest::Error> {
    let url = format!("{}{}/modbus/read", trim_base(base), API_PREFIX);
    let body = ModbusReadBody { address, count };
    let r = client
        .post(&url)
        .json(&body)
        .timeout(Duration::from_secs(TIMEOUT_PLC))
        .send()?;
    r.json()
}

#[derive(Serialize)]
struct ModbusWriteBody {
    address: u16,
    values: Vec<u16>,
}

fn call_modbus_write(
    client: &Client,
    base: &str,
    address: u16,
    values: Vec<u16>,
) -> Result<serde_json::Value, reqwest::Error> {
    let url = format!("{}{}/modbus/write", trim_base(base), API_PREFIX);
    let body = ModbusWriteBody { address, values };
    let r = client
        .post(&url)
        .json(&body)
        .timeout(Duration::from_secs(TIMEOUT_PLC))
        .send()?;
    r.json()
}

fn call_modbus_time_sync(client: &Client, base: &str) -> Result<serde_json::Value, reqwest::Error> {
    let url = format!("{}{}/modbus/time_sync", trim_base(base), API_PREFIX);
    let r = client
        .post(&url)
        .json(&serde_json::json!({}))
        .timeout(Duration::from_secs(TIMEOUT_PLC))
        .send()?;
    r.json()
}

fn call_opcua(
    client: &Client,
    base: &str,
    path: &str,
    body: serde_json::Value,
) -> Result<serde_json::Value, reqwest::Error> {
    let url = format!("{}{}/opcua/{}", trim_base(base), API_PREFIX, path);
    let r = client
        .post(&url)
        .json(&body)
        .timeout(Duration::from_secs(TIMEOUT_OPCUA))
        .send()?;
    r.json()
}

fn split_quoted(line: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut escaped = false;
    for c in line.chars() {
        if c.is_whitespace() && !in_quotes {
            if !current.is_empty() {
                parts.push(std::mem::take(&mut current));
            }
            continue;
        }
        if c == '"' && !escaped {
            in_quotes = !in_quotes;
        }
        escaped = in_quotes && c == '\\' && !escaped;
        current.push(c);
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

fn parse_opcua_value(args: &[String]) -> serde_json::Value {
    let text = args.join(" ");
    if let Ok(value) = serde_json::from_str(&text) {
        return value;
    }
    let items: Result<Vec<serde_json::Value>, _> = args.iter().map(|s| serde_json::from_str(s)).collect();
    match items {
        Ok(values) => serde_json::Value::Array(values),
        Err(_) => serde_json::Value::String(text),
    }
}

#[derive(Serialize)]
struct WriteBody {
    device: String,
    values: Vec<u16>,
}

fn call_write(
    client: &Client,
    base: &str,
    device: &str,
    values: Vec<u16>,
) -> Result<serde_json::Value, reqwest::Error> {
    let url = format!("{}{}/plc/write/word", trim_base(base), API_PREFIX);
    let body = WriteBody {
        device: device.to_string(),
        values,
    };
    let r = client
        .post(&url)
        .json(&body)
        .timeout(Duration::from_secs(TIMEOUT_PLC))
        .send()?;
    r.json()
}

fn call_write_double(
    client: &Client,
    base: &str,
    device: &str,
    values: Vec<u32>,
) -> Result<serde_json::Value, reqwest::Error> {
    let url = format!("{}{}/plc/write/dword", trim_base(base), API_PREFIX);
    let r = client
        .post(&url)
        .json(&serde_json::json!({ "device": device, "values": values }))
        .timeout(Duration::from_secs(TIMEOUT_PLC))
        .send()?;
    r.json()
}

#[derive(Serialize)]
struct ReadBitsBody {
    device: String,
    count: u16,
}

fn call_read_bits(
    client: &Client,
    base: &str,
    device: &str,
    count: u16,
) -> Result<serde_json::Value, reqwest::Error> {
    let url = format!("{}{}/plc/read/bit", trim_base(base), API_PREFIX);
    let body = ReadBitsBody {
        device: device.to_string(),
        count,
    };
    let r = client
        .post(&url)
        .json(&body)
        .timeout(Duration::from_secs(TIMEOUT_PLC))
        .send()?;
    r.json()
}

#[derive(Serialize)]
struct ReadDoubleBody {
    device: String,
    count: u16,
}

fn call_read_double(
    client: &Client,
    base: &str,
    device: &str,
    count: u16,
) -> Result<serde_json::Value, reqwest::Error> {
    let url = format!("{}{}/plc/read/dword", trim_base(base), API_PREFIX);
    let body = ReadDoubleBody {
        device: device.to_string(),
        count,
    };
    let r = client
        .post(&url)
        .json(&body)
        .timeout(Duration::from_secs(TIMEOUT_PLC))
        .send()?;
    r.json()
}

#[derive(Serialize)]
struct ReadStringBody {
    device: String,
    count: u16,
}

fn call_read_string(
    client: &Client,
    base: &str,
    device: &str,
    count: u16,
) -> Result<serde_json::Value, reqwest::Error> {
    let url = format!("{}{}/plc/read/string", trim_base(base), API_PREFIX);
    let body = ReadStringBody {
        device: device.to_string(),
        count,
    };
    let r = client
        .post(&url)
        .json(&body)
        .timeout(Duration::from_secs(TIMEOUT_PLC))
        .send()?;
    r.json()
}

#[derive(Serialize)]
struct WriteBitsBody {
    device: String,
    values: Vec<u8>,
}

fn call_time_sync(client: &Client, base: &str) -> Result<serde_json::Value, reqwest::Error> {
    let url = format!("{}{}/plc/time_sync", trim_base(base), API_PREFIX);
    let r = client
        .post(&url)
        .json(&serde_json::json!({}))
        .timeout(Duration::from_secs(TIMEOUT_PLC))
        .send()?;
    r.json()
}

fn call_write_bits(
    client: &Client,
    base: &str,
    device: &str,
    values: Vec<u8>,
) -> Result<serde_json::Value, reqwest::Error> {
    let url = format!("{}{}/plc/write/bit", trim_base(base), API_PREFIX);
    let body = WriteBitsBody {
        device: device.to_string(),
        values,
    };
    let r = client
        .post(&url)
        .json(&body)
        .timeout(Duration::from_secs(TIMEOUT_PLC))
        .send()?;
    r.json()
}

fn print_error(e: &reqwest::Error) {
    eprintln!("요청 실패: {}", e);
}

fn print_help(proto: Protocol) {
    match proto {
        Protocol::Plc => {
            eprintln!(
                r#"커맨드 (PLC / coreplc-melsec):
  health                      서버 상태 확인
  status                      PLC 연결 상태
  read <device> <count>        워드 읽기 (예: read D100 10)
  read_double <device> [count]  더블 워드(32비트) 읽기, count개 (기본 1). 예: read_double D100 6
  read_string <device> <count>  문자열(ASCII) 읽기, count 워드. 예: read_string D100 20
  write <device> <v1> [...]   워드 쓰기 (예: write D100 1 2 3)
  write_double <device> <v1> [...]  더블 워드(32비트) 쓰기 (예: write_double D100 100000)
  read_bits <device> <count>  비트 읽기 (예: read_bits M100 16)
  write_bits <device> <0|1>   비트 쓰기 (예: write_bits M200 1 0 1)
  time_sync                   PLC에서 시간 읽어 PC 시각 동기화
  url                         현재 연결 주소 출력
  help                        도움말
  exit, quit, q                종료"#
            );
        }
        Protocol::Omron => {
            eprintln!(
                r#"커맨드 (Omron / coreplc-omron):
  health                      서버 상태 확인
  status                      PLC 연결 상태
  read <device> <count>        워드 읽기 (예: read D100 10, read E0_100 10)
  read_double <device> [count]  더블 워드(32비트) 읽기, count개 (기본 1). 예: read_double D100 6
  read_string <device> <count>  문자열(ASCII) 읽기, count 워드. 예: read_string D100 20
  write <device> <v1> [...]   워드 쓰기 (예: write D100 1 2 3)
  write_double <device> <v1> [...]  더블 워드(32비트) 쓰기 (예: write_double D100 100000)
  read_bits <device> <count>  비트 읽기 (예: read_bits W10.00 16, read_bits CIO0.05 1)
  write_bits <device> <0|1>   비트 쓰기 (예: write_bits W10.00 1 0 1)
  time_sync                   PLC에서 시간 읽어 PC 시각 동기화
  url                         현재 연결 주소 출력
  help                        도움말
  exit, quit, q                종료
디바이스: CIO(생략 가능), W, H, A, D, E<뱅크>_, T, C"#
            );
        }
        Protocol::Xgt | Protocol::S7 | Protocol::Eip => {
            let (name, notes) = match proto {
                Protocol::Xgt => (
                    "LS XGT / coreplc-xgt",
                    "디바이스: P, M, L, K, F, T, C, D, N, R. 비트는 점 뒤에 16진수 한 자리 (예: M172.C)",
                ),
                Protocol::S7 => (
                    "Siemens S7 / coreplc-s7",
                    "디바이스: DB<번호>.DBW/DBD/DBB/STRING/DBX, M, I, Q. 숫자는 바이트 번호 (DBW10 다음 워드는 DBW12)",
                ),
                _ => (
                    "EtherNet/IP / coreplc-ethernetip",
                    "디바이스: PLC 태그 이름 (예: Speed, Table[0], Program:Main.Speed). 태그 타입에 맞는 명령을 사용",
                ),
            };
            let [word, dword, string, bit] = proto.examples();
            eprintln!(
                r#"커맨드 ({name}):
  health                      서버 상태 확인
  status                      PLC 연결 상태
  read <device> <count>        워드 읽기 (예: read {word} 1)
  read_double <device> [count]  더블 워드(32비트) 읽기, count개 (기본 1). 예: read_double {dword}
  read_string <device> <count>  문자열 읽기, 최대 count 워드. 예: read_string {string} 20
  write <device> <v1> [...]   워드 쓰기 (예: write {word} 1)
  write_double <device> <v1> [...]  더블 워드(32비트) 쓰기 (예: write_double {dword} 100000)
  read_bits <device> <count>  비트 읽기 (예: read_bits {bit} 1)
  write_bits <device> <0|1>   비트 쓰기 (예: write_bits {bit} 1)
  time_sync                   PLC에서 시간 읽어 PC 시각 동기화
  url                         현재 연결 주소 출력
  help                        도움말
  exit, quit, q                종료
{notes}"#
            );
        }
        Protocol::Modbus => {
            eprintln!(
                r#"커맨드 (MODBUS / coreplc-modbus):
  health                      서버 상태 확인
  status                      MODBUS 연결 상태
  read <address> <count>      Holding Register 읽기 (예: read 0 10)
  write <address> <v1> [...]  Holding Register 쓰기 (예: write 0 100 200 300)
  time_sync                   MODBUS에서 시간 읽어 PC 시각 동기화
  url                         현재 연결 주소 출력
  help                        도움말
  exit, quit, q                종료"#
            );
        }
        Protocol::OpcUa => {
            eprintln!(
                r#"커맨드 (OPC-UA / coreplc-opcua):
  health                      서버 상태 확인
  status                      OPC-UA 연결 상태
  read <node_id> [...]        노드 읽기, 여러 개 가능 (예: read ns=2;s=Line1.Word ns=2;s=Line1.Bit)
  write <node_id> <value>     노드 쓰기 (예: write ns=2;s=Line1.Word 100)
  write <node_id> <v1> <v2> [...]  배열 노드 쓰기 (예: write ns=2;s=Line1.Array 1 2 3)
  time_sync                   OPC-UA 노드에서 시간 읽어 PC 시각 동기화
  url                         현재 연결 주소 출력
  help                        도움말
  exit, quit, q                종료
값: 비트는 0/1 또는 true/false, 숫자로 된 문자열은 "123", 요소가 1개인 배열은 [5]
NodeId의 따옴표는 그대로 입력 (예: read ns=3;s="DB1"."Temp")"#
            );
        }
    }
}

fn run_command(
    client: &Client,
    base: &str,
    parts: &[String],
    proto: Protocol,
) -> bool {
    let Some(cmd) = parts.first() else {
        return true;
    };
    let cmd = cmd.to_lowercase();
    let args = &parts[1..];

    match cmd.as_str() {
        "exit" | "quit" | "q" => return false,
        "help" | "?" => {
            print_help(proto);
            return true;
        }
        "url" => {
            println!("{}", trim_base(base));
            return true;
        }
        _ => {}
    }

    let [word, dword, string, bit] = proto.examples();
    let result = match cmd.as_str() {
        "health" => call_health(client, base),
        "status" => call_status(client, base, proto),
        "read" if proto == Protocol::OpcUa => {
            if args.is_empty() {
                eprintln!("오류: read는 node_id가 필요합니다. 예: read ns=2;s=Line1.Word");
                return true;
            }
            call_opcua(client, base, "read", serde_json::json!({ "nodes": args }))
        }
        "write" if proto == Protocol::OpcUa => {
            if args.len() < 2 {
                eprintln!("오류: write는 node_id와 값이 필요합니다. 예: write ns=2;s=Line1.Word 100");
                return true;
            }
            let value = parse_opcua_value(&args[1..]);
            let body = serde_json::json!({ "values": [{ "node_id": args[0], "value": value }] });
            call_opcua(client, base, "write", body)
        }
        "read_double" | "read_string" | "read_bits" | "write_bits" if proto == Protocol::OpcUa => {
            eprintln!("오류: OPC-UA에서는 {}를 지원하지 않습니다. 타입이 자동으로 구분되므로 read/write를 사용하세요.", cmd);
            return true;
        }
        "read" => {
            if args.len() < 2 {
                eprintln!("오류: read는 인자 2개가 필요합니다. 예: read {} 10", word);
                return true;
            }
            let count: u16 = match args[1].parse() {
                Ok(n) if (1..=1000).contains(&n) => n,
                _ => {
                    eprintln!("오류: count는 1~1000 사이 정수여야 합니다.");
                    return true;
                }
            };
            match proto {
                Protocol::Plc | Protocol::Omron | Protocol::Xgt | Protocol::S7 | Protocol::Eip => call_read(client, base, &args[0], count),
                Protocol::Modbus => {
                    let address: u16 = match args[0].parse() {
                        Ok(n) => n,
                        _ => {
                            eprintln!("오류: address는 0~65535 사이 정수여야 합니다.");
                            return true;
                        }
                    };
                    call_modbus_read(client, base, address, count)
                }
                Protocol::OpcUa => unreachable!("OPC-UA는 위의 전용 분기에서 처리"),
            }
        }
        "read_double" => {
            if proto == Protocol::Modbus {
                eprintln!("오류: MODBUS에서는 read_double을 지원하지 않습니다.");
                return true;
            }
            if args.is_empty() {
                eprintln!("오류: read_double는 device가 필요합니다. 예: read_double {} 6", dword);
                return true;
            }
            let count: u16 = args
                .get(1)
                .and_then(|s| s.parse().ok())
                .filter(|n| (1..=500).contains(n))
                .unwrap_or(1);
            call_read_double(client, base, &args[0], count)
        }
        "read_string" => {
            if proto == Protocol::Modbus {
                eprintln!("오류: MODBUS에서는 read_string을 지원하지 않습니다.");
                return true;
            }
            if args.len() < 2 {
                eprintln!("오류: read_string는 device와 count가 필요합니다. 예: read_string {} 20", string);
                return true;
            }
            let count: u16 = match args[1].parse() {
                Ok(n) if (1..=1000).contains(&n) => n,
                _ => {
                    eprintln!("오류: count는 1~1000 사이 정수여야 합니다.");
                    return true;
                }
            };
            call_read_string(client, base, &args[0], count)
        }
        "write" => {
            if args.len() < 2 {
                eprintln!("오류: write는 인자 2개 이상 필요합니다. 예: write {} 1 2 3", word);
                return true;
            }
            let values: Result<Vec<u16>, _> = args[1..].iter().map(|s| s.parse()).collect();
            let values = match values {
                Ok(v) => v,
                Err(_) => {
                    eprintln!("오류: 값은 정수여야 합니다.");
                    return true;
                }
            };
            match proto {
                Protocol::Plc | Protocol::Omron | Protocol::Xgt | Protocol::S7 | Protocol::Eip => call_write(client, base, &args[0], values),
                Protocol::Modbus => {
                    let address: u16 = match args[0].parse() {
                        Ok(n) => n,
                        _ => {
                            eprintln!("오류: address는 0~65535 사이 정수여야 합니다.");
                            return true;
                        }
                    };
                    call_modbus_write(client, base, address, values)
                }
                Protocol::OpcUa => unreachable!("OPC-UA는 위의 전용 분기에서 처리"),
            }
        }
        "write_double" => {
            if matches!(proto, Protocol::Modbus | Protocol::OpcUa) {
                eprintln!("오류: MODBUS와 OPC-UA에서는 write_double을 지원하지 않습니다.");
                return true;
            }
            let values: Result<Vec<u32>, _> = args.iter().skip(1).map(|s| s.parse()).collect();
            let values = match values {
                Ok(v) if !v.is_empty() => v,
                _ => {
                    eprintln!("오류: write_double은 device와 0 이상의 정수가 필요합니다. 예: write_double {} 100000", dword);
                    return true;
                }
            };
            call_write_double(client, base, &args[0], values)
        }
        "read_bits" => {
            if proto == Protocol::Modbus {
                eprintln!("오류: MODBUS에서는 read_bits를 지원하지 않습니다.");
                return true;
            }
            if args.len() < 2 {
                eprintln!("오류: read_bits는 device와 count가 필요합니다. 예: read_bits {} 16", bit);
                return true;
            }
            let count: u16 = match args[1].parse() {
                Ok(n) if (1..=1000).contains(&n) => n,
                _ => {
                    eprintln!("오류: count는 1~1000 사이 정수여야 합니다.");
                    return true;
                }
            };
            call_read_bits(client, base, &args[0], count)
        }
        "write_bits" => {
            if proto == Protocol::Modbus {
                eprintln!("오류: MODBUS에서는 write_bits를 지원하지 않습니다.");
                return true;
            }
            if args.len() < 2 {
                eprintln!("오류: write_bits는 device와 최소 1개 비트(0 또는 1)가 필요합니다. 예: write_bits {} 1 0 1", bit);
                return true;
            }
            let values: Result<Vec<u8>, ()> = args[1..]
                .iter()
                .map(|s| match s.to_lowercase().as_str() {
                    "1" | "on" | "true" => Ok(1u8),
                    "0" | "off" | "false" => Ok(0u8),
                    _ => Err(()),
                })
                .collect();
            let values = match values {
                Ok(v) => v,
                Err(_) => {
                    eprintln!("오류: 비트는 0/1, on/off, true/false 중 하나여야 합니다.");
                    return true;
                }
            };
            call_write_bits(client, base, &args[0], values)
        }
        "time_sync" => match proto {
            Protocol::Plc | Protocol::Omron | Protocol::Xgt | Protocol::S7 | Protocol::Eip => call_time_sync(client, base),
            Protocol::Modbus => call_modbus_time_sync(client, base),
            Protocol::OpcUa => call_opcua(client, base, "time_sync", serde_json::json!({})),
        },
        _ => {
            eprintln!("알 수 없는 명령: {}. help 입력 시 도움말.", cmd);
            return true;
        }
    };

    match result {
        Ok(json) => {
            println!("{}", serde_json::to_string_pretty(&json).unwrap_or_default());
        }
        Err(e) => print_error(&e),
    }
    true
}

fn main() {
    let proto = if env::args().any(|a| a == "--modbus") {
        Protocol::Modbus
    } else if env::args().any(|a| a == "--omron") {
        Protocol::Omron
    } else if env::args().any(|a| a == "--opcua") {
        Protocol::OpcUa
    } else if env::args().any(|a| a == "--xgt") {
        Protocol::Xgt
    } else if env::args().any(|a| a == "--s7") {
        Protocol::S7
    } else if env::args().any(|a| a == "--eip") {
        Protocol::Eip
    } else {
        Protocol::Plc
    };

    let (mut base, token) = load_server();
    if !base.starts_with("http") {
        base = format!("http://{}", base);
    }
    let base = base;

    let client = http_client(token.as_deref());

    let protocol_name = match proto {
        Protocol::Plc => "PLC (coreplc-melsec)",
        Protocol::Omron => "Omron (coreplc-omron)",
        Protocol::Xgt => "LS XGT (coreplc-xgt)",
        Protocol::S7 => "Siemens S7 (coreplc-s7)",
        Protocol::Eip => "EtherNet/IP (coreplc-ethernetip)",
        Protocol::Modbus => "MODBUS (coreplc-modbus)",
        Protocol::OpcUa => "OPC-UA (coreplc-opcua)",
    };
    println!("coreplc-call API 콘솔 [{}] (연결: {})", protocol_name, base.trim_end_matches('/'));
    println!("help 입력 시 도움말, exit/quit 으로 종료. (MODBUS 모드: coreplc-call --modbus, Omron 모드: coreplc-call --omron, OPC-UA 모드: coreplc-call --opcua, LS XGT 모드: coreplc-call --xgt, Siemens S7 모드: coreplc-call --s7, EtherNet/IP 모드: coreplc-call --eip, 여러 대 연결 서버: coreplc-call --plc 이름)");
    println!();

    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let _ = write!(stdout, "{}", PROMPT);
    let _ = stdout.flush();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<String> = match proto {
            Protocol::OpcUa => split_quoted(line),
            _ => line.split_whitespace().map(String::from).collect(),
        };
        if !run_command(&client, &base, &parts, proto) {
            break;
        }
        let _ = stdout.write_all(PROMPT.as_bytes());
        let _ = stdout.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn quoted_spaces_stay_in_one_part() {
        assert_eq!(
            split_quoted(r#"read  ns=3;s="Data block"."Temp 1" ns=2;i=5"#),
            ["read", r#"ns=3;s="Data block"."Temp 1""#, "ns=2;i=5"]
        );
        assert_eq!(split_quoted(r#"write i=1 "a \"b  c\" d""#), ["write", "i=1", r#""a \"b  c\" d""#]);
    }

    #[test]
    fn opcua_values() {
        for (input, expected) in [
            ("100", json!(100)),
            ("-1.5", json!(-1.5)),
            ("true", json!(true)),
            ("1 2 3", json!([1, 2, 3])),
            ("[5]", json!([5])),
            ("[1, 2]", json!([1, 2])),
            (r#""123""#, json!("123")),
            ("LINE 2", json!("LINE 2")),
            ("2 LINE", json!("2 LINE")),
        ] {
            assert_eq!(parse_opcua_value(&split_quoted(input)), expected, "{input}");
        }
    }
}
