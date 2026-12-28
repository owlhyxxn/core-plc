# coreplc-ethernetip API 문서

**한국어** | [English](coreplc-ethernetip_API.en.md)

**Base URL**: `http://localhost:8000` (config.yml의 `server.port`로 변경)

**Content-Type**: `application/json`

**인증**: 기본은 없음. `api.token`을 설정하면 `Authorization: Bearer <토큰>` 헤더 필요 ([설정 방법](../../coreplc/docs/API.md#인증))

> 이 드라이버는 실제 PLC로 검증하지 않았습니다. 설비와 무관한 영역에서 읽기와 쓰기를 먼저 확인하세요.

EtherNet/IP의 태그 통신으로 Allen-Bradley Logix 계열, Omron NJ/NX와 통신합니다. 경로와 요청/응답 형식은 coreplc-melsec과 같고, 디바이스 주소 대신 [태그 이름](#태그-이름)을 사용합니다.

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
| `host` | (필수) | PLC 또는 통신 모듈의 IP 주소 |
| `port` | 44818 | EtherNet/IP 포트 |
| `slot` | 없음 | ControlLogix/CompactLogix의 CPU 슬롯 번호 (CompactLogix는 0) |

- **`slot`은 Allen-Bradley Logix에서만 지정합니다.** Omron NJ/NX와 Micro800은 항목을 지우거나 주석 처리합니다. 예시 설정 파일에는 `slot: 0`이 켜져 있습니다.
- 위에 없는 항목이나 오타가 있으면 시작할 때 오류를 내고 종료합니다.

### PLC 설정

- Allen-Bradley Logix: 태그의 External Access를 Read/Write로 설정합니다.
- Omron NJ/NX: 변수의 네트워크 공개 속성을 켭니다.

설정하지 않은 태그는 없는 태그로 처리되어 오류 0x04가 납니다. 태그 통신에는 인증이 없으므로 설비망을 분리하세요.

---

## 태그 이름

`device`에 태그 이름을 적습니다.

| 종류 | 예시 |
|------|------|
| 일반 태그 | `Speed` |
| 배열 | `Table[0]`, `Grid[1,2]` (최대 3차원) |
| 구조체 멤버 | `Table[3].Value` |
| Logix 프로그램 태그 | `Program:Main.Speed` |

태그의 타입에 맞는 API를 사용합니다. 다르면 400을 반환하고, 메시지에 태그의 타입과 사용할 API를 알려 줍니다.

| API | 태그 타입 |
|-----|-----------|
| 워드 | INT, UINT, WORD |
| 더블 워드 | DINT, UDINT, REAL, DWORD |
| 비트 | BOOL |
| 문자열 (읽기만 가능) | STRING |

- 배열에서 여러 개를 읽거나 쓸 때는 `Table[0]`처럼 시작 번호를 적습니다.
- `slot`을 지정한 경우 Logix의 BOOL 배열은 `Flags[35]`처럼 BOOL 번호로 읽습니다. 쓰기는 지원하지 않습니다.
- 시작 번호가 0이 아닌 Omron 배열(`ARRAY[1..10]` 등)은 확인하지 못했습니다. 알고 있는 값과 먼저 비교하세요.
- 지원하지 않는 것: 정수의 비트 하나(`Status.5`), 1바이트와 8바이트 타입(SINT, LINT, LREAL 등), STRING이 아닌 구조체 전체, 태그가 없는 PLC-5/SLC-500/MicroLogix

---

## 읽기

```bash
# 워드 (Table[0]부터 3개)
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" -d '{"device": "Table[0]", "count": 3}'
# {"success":true,"data":[1,65535,300],"timestamp":"..."}

# 비트
curl -X POST http://localhost:8000/api/v1/plc/read/bit \
  -H "Content-Type: application/json" -d '{"device": "Running", "count": 1}'

# 더블 워드 (DINT, UDINT, REAL)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" -d '{"device": "Position", "count": 1}'

# 문자열 (최대 10워드 = 20자)
curl -X POST http://localhost:8000/api/v1/plc/read/string \
  -H "Content-Type: application/json" -d '{"device": "Name", "count": 10}'
```

문자열은 태그에 들어 있는 길이만큼 읽고, `count` × 2바이트를 넘는 부분은 잘라 냅니다.

## 쓰기

```bash
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" -d '{"device": "Table[0]", "values": [1, 2, 3]}'

curl -X POST http://localhost:8000/api/v1/plc/write/bit \
  -H "Content-Type: application/json" -d '{"device": "Running", "values": [1]}'
```

- 쓰기 전에 태그를 한 번 읽어 타입을 확인합니다.
- **REAL에는 IEEE-754 비트로 바꾼 값을 보냅니다.** 100을 그대로 보내면 100.0이 아니라 0에 가까운 값이 됩니다. 100.0은 1120403456입니다.

> 한 번에 옮기는 크기는 최대 400바이트(워드 200개, 더블 워드 100개)이고, 읽기의 첫 요청은 50개까지입니다. 태그 이름이 길면 한 번에 쓰는 크기가 줄어듭니다. BOOL은 한 개씩 읽고 씁니다(Logix BOOL 배열 읽기 제외).
> 나뉜 요청은 전체가 같은 PLC 스캔에서 처리된다는 보장이 없고, 쓰기가 중간에 실패하면 앞부분만 반영됩니다.

## 시간 동기화 (time_sync)

`config.yml`의 `plc.time_sync`에 지정한 태그에서 연·월·일·시·분·초·밀리초를 읽어 PC 시각을 설정합니다.

- 각 태그는 INT, UINT, WORD 중 하나여야 합니다. PLC 프로그램에서 현재 시각을 넣어 줘야 합니다.
- PLC 시각의 시간대는 `offset_hours`, `country` 순으로 결정하고, 둘 다 없으면 UTC+9입니다.
- Linux는 root 또는 `setcap cap_sys_time+ep ./coreplc-ethernetip`, Windows는 관리자 권한이 필요합니다.
- 그 외 OS(macOS)에서는 값만 읽고 시각은 바꾸지 않습니다.

---

## 에러

```json
{ "error": "PLC returned error code: 0x05 (tag or array element does not exist)", "status": 502 }
```

| HTTP 코드 | 의미 |
|-----------|------|
| 400 | 잘못된 요청 (태그 이름 형식, API와 다른 타입, 개수 범위, time_sync 미설정 등) |
| 401 | 토큰이 없거나 틀림 (`api.token`을 설정한 경우) |
| 408 | 요청 시간 초과 (`plc.timeout_ms`, 기본 5000). 쓰기는 이미 PLC에 전달됐을 수 있으므로 값을 읽어 확인 |
| 502 | PLC 연결 끊김, 통신 오류, 또는 PLC가 오류 코드로 응답 |
| 503 | 요청 큐가 가득 참 (100개) |
| 500 | 서버 내부 오류 |

통신 오류가 나면 연결을 끊고 3초 간격으로 재연결합니다. PLC가 오류 코드로 응답한 경우에는 연결을 유지합니다.

자주 보는 PLC 오류 코드:

| 코드 | 의미 | 조치 |
|------|------|------|
| 0x04 | 태그가 없거나 네트워크에서 접근할 수 없음 | 태그 이름과 [PLC 설정](#plc-설정) 확인 |
| 0x05 | 태그 또는 배열 요소가 없음 | 배열 번호 확인 |
| 0x08 | 이 PLC에서 지원하지 않는 기능 | PLC 기종 확인 |
| 0x0F | 접근 거부 | 태그의 접근 권한 확인 |
| 0xFF/0x2105 | 배열 번호가 범위를 벗어남 | 배열 크기 확인 |
| 0xFF/0x2107 | 데이터 타입이 맞지 않음 | 태그 타입 확인 |

`Could not reach the CPU, check the slot number`가 나오면 `slot`을 확인하세요.
