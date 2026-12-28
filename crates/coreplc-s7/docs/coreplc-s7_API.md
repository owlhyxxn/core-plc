# coreplc-s7 API 문서

**한국어** | [English](coreplc-s7_API.en.md)

**Base URL**: `http://localhost:8000` (config.yml의 `server.port`로 변경)

**Content-Type**: `application/json`

**인증**: 기본은 없음. `api.token`을 설정하면 `Authorization: Bearer <토큰>` 헤더 필요 ([설정 방법](../../coreplc/docs/API.md#인증))

> 이 드라이버는 실제 PLC로 검증하지 않았습니다. 설비와 무관한 영역에서 읽기와 쓰기를 먼저 확인하세요.

Siemens S7 통신(S7comm, ISO-on-TCP)으로 S7-300/400/1200/1500과 통신합니다. 경로와 요청/응답 형식은 coreplc-melsec과 같고, [PLC 설정](#plc-설정)과 [디바이스 주소](#디바이스-주소)가 다릅니다.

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

성공 응답에는 `success: true`와 `timestamp`가 포함됩니다. 값 해석, 여러 대 연결, 로그는 [공통 API 문서](../../coreplc/docs/API.md)를 참고하세요.

---

## 연결 설정

| `plc.connection` | 기본값 | 설명 |
|------------------|--------|------|
| `host` | (필수) | PLC의 IP 주소 |
| `port` | 102 | S7 통신(ISO-on-TCP) 포트 |
| `rack` | 0 | 랙 번호 (0-7) |
| `slot` | 1 | CPU 슬롯 번호 (0-31). S7-1200/1500은 보통 1, S7-300은 보통 2 |
| `connection_type` | pg | PLC 연결 자원 종류: `pg`, `op`, `basic` |

위에 없는 항목이나 오타가 있으면 시작할 때 오류를 내고 종료합니다.

### PLC 설정

S7-1200/1500은 TIA Portal에서 다음을 설정해야 읽고 쓸 수 있습니다.

1. CPU 속성에서 "원격 파트너의 PUT/GET 통신 접근 허용"을 켜고, 보호 등급을 "전체 액세스"로 설정합니다.
2. 읽고 쓸 DB의 속성에서 "최적화된 블록 액세스"를 끄고 다시 다운로드합니다.

> 이렇게 설정하면 같은 네트워크의 누구나 인증 없이 PLC 값을 바꿀 수 있습니다. 설비망을 분리하고, 이 프로그램을 실행하는 PC만 접근하도록 방화벽을 두세요.

---

## 디바이스 주소

| API | DB | 입력 I, 출력 Q, 메모리 M |
|-----|----|--------------------------|
| 워드 | `DB1.DBW10` | `IW0`, `QW0`, `MW10` |
| 더블 워드 | `DB1.DBD10` | `ID0`, `QD8`, `MD10` |
| 비트 (0-7) | `DB1.DBX10.3` | `I0.0`, `Q0.0`, `M10.3` |
| 문자열 | `DB1.STRING10`, `DB1.DBB10` | `IB0`, `QB0`, `MB10` |

- 숫자는 **바이트 위치**입니다. `DB1.DBW10`의 다음 워드는 `DB1.DBW12`입니다.
- API와 주소의 크기가 다르면 400을 반환합니다. 예를 들어 워드 API에 `DB1.DBD10`은 쓸 수 없습니다.
- 한 영역은 64KB까지입니다. 넘으면 400을 반환합니다.
- **DB의 구조를 바꾸면 바이트 위치가 밀려 오류 없이 다른 변수를 읽고 쓸 수 있습니다.** PC와 주고받는 변수는 전용 DB로 나누는 것이 좋습니다.
- 타이머, 카운터, S7-200의 V 영역은 지원하지 않습니다.

---

## 읽기

```bash
# 워드 (DBW10, DBW12, DBW14)
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" -d '{"device": "DB1.DBW10", "count": 3}'
# {"success":true,"data":[1,65535,300],"timestamp":"..."}

# 비트 (10.3부터 8비트, 바이트 경계를 넘어도 됨)
curl -X POST http://localhost:8000/api/v1/plc/read/bit \
  -H "Content-Type: application/json" -d '{"device": "DB1.DBX10.3", "count": 8}'

# 더블 워드 (DInt, DWord, Real)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" -d '{"device": "DB1.DBD20", "count": 1}'
```

더블 워드는 PLC의 32비트 값을 그대로 읽습니다. Real은 IEEE-754 비트로 반환됩니다.

### 문자열 읽기

```bash
curl -X POST http://localhost:8000/api/v1/plc/read/string \
  -H "Content-Type: application/json" -d '{"device": "DB1.STRING40", "count": 10}'
```

- `DB1.STRING40`은 S7의 String 타입입니다. 앞의 길이 정보 2바이트를 확인하고 실제 길이만큼 읽습니다. 길이 정보가 맞지 않으면 502를 반환합니다.
- `DB1.DBB40`은 길이 정보 없이 문자만 있는 영역(Array of Char 등)입니다.
- 두 경우 모두 최대 `count` × 2바이트를 읽고 null(0x00)은 제거합니다.

## 쓰기

```bash
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" -d '{"device": "DB1.DBW30", "values": [1, 2, 3]}'

curl -X POST http://localhost:8000/api/v1/plc/write/bit \
  -H "Content-Type: application/json" -d '{"device": "DB1.DBX50.3", "values": [1, 0, 1]}'
```

비트 쓰기는 요청한 비트만 씁니다. 바이트 전체를 채우지 않는 부분은 한 비트씩 나눠 보냅니다.

> 한 번에 옮기는 크기는 연결할 때 PLC와 협상한 PDU 크기로 정해집니다. 480바이트면 읽기 230워드, 쓰기 222워드이고, 240바이트면 읽기 110워드, 쓰기 102워드입니다.
> 나뉜 요청은 전체가 같은 PLC 스캔에서 처리된다는 보장이 없고, 쓰기가 중간에 실패하면 앞부분만 반영됩니다.

## 시간 동기화 (time_sync)

`config.yml`의 `plc.time_sync`에 지정한 주소에서 연·월·일·시·분·초·밀리초를 읽어 PC 시각을 설정합니다.

- 각 주소는 `DB1.DBW0`처럼 워드여야 합니다. 월, 일, 시가 1바이트인 DTL 타입은 그대로 지정할 수 없으므로, PLC 프로그램에서 Int 변수 7개에 나눠 담습니다.
- PLC 시각의 시간대는 `offset_hours`, `country` 순으로 결정하고, 둘 다 없으면 UTC+9입니다.
- Linux는 root 또는 `setcap cap_sys_time+ep ./coreplc-s7`, Windows는 관리자 권한이 필요합니다.
- 그 외 OS(macOS)에서는 값만 읽고 시각은 바꾸지 않습니다.

---

## 에러

```json
{ "error": "PLC returned item error code: 0x05 (address is out of range)", "status": 502 }
```

| HTTP 코드 | 의미 |
|-----------|------|
| 400 | 잘못된 요청 (주소 형식, API와 다른 크기의 주소, 개수 범위, time_sync 미설정 등) |
| 401 | 토큰이 없거나 틀림 (`api.token`을 설정한 경우) |
| 408 | 요청 시간 초과 (`plc.timeout_ms`, 기본 5000). 쓰기는 이미 PLC에 전달됐을 수 있으므로 값을 읽어 확인 |
| 502 | PLC 연결 끊김, 통신 오류, 또는 PLC가 오류 코드로 응답 |
| 503 | 요청 큐가 가득 참 (100개) |
| 500 | 서버 내부 오류 |

통신 오류가 나면 연결을 끊고 3초 간격으로 재연결합니다. PLC가 오류 코드로 응답한 경우에는 연결을 유지합니다.

자주 보는 PLC 오류 코드:

| 코드 | 의미 | 조치 |
|------|------|------|
| 0x03 | 접근 거부 | [PLC 설정](#plc-설정)의 PUT/GET 허용과 보호 등급 확인 |
| 0x05 | 주소가 범위를 벗어남 | DB의 크기와 바이트 위치 확인 |
| 0x0A | DB가 없거나 최적화된 블록 액세스 사용 중 | DB 번호와 DB 속성 확인 |
| 0x8104 | 사용할 수 없는 기능 | PUT/GET 허용과 보호 등급 확인 |
| 0xD241 | PLC 비밀번호 필요 | 비밀번호 접속은 지원하지 않음 |

로그에 `S7 connection refused`가 나오면 `rack`과 `slot`이 맞는지, PLC의 연결 자원이 남아 있는지 확인하세요. 연결 자원은 TIA Portal, HMI와 나눠 씁니다.
