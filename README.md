# core-plc

**한국어** | [English](README.en.md)

여러 제조사의 PLC를 하나의 REST API로 읽고 쓰는 Rust 서버입니다.
장비가 원래 쓰는 프로토콜로 직접 접속하므로 PLC마다 다른 통신 방식을 신경 쓰지 않아도 됩니다.

- 7개 프로토콜을 같은 API로 사용
- 프로그램 하나로 PLC 여러 대에 연결
- 요청 대기열, 자동 재연결, API 토큰 인증, 시간 동기화

## 구성

모든 crate는 `crates/` 아래에 있고 workspace 하나로 묶여 있습니다.

| crate | 역할 | 문서 |
|-------|------|------|
| `coreplc` | 공통 라이브러리 (대기열, REST API, 재연결, 시간 동기화, 로그) | [API.md](crates/coreplc/docs/API.md) |
| `coreplc-server` | 설정으로 프로토콜을 고르는 통합 서버 | [coreplc-server.md](crates/coreplc-server/docs/coreplc-server.md) |
| `coreplc-call` | API를 호출하는 대화형 콘솔 | [coreplc-call.md](crates/coreplc-call/docs/coreplc-call.md) |
| `coreplc-melsec` | Mitsubishi MELSEC (SLMP 3E) | [coreplc-melsec_API.md](crates/coreplc-melsec/docs/coreplc-melsec_API.md) |
| `coreplc-omron` | Omron FINS/TCP | [coreplc-omron_API.md](crates/coreplc-omron/docs/coreplc-omron_API.md) |
| `coreplc-xgt` | LS ELECTRIC XGT | [coreplc-xgt_API.md](crates/coreplc-xgt/docs/coreplc-xgt_API.md) |
| `coreplc-s7` | Siemens S7 | [coreplc-s7_API.md](crates/coreplc-s7/docs/coreplc-s7_API.md) |
| `coreplc-ethernetip` | EtherNet/IP (Allen-Bradley Logix, Omron NJ/NX) | [coreplc-ethernetip_API.md](crates/coreplc-ethernetip/docs/coreplc-ethernetip_API.md) |
| `coreplc-modbus` | Modbus TCP | [coreplc-modbus_API.md](crates/coreplc-modbus/docs/coreplc-modbus_API.md) |
| `coreplc-opcua` | OPC-UA | [coreplc-opcua_API.md](crates/coreplc-opcua/docs/coreplc-opcua_API.md) |

프로토콜별 crate는 단독 서버로도 실행할 수 있습니다.

## 실행

`crates/coreplc-server/res/config.yml`에 프로토콜과 PLC 주소를 적고 실행합니다.

```bash
cd crates/coreplc-server
cargo run --release
```

통합 서버는 실행 파일이 있는 폴더, 현재 폴더 순서로 `res/config.yml`을 찾습니다. `coreplc-call`도 `crates/coreplc-call`에서 실행합니다.

```bash
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" -d '{"device": "D100", "count": 3}'
```

API, 여러 대 연결, 인증, 로그 설정은 [공통 API 문서](crates/coreplc/docs/API.md)에 있습니다.

## 빌드와 테스트

최상위 폴더에서 실행합니다.

```bash
cargo build --release              # 통합 서버
cargo build --release --workspace  # 전체
cargo test --workspace             # 전체 테스트
cargo test -p coreplc-s7           # crate 하나만 테스트
```

## 실제 설비에 연결하기 전에

- **Omron FINS, XGT, S7, EtherNet/IP 드라이버는 실제 PLC로 검증하지 않았습니다.**
- 주소 표기나 설정이 틀리면 오류 없이 다른 값을 읽거나 쓸 수 있습니다. 예를 들어 MELSEC의 B, W 번호는 10진수로 해석하므로 `W100`을 요청하면 PLC의 W64에 접근합니다.
- API 인증은 기본으로 꺼져 있습니다. 토큰을 설정하고 설비망을 분리하세요.

## 라이선스

[MIT](LICENSE)
