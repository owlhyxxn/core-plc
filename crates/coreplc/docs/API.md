# 공통 API

**한국어** | [English](API.en.md)

coreplc-server와 프로토콜별 프로그램 7개에 공통으로 적용됩니다. `device`에 적는 주소는 [주소 표기](#주소-표기)를, 프로토콜 선택과 설정은 [coreplc-server](../../coreplc-server/docs/coreplc-server.md) 문서를 참고하세요.

**Base URL**: `http://localhost:8000` (config.yml의 `server.port`로 변경)

| Method | Endpoint | 요청 본문 | 응답 `data` |
|--------|----------|-----------|-------------|
| GET | `/api/v1/health` | - | - |
| GET | `/api/v1/plc/status` | - | `connected`, `protocol`, `host`, `port` |
| POST | `/api/v1/plc/read/word` | `device`, `count` (1-1000) | u16 배열 |
| POST | `/api/v1/plc/read/bit` | `device`, `count` (1-1000) | 0/1 배열 |
| POST | `/api/v1/plc/read/dword` | `device`, `count` (1-500, 기본 1) | u32 배열 |
| POST | `/api/v1/plc/read/string` | `device`, `count` (최대 워드 수, 1-1000) | 문자열 |
| POST | `/api/v1/plc/write/word` | `device`, `values` (u16, 1-1000개) | - |
| POST | `/api/v1/plc/write/bit` | `device`, `values` (0/1, 1-1000개) | - |
| POST | `/api/v1/plc/write/dword` | `device`, `values` (u32, 1-500개) | - |
| POST | `/api/v1/plc/time_sync` | `{}` | `values` |

Modbus와 OPC-UA에는 고유 경로(`/api/v1/modbus/*`, `/api/v1/opcua/*`)가 더 있습니다. [coreplc-modbus](../../coreplc-modbus/docs/coreplc-modbus_API.md)와 [coreplc-opcua](../../coreplc-opcua/docs/coreplc-opcua_API.md) 문서를 참고하세요.

```bash
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" -d '{"device": "D100", "count": 3}'
# {"success":true,"data":[1,65535,300],"timestamp":"..."}
```

`connected`는 마지막 통신 결과입니다. OPC-UA는 3초마다 연결을 확인하지만, 나머지 프로토콜은 요청을 보내야 끊어진 것을 알 수 있습니다. 요청이 없는 동안에는 PLC가 꺼져도 `true`로 남습니다.

## 주소 표기

`device`에는 PLC에서 쓰는 주소를 적습니다. 대소문자는 구분하지 않습니다. 단, EtherNet/IP 태그와 OPC-UA NodeId는 적은 그대로 보냅니다.

| 프로토콜 | 워드, 더블 워드, 문자열 | 비트 |
|----------|-------------------------|------|
| MELSEC | `D100`, `ZR100`, `W256` | `M100`, `X1F` |
| Omron FINS | `D100`, `CIO100`, `E0_100` | `W10.01`, `0.05` |
| LS XGT | `D100`, `M172` | `M172.C`, `T5` |
| Siemens S7 | `DB1.DBW10`, `DB1.DBD10`, `DB1.STRING10` | `DB1.DBX10.3`, `M10.3` |
| EtherNet/IP | `Speed`, `Table[0]` | `Run`, `Program:Main.Run` |
| Modbus | `HR100`, `IR100` | `C100`, `DI100` |
| OPC-UA | `ns=2;s=Line1.Word` | `ns=2;s=Line1.Run` |

프로토콜별 자세한 내용은 각 문서를 참고하세요: [MELSEC](../../coreplc-melsec/docs/coreplc-melsec_API.md), [Omron FINS](../../coreplc-omron/docs/coreplc-omron_API.md), [LS XGT](../../coreplc-xgt/docs/coreplc-xgt_API.md), [Siemens S7](../../coreplc-s7/docs/coreplc-s7_API.md), [EtherNet/IP](../../coreplc-ethernetip/docs/coreplc-ethernetip_API.md), [Modbus](../../coreplc-modbus/docs/coreplc-modbus_API.md), [OPC-UA](../../coreplc-opcua/docs/coreplc-opcua_API.md)

### MELSEC

- 워드 디바이스는 D, W, SD, Z, R, ZR이고 비트 디바이스는 M, X, Y, L, F, V, B, SM입니다. 타이머와 카운터(T, C)는 지원하지 않습니다.
- X, Y의 번호는 16진수입니다. `YF`, `X1F`, `XA0`처럼 적습니다.
- 나머지 번호는 모두 10진수입니다. **B, W는 PLC에서 16진수로 쓰므로 10진수로 바꿔 적습니다.** PLC의 W100은 `W256`입니다. 그대로 `W100`이라고 적으면 오류 없이 W64에 접근합니다.
- 비트 API에 워드 디바이스를 적으면 그 워드의 비트 0부터 시작합니다. `D100.3`처럼 비트 번호를 붙일 수는 없습니다.
- 워드 API에 비트 디바이스를 적으면 그 번호부터 16개가 한 워드입니다.

### Omron FINS

- 워드 번호는 10진수이고, 비트는 점 뒤에 0-15로 적습니다.
- 영역별 표기는 [coreplc-omron](../../coreplc-omron/docs/coreplc-omron_API.md#디바이스-주소) 문서를 참고하세요.

### LS XGT

- 영역은 P, M, L, K, F, T, C, D, N, R입니다.
- 워드 번호는 10진수이고, 비트는 점 뒤에 16진수 한 자리(0-F)로 적습니다.
- **비트 주소에는 점을 꼭 넣습니다.** LS 표기의 M172C는 `M172.C`, M1720은 `M172.0`입니다. 점 없이 `M1720`이라고 적으면 오류 없이 1720번 워드에 접근합니다.
- T, C에는 비트 번호를 붙이지 않습니다. 워드 API는 현재값, 비트 API는 접점을 읽습니다.
- 비트 쓰기는 P, M, L, K만 됩니다.

### Siemens S7

- 영역은 DB, I, Q, M입니다. 타이머와 카운터는 지원하지 않습니다.
- 숫자는 바이트 위치입니다. `DB1.DBW10`의 다음 워드는 `DB1.DBW12`, `DB1.DBD10`의 다음 더블 워드는 `DB1.DBD14`입니다.
- API와 주소의 크기가 다르면 400을 반환합니다.

| API | DB | I, Q, M |
|-----|----|---------|
| 워드 | `DB1.DBW10` | `IW0`, `QW0`, `MW10` |
| 더블 워드 | `DB1.DBD10` | `ID0`, `QD8`, `MD10` |
| 비트 (0-7) | `DB1.DBX10.3` | `I0.0`, `Q0.0`, `M10.3` |
| 문자열 | `DB1.STRING10` (STRING 타입), `DB1.DBB10` (문자만 있는 영역) | `IB0`, `QB0`, `MB10` |

### EtherNet/IP

- 태그 이름을 적습니다. 배열은 `Table[0]`, `Grid[1,2]`(최대 3차원), 구조체의 멤버는 `Table[3].Value`, Logix의 프로그램 태그는 `Program:Main.Speed`처럼 적습니다.
- 배열에서 여러 개를 읽거나 쓸 때는 `Table[0]`처럼 시작 번호를 적습니다.
- 태그의 타입에 맞는 API를 사용합니다. 다르면 400을 반환합니다.

| API | 태그 타입 |
|-----|-----------|
| 워드 | INT, UINT, WORD |
| 더블 워드 | DINT, UDINT, REAL, DWORD |
| 비트 | BOOL (Logix의 BOOL 배열은 읽기만 가능) |
| 문자열 | STRING (읽기만 가능) |

- `Status.5`처럼 정수의 비트 하나를 가리키는 표기는 지원하지 않습니다.

## 여러 대 연결

`res/config.yml`에 `plc` 대신 `plcs`를 쓰면 프로그램 하나로 여러 대에 연결합니다. 이름 아래에는 `plc`와 같은 항목을 적습니다.

```yaml
plcs:
  press1:
    connection: { protocol: melsec, host: "192.168.1.5", port: 1050 }
  press2:                       # 같은 장비에 포트만 다른 설비도 이름을 다르게 적음
    connection: { protocol: melsec, host: "192.168.1.5", port: 1051 }
```

위 표의 주소 앞에 이름을 붙입니다. 예: `/press1/api/v1/plc/read/word`. `/api/v1/modbus/*`와 `/api/v1/opcua/*`도 같습니다. 이름 없이 쓰는 주소는 다음 세 개입니다.

| Method | Endpoint | 응답 |
|--------|----------|------|
| GET | `/api/v1/health` | 서버가 떠 있는지 |
| GET | `/api/v1/plcs` | 모든 PLC의 `name`, `connected`, `protocol`, `host`, `port` |
| POST | `/api/v1/reload` | 설정을 다시 읽은 결과 (아래 참고) |

- 이름은 영문, 숫자, `-`, `_`로 64자까지 쓸 수 있고 대소문자를 구분하지 않습니다. `api`는 쓸 수 없습니다.
- `plc`와 `plcs`를 함께 적으면 시작할 때 오류를 내고 종료합니다.
- 연결, 요청 대기열(100개), 재연결은 PLC마다 따로 동작합니다. 한 대가 느리거나 끊겨도 다른 PLC의 요청은 기다리지 않습니다. 프로그램을 종료하면 모두 멈춥니다.
- `time_sync`는 PC 시각의 기준이 될 PLC 한 대에만 적습니다. 두 대 이상에 적으면 오류입니다.
- `PLC_HOST`처럼 PLC 한 대를 가정한 환경 변수를 함께 쓰면 시작할 때 오류를 냅니다. 주소는 설정 파일에 적습니다.
- `username`만 적고 비밀번호를 `OPCUA_PASSWORD`로 넘기는 OPC-UA 연결은 한 대만 둘 수 있습니다. 두 대 이상이면 각각 `password`를 적습니다.
- `coreplc-call`은 `coreplc-call --plc press1`처럼 이름을 지정합니다.

### 설정 다시 읽기

설정 파일을 고친 뒤 호출하면 프로그램을 재시작하지 않고 바뀐 PLC만 다시 연결합니다.

```bash
curl -X POST http://localhost:8000/api/v1/reload
# {"success":true,"added":["press3"],"changed":["press2"],"removed":[],"unchanged":["press1"],"restart_required":[]}
```

- 설정에 오류가 있으면 400과 이유를 돌려주고 아무것도 바꾸지 않습니다. 지금 연결은 그대로 유지됩니다.
- 바뀐 PLC는 진행 중인 요청을 마친 뒤 연결을 끊고 새로 접속합니다. 그동안 그 PLC에 대기 중이던 요청과 새 요청은 실패합니다.
- `server`, `api`, `logging`은 다시 시작해야 적용됩니다. 바뀐 항목은 `restart_required`에 표시됩니다.
- `plcs`를 쓸 때만 있는 기능입니다. `plc`로 한 대만 연결하면 재시작해야 합니다.

## 인증

기본값은 인증 없음입니다. `res/config.yml`에 토큰을 설정하면 `/api/v1/health`를 뺀 모든 요청에 토큰이 필요합니다. `/api/v1/modbus/*`와 `/api/v1/opcua/*`도 포함됩니다. 여러 대에 연결할 때는 모든 PLC에 같은 토큰을 씁니다.

```yaml
api:
  token: "추측하기 어려운 긴 값"
```

```bash
# 토큰 만들기
openssl rand -hex 32

# 호출
curl http://localhost:8000/api/v1/plc/status -H "Authorization: Bearer 토큰"
```

- 토큰은 공백 없는 영문, 숫자, 기호로 만들고 따옴표로 감쌉니다. 설정 파일의 토큰이 빈 값이면 인증이 꺼지는 것이 아니라 시작할 때 오류를 내고 종료합니다.
- 설정 파일 대신 환경 변수 `API_TOKEN`으로 지정할 수 있습니다. 모든 프로그램에 적용되며, 비어 있으면 설정 파일의 값을 사용합니다.
- `coreplc-call`은 `coreplc-call/res/config.yml`의 `api.token` 또는 `API_TOKEN`에 같은 값을 넣습니다.
- 토큰 하나로 읽기와 쓰기를 모두 할 수 있습니다. 읽기만 허용하는 토큰은 없습니다.
- 통신은 HTTP라 암호화되지 않으므로 같은 네트워크에서 엿보면 토큰이 보일 수 있습니다. 외부에 공개할 때는 HTTPS 프록시를 앞에 둡니다.
- 토큰 없이 다른 PC에서 접속할 수 있는 주소로 실행하면 시작할 때 로그에 경고가 남습니다. 동작에는 영향이 없습니다.

## 값 해석

- 음수는 부호 없는 값으로 표시됩니다. 워드 -1은 65535, 더블 워드 -1은 4294967295입니다.
- 32비트 값은 첫 워드가 하위 16비트입니다(S7, EtherNet/IP, OPC-UA는 PLC의 32비트 타입을 그대로 사용).
- 실수(REAL)는 `read/dword`로 읽으며 IEEE-754 비트 그대로 반환됩니다. 1.5는 1069547520입니다. 쓸 때도 같은 형식으로 보냅니다. OPC-UA의 실수 노드는 이 방식 대신 `/api/v1/opcua/*`를 사용합니다.

## 큰 요청

PLC가 한 번에 주고받을 수 있는 양을 넘으면 나눠서 통신하고 하나로 합쳐 응답합니다. 앞뒤 값의 시점이 조금 다를 수 있고, 쓰기는 중간에 실패하면 앞부분만 반영됩니다. 함께 읽거나 써야 하는 값은 아래 개수 안에 둡니다.

| 프로토콜 | 읽기 | 쓰기 |
|----------|------|------|
| MELSEC | 960워드 | 960워드 |
| Omron FINS | 999워드 | 996워드 |
| LS XGT | 224워드 | 224워드 |
| Modbus | 125워드 | 123워드 |

S7과 EtherNet/IP는 접속할 때 PLC와 협상한 크기나 PLC의 응답에 따라 달라집니다.

## 오류

`{"error": "메시지", "status": 코드}` 형식입니다.

| 상태 코드 | 의미 |
|-----------|------|
| 400 | 잘못된 주소, 개수, 타입 |
| 401 | 토큰이 없거나 틀림 (`api.token`을 설정한 경우) |
| 404 | 없는 주소. 여러 대 연결에서는 이름이 없거나 틀린 경우 |
| 408 | 제한 시간(`plc.timeout_ms`) 초과. **쓰기는 PLC에 이미 반영됐을 수 있으므로** 값을 읽어 확인 |
| 500 | 서버 내부 오류. `PLC driver crashed`이면 드라이버의 버그로, 연결을 끊고 3초 뒤 자동으로 다시 연결함 |
| 502 | PLC 연결 끊김 또는 PLC가 요청을 거부 (메시지에 PLC 오류 코드 포함) |
| 503 | 대기 중인 요청이 너무 많음 (100개) |

## 로그

로그는 항상 화면(표준 출력)에 나옵니다. 파일로도 남기려면 `res/config.yml`에서 켭니다.

```yaml
logging:
  level: info      # info: 요청마다 한 줄 기록, warn: 실패와 연결 문제만 기록
  file: true       # 기본값 false
  dir: "logs"      # 기본값 logs. 상대 경로는 res 폴더가 있는 곳을 기준으로 함
  keep_days: 30    # 기본값 30
```

- 하루에 하나씩 `logs/coreplc-server.2026-12-22.log`처럼 만들고, 다시 시작하면 이어서 씁니다.
- [여러 대 연결](#여러-대-연결)에서는 PLC별로 `logs/coreplc-server.press1.2026-12-22.log`처럼 나뉘고, 시작이나 설정 다시 읽기 같은 전체 로그는 `logs/coreplc-server.2026-12-22.log`에 남습니다. 각 줄에도 이름(`"plc":"press1"`)이 표시되어 화면에서 구분할 수 있습니다. 설정에서 뺀 PLC의 파일도 `keep_days`가 지나면 지웁니다.
- `keep_days`가 지난 파일은 시작할 때와 한 시간마다 지웁니다. **`file`이 false여도 지웁니다.** 이 프로그램이 만든 이름의 파일만 지우고 다른 파일은 건드리지 않습니다.
- 날짜는 PC 시각을 기준으로 합니다. PC 시각이 실제보다 많이 앞서 있으면 아직 보관해야 할 파일도 지워질 수 있습니다.
- 로그 파일을 만들 수 없으면 시작할 때 오류를 내고 종료합니다.
- `level: info`에서는 요청 1건에 약 200바이트가 쌓입니다. 초당 50건이면 하루 약 860MB입니다.

## 환경 변수

`res/config.yml`보다 우선합니다. coreplc-melsec과 coreplc-modbus를 단독으로 실행할 때는 `API_TOKEN`만 적용되고, coreplc-opcua는 이름이 다릅니다(아래 두 번째 표).

| 변수 | 설정 |
|------|------|
| `PLC_HOST`, `PLC_PORT`, `PLC_TIMEOUT_MS` | PLC 주소, 포트, 제한 시간 |
| `API_HOST`, `API_PORT` | API 서버 주소, 포트 |
| `API_TOKEN` | API 토큰 ([인증](#인증)) |
| `LOG_LEVEL`, `LOG_FORMAT` | 로그 수준, 형식(`json` 또는 텍스트) |

coreplc-omron을 단독으로 실행할 때는 `PLC_CLIENT_NODE`로 `client_node`도 지정할 수 있습니다.

coreplc-opcua를 단독으로 실행할 때는 다음 이름을 사용합니다.

| 변수 | 설정 |
|------|------|
| `OPCUA_ENDPOINT_URL`, `OPCUA_TIMEOUT_MS` | OPC-UA 서버 주소, 제한 시간 |
| `OPCUA_SECURITY_POLICY`, `OPCUA_SECURITY_MODE` | 보안 정책, 보안 모드 |
| `OPCUA_USERNAME`, `OPCUA_PASSWORD` | ID, 비밀번호 |
| `OPCUA_USER_CERTIFICATE`, `OPCUA_USER_PRIVATE_KEY` | 로그인용 인증서, 개인키 파일 |
| `API_HOST`, `SERVER_PORT` | API 서버 주소, 포트 |
| `API_TOKEN`, `LOG_LEVEL`, `LOG_FORMAT` | 위 표와 같음 |
