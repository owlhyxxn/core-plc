# coreplc-server 사용 안내

**한국어** | [English](coreplc-server.en.md)

설정 파일에서 프로토콜을 골라 실행하는 통합 서버입니다. 7개 프로토콜을 지원하고, 프로그램 하나로 PLC 여러 대에 연결할 수 있습니다. API는 [공통 API 문서](../../coreplc/docs/API.md)를 참고하세요.

## 실행

`res/config.yml`에 프로토콜과 PLC 주소를 적고 실행합니다.

```bash
cd crates/coreplc-server
cargo run --release
```

연결 상태는 다음과 같이 확인합니다.

```bash
curl http://localhost:8000/api/v1/plc/status
# {"connected":true,"protocol":"MELSEC","host":"192.168.1.5","port":1050}
```

### 다른 PC에서 실행

`cargo build --release`로 만든 `target/release/coreplc-server`(Windows는 `coreplc-server.exe`)와 설정 파일을 아래처럼 둡니다.

```
coreplc-server
res/
  config.yml
```

`res/config.yml`은 실행 파일이 있는 폴더에서 먼저 찾고, 없으면 현재 폴더에서 찾습니다. 프로토콜은 환경 변수로 지정할 수 없으므로 설정 파일이 꼭 있어야 합니다.

---

## 프로토콜 선택

`plc.connection.protocol`에 사용할 프로토콜을 적고, 그 프로토콜의 항목만 남깁니다.

```yaml
server:
  port: 8000
plc:
  connection:
    protocol: melsec
    host: "192.168.1.5"
    port: 1050
```

| `protocol` | PLC | 필수 항목 | 선택 항목 (기본값) | 문서 |
|------------|-----|-----------|--------------------|------|
| `melsec` | Mitsubishi MELSEC | `host` | `port` (1050), `plc_type` | [coreplc-melsec](../../coreplc-melsec/docs/coreplc-melsec_API.md) |
| `omron` | Omron FINS/TCP | `host` | `port` (9600), `client_node` (0) | [coreplc-omron](../../coreplc-omron/docs/coreplc-omron_API.md) |
| `xgt` | LS ELECTRIC XGT | `host` | `port` (2004), `hex_bit_address` (false) | [coreplc-xgt](../../coreplc-xgt/docs/coreplc-xgt_API.md) |
| `s7` | Siemens S7 | `host` | `port` (102), `rack` (0), `slot` (1), `connection_type` (pg) | [coreplc-s7](../../coreplc-s7/docs/coreplc-s7_API.md) |
| `eip` | Allen-Bradley Logix, Omron NJ/NX | `host` | `port` (44818), `slot` | [coreplc-ethernetip](../../coreplc-ethernetip/docs/coreplc-ethernetip_API.md) |
| `modbus` | Modbus TCP 장비 | `host` | `port` (502), `slave_id` (1), `timeout_ms` | [coreplc-modbus](../../coreplc-modbus/docs/coreplc-modbus_API.md) |
| `opcua` | OPC-UA 서버 | `endpoint_url` | 보안과 로그인 항목 | [coreplc-opcua](../../coreplc-opcua/docs/coreplc-opcua_API.md#접속-설정-opcuaconnection) |

- MELSEC iQ-R, iQ-L은 `plc_type`을 꼭 지정합니다.
- `xgt`, `s7`, `eip`는 다른 프로토콜의 항목이나 오타가 있으면 시작할 때 오류를 내고 종료합니다. 나머지는 모르는 항목을 무시하므로 오타가 있어도 알려 주지 않습니다.
- `modbus`면 `/api/v1/modbus/*`, `opcua`면 `/api/v1/opcua/*`도 사용할 수 있습니다.

---

## 전체 설정

| 항목 | 기본값 | 설명 |
|------|--------|------|
| `server.port` | 8000 | API 서버 포트 |
| `api.host` | 0.0.0.0 | API 서버 주소. `127.0.0.1`이면 같은 PC에서만 접속 가능 |
| `api.token` | 없음 | API 토큰 ([인증](../../coreplc/docs/API.md#인증)) |
| `logging` | 화면에만 출력 | 로그 수준과 파일 저장 ([로그](../../coreplc/docs/API.md#로그)) |
| `plc.connection` | (필수) | 프로토콜과 연결 정보 |
| `plc.timeout_ms` | 5000 | 요청 제한 시간(밀리초). `modbus`와 `opcua`는 `connection.timeout_ms`가 있으면 그 값을 사용 |
| `plc.time_sync` | 없음 | PC 시각을 맞출 때 읽을 주소 |

예시 파일의 `api_version`과 `info`는 프로그램이 사용하지 않는 참고용 항목입니다. 일부 항목은 [환경 변수](../../coreplc/docs/API.md#환경-변수)로도 지정할 수 있습니다.

### 시각 동기화

`plc.time_sync`에 연, 월, 일, 시, 분, 초, 밀리초를 읽을 주소를 적으면 `POST /api/v1/plc/time_sync`로 이 서버가 실행되는 PC의 시각을 맞출 수 있습니다. `device`는 프로토콜에 맞게 적습니다.

| `protocol` | `device` 예시 |
|------------|---------------|
| `melsec`, `omron`, `xgt` | `D1000` |
| `s7` | `DB1.DBW0` |
| `eip` | `PcClock[0]` |
| `modbus` | `HR1000` |
| `opcua` | `ns=2;s=Clock.Year` |

Linux는 root 또는 `setcap cap_sys_time+ep ./coreplc-server`, Windows는 관리자 권한이 필요합니다. 사용하지 않으면 `time_sync` 항목을 지웁니다.

---

## 여러 대 연결

`plc` 대신 `plcs`에 이름별로 적습니다. 대마다 프로토콜이 달라도 됩니다.

```yaml
server:
  port: 8000
plcs:
  press1:
    connection:
      protocol: melsec
      host: "192.168.1.5"
      port: 1050
  line2:
    timeout_ms: 3000
    connection:
      protocol: s7
      host: "192.168.0.1"
```

API 경로 앞에 이름을 붙여 호출합니다.

```bash
curl -X POST http://localhost:8000/press1/api/v1/plc/read/word \
  -H "Content-Type: application/json" -d '{"device": "D100", "count": 3}'
```

이름 규칙과 실행 중에 설정을 다시 읽는 방법은 [공통 API 문서](../../coreplc/docs/API.md#여러-대-연결)를 참고하세요.
