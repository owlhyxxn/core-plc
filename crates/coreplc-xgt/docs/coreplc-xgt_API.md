# coreplc-xgt API 문서

**한국어** | [English](coreplc-xgt_API.en.md)

**Base URL**: `http://localhost:8000` (config.yml의 `server.port`로 변경)

**Content-Type**: `application/json`

**인증**: 기본은 없음. `api.token`을 설정하면 `Authorization: Bearer <토큰>` 헤더 필요 ([설정 방법](../../coreplc/docs/API.md#인증))

> 이 드라이버는 실제 PLC로 검증하지 않았습니다. 설비와 무관한 영역에서 읽기와 쓰기를 먼저 확인하세요.

LS ELECTRIC XGT 전용 프로토콜(FEnet, TCP)로 통신합니다. 경로와 요청/응답 형식은 coreplc-melsec과 같고, [연결 설정](#연결-설정)과 [디바이스 주소](#디바이스-주소)가 다릅니다.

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
| `host` | (필수) | PLC 또는 FEnet 모듈의 IP 주소 |
| `port` | 2004 | XGT 전용 프로토콜 포트 |
| `hex_bit_address` | false | 비트를 쓸 때 PLC에 보내는 주소 표기. false: `%MX2764`, true: `%MX172C` |

- 위에 없는 항목이나 오타가 있으면 시작할 때 오류를 내고 종료합니다.
- **비트 쓰기는 `hex_bit_address`가 맞지 않으면 오류 없이 다른 비트를 바꿀 수 있습니다.** 쓰지 않는 M 영역에 먼저 써 보고 XG5000으로 확인하세요. 엉뚱한 비트가 바뀌면 true로 바꿉니다.

---

## 디바이스 주소

| 영역 | 예시 | 비트 읽기 | 비트 쓰기 |
|------|------|-----------|-----------|
| P, M, L, K | `M172`, `M172.C` | O | O |
| F, D, N, R | `D100`, `D100.3` | O | X |
| T, C | `T5` | O (접점) | X |

- 워드 번호는 **10진수**, 비트는 점 뒤에 **16진수 한 자리**(0-F)로 적습니다.
- LS 표기의 M172C는 `M172.C`로 적습니다. **점 없이 `M1720`이라고 적으면 1720번 워드로 해석합니다.**
- 비트 API에서 비트 번호를 생략하면 비트 0부터 처리합니다 (`M172` = `M172.0`). 워드 API에 비트 번호를 넣으면 400을 반환합니다.
- T, C에는 비트 번호를 붙이지 않습니다. 워드 API는 현재값, 비트 API는 `T5`부터 차례로 각 타이머의 접점을 읽습니다.
- XGI, XGR의 I, Q 영역은 지원하지 않습니다.

---

## 읽기

```bash
# 워드
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" -d '{"device": "D100", "count": 3}'
# {"success":true,"data":[1,65535,300],"timestamp":"..."}

# 비트 (M172.C부터 8비트, 워드 경계를 넘어도 됨)
curl -X POST http://localhost:8000/api/v1/plc/read/bit \
  -H "Content-Type: application/json" -d '{"device": "M172.C", "count": 8}'

# 더블 워드 (첫 워드 = 하위 16비트)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" -d '{"device": "D100", "count": 1}'

# 문자열 (10워드 = 최대 20자)
curl -X POST http://localhost:8000/api/v1/plc/read/string \
  -H "Content-Type: application/json" -d '{"device": "D400", "count": 10}'
```

문자열은 워드마다 **하위 바이트 → 상위 바이트** 순으로 읽습니다. coreplc-melsec과 같고 coreplc-omron과 반대입니다. null(0x00)은 제거됩니다.

## 쓰기

```bash
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" -d '{"device": "D200", "values": [1, 2, 3]}'

curl -X POST http://localhost:8000/api/v1/plc/write/bit \
  -H "Content-Type: application/json" -d '{"device": "M172.5", "values": [1, 0, 1]}'
```

비트 쓰기는 요청한 비트만 씁니다. 같은 워드의 다른 비트는 읽거나 덮어쓰지 않습니다.

> 224워드를 넘는 요청과, 여러 워드에 걸친 비트 쓰기는 여러 프레임으로 나뉩니다. 접점(T, C)은 한 번에 16개씩 읽습니다.
> 이 경우 전체가 같은 PLC 스캔에서 처리된다는 보장이 없고, 쓰기가 중간에 실패하면 앞부분만 반영됩니다.

## 시간 동기화 (time_sync)

`config.yml`의 `plc.time_sync`에 지정한 디바이스에서 연·월·일·시·분·초·밀리초를 읽어 PC 시각을 설정합니다.

- 각 디바이스 값은 일반 정수여야 합니다. BCD로 저장된 값은 그대로 지정할 수 없습니다.
- PLC 시각의 시간대는 `offset_hours`, `country` 순으로 결정하고, 둘 다 없으면 UTC+9입니다.
- Linux는 root 또는 `setcap cap_sys_time+ep ./coreplc-xgt`, Windows는 관리자 권한이 필요합니다.
- 그 외 OS(macOS)에서는 값만 읽고 시각은 바꾸지 않습니다.

---

## 에러

```json
{ "error": "PLC returned error code: 0x0004 (device address is out of range)", "status": 502 }
```

| HTTP 코드 | 의미 |
|-----------|------|
| 400 | 잘못된 요청 (주소 형식, 개수 범위, time_sync 미설정 등) |
| 401 | 토큰이 없거나 틀림 (`api.token`을 설정한 경우) |
| 408 | 요청 시간 초과 (`plc.timeout_ms`, 기본 5000). 쓰기는 이미 PLC에 전달됐을 수 있으므로 값을 읽어 확인 |
| 502 | PLC 연결 끊김, 통신 오류, 또는 PLC가 오류 코드로 응답 |
| 503 | 요청 큐가 가득 참 (100개) |
| 500 | 서버 내부 오류 |

통신 오류가 나면 연결을 끊고 3초 간격으로 재연결합니다. PLC가 오류 코드로 응답한 경우에는 연결을 유지합니다.

자주 보는 PLC 오류 코드:

| 코드 | 의미 |
|------|------|
| 0x0002 | 데이터 타입 오류 |
| 0x0003 | 이 PLC에서 지원하지 않는 디바이스 |
| 0x0004 | 주소가 범위를 벗어남 |
| 0x0075 | 회사 ID 오류 |
| 0x0076 | 프레임 길이 또는 체크섬 오류 |
| 0x0077 | 명령 오류 |

연결 확인 절차가 없는 프로토콜이라 TCP만 연결되면 `connected`가 `true`가 됩니다. 처음 연결할 때는 알고 있는 값을 읽어 확인하세요.
