# coreplc-omron API 문서

**한국어** | [English](coreplc-omron_API.en.md)

**Base URL**: `http://localhost:8000` (config.yml의 `server.port`로 변경)

**Content-Type**: `application/json`

**인증**: 기본은 없음. `api.token`을 설정하면 `Authorization: Bearer <토큰>` 헤더 필요 ([설정 방법](../../coreplc/docs/API.md#인증))

경로와 요청/응답 형식은 coreplc-melsec과 같습니다. 다른 점은 [디바이스 주소](#디바이스-주소)와 [문자열 바이트 순서](#문자열-읽기)입니다.

| Method | Endpoint | 요청 본문 | 응답 `data` |
|--------|----------|-----------|-------------|
| GET | `/api/v1/health` | - | - |
| GET | `/api/v1/plc/status` | - | `connected`, `protocol`, `host`, `port` |
| POST | `/api/v1/plc/read/word` | `device`, `count` (1-1000) | u16 배열 |
| POST | `/api/v1/plc/read/bit` | `device`, `count` (1-1000) | 0/1 배열 |
| POST | `/api/v1/plc/read/dword` | `device`, `count` (1-500, 기본 1) | u32 배열 |
| POST | `/api/v1/plc/read/string` | `device`, `count` (워드 수, 1-1000) | 문자열 |
| POST | `/api/v1/plc/write/word` | `device`, `values` (u16, 1-1000개) | - |
| POST | `/api/v1/plc/write/bit` | `device`, `values` (0/1, 1-1000개) | - |
| POST | `/api/v1/plc/write/dword` | `device`, `values` (u32, 1-500개) | - |
| POST | `/api/v1/plc/time_sync` | `{}` | `values` |

성공 응답에는 `success: true`와 `timestamp`가 포함됩니다.

---

## 디바이스 주소

| 영역 | 표기 | 예시 | 비고 |
|------|------|------|------|
| CIO | `CIO` 또는 생략 | `CIO100`, `0.05` | |
| Work | `W` | `W10`, `W10.00` | |
| Holding | `H` | `H5`, `H5.15` | |
| Auxiliary | `A` | `A351` | 일부 읽기 전용 |
| DM | `D` | `D100`, `D100.3` | |
| EM | `E<뱅크>_` | `E0_100`, `EC_0` | 뱅크 0-C(16진수) |
| Timer | `T` | `T0` | 워드: 현재값, 비트: 완료 플래그(읽기 전용) |
| Counter | `C` | `C0` | 워드: 현재값, 비트: 완료 플래그(읽기 전용) |

- 워드 번호와 비트 번호(0-15)는 모두 **10진수**입니다. `W10.1`과 `W10.01`은 같은 비트 1입니다.
- 비트 API에서 비트 번호를 생략하면 비트 0부터 처리합니다 (`W10` = `W10.00`).
- 워드 API에 비트 번호를 넣으면 400을 반환합니다.
- 기종별 주소 한계를 넘으면 PLC가 0x1103/0x1104로 응답합니다.

---

## 읽기

```bash
# 워드
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" -d '{"device": "D100", "count": 3}'
# {"success":true,"data":[1,65535,300],"timestamp":"..."}

# 비트 (W10.12부터 8비트, 워드 경계를 넘어도 됨)
curl -X POST http://localhost:8000/api/v1/plc/read/bit \
  -H "Content-Type: application/json" -d '{"device": "W10.12", "count": 8}'

# 더블 워드 (첫 워드 = 하위 16비트)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" -d '{"device": "D100", "count": 1}'
```

### 문자열 읽기

```bash
curl -X POST http://localhost:8000/api/v1/plc/read/string \
  -H "Content-Type: application/json" -d '{"device": "D400", "count": 5}'
```

워드마다 **상위 바이트 → 하위 바이트** 순으로 읽습니다 (0x4845 = "HE"). coreplc-melsec과 반대입니다. null(0x00)은 제거됩니다.

## 쓰기

```bash
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" -d '{"device": "D200", "values": [1, 2, 3]}'

curl -X POST http://localhost:8000/api/v1/plc/write/bit \
  -H "Content-Type: application/json" -d '{"device": "W10.05", "values": [1, 0, 1]}'
```

비트 쓰기는 요청한 비트만 씁니다. 같은 워드의 다른 비트는 읽거나 덮어쓰지 않습니다.

> 한 프레임 한도(읽기 999워드, 쓰기 996워드)를 넘는 요청과, 여러 워드에 걸친 비트 쓰기는 여러 프레임으로 나뉩니다.
> 이 경우 전체가 같은 PLC 스캔에서 처리된다는 보장이 없습니다.

## 시간 동기화 (time_sync)

`config.yml`의 `plc.time_sync`에 지정한 디바이스에서 연·월·일·시·분·초·밀리초를 읽어 PC 시각을 설정합니다.

- 각 디바이스 값은 일반 정수여야 합니다. BCD로 저장되는 PLC 내장 시계 영역은 그대로 지정할 수 없습니다.
- PLC 시각의 시간대는 `offset_hours`, `country` 순으로 결정하고, 둘 다 없으면 UTC+9입니다.
- Linux는 root 또는 `setcap cap_sys_time+ep ./coreplc-omron`, Windows는 관리자 권한이 필요합니다.
- 그 외 OS(macOS)에서는 값만 읽고 시각은 바꾸지 않습니다.

---

## 에러

```json
{ "error": "PLC returned error code: 0x1103 (start address is out of range)", "status": 502 }
```

| HTTP 코드 | 의미 |
|-----------|------|
| 400 | 잘못된 요청 (주소 형식, 개수 범위, time_sync 미설정 등) |
| 401 | 토큰이 없거나 틀림 (`api.token`을 설정한 경우) |
| 408 | 요청 시간 초과 (`plc.timeout_ms`, 기본 5000) |
| 502 | PLC 연결 끊김, 통신 오류, 또는 PLC가 오류 코드로 응답 |
| 503 | 요청 큐가 가득 참 (100개) |
| 500 | 서버 내부 오류 |

통신 오류가 나면 연결을 끊고 3초 간격으로 재연결합니다. PLC가 오류 코드로 응답한 경우에는 연결을 유지합니다.

자주 보는 PLC 오류 코드:

| 코드 | 의미 |
|------|------|
| 0x1101 | 해당 메모리 영역 없음 (예: 없는 EM 뱅크) |
| 0x1103 / 0x1104 | 시작 / 끝 주소가 범위를 벗어남 |
| 0x2101 | 읽기 전용 영역 |
| 0x2002 / 0x2102 | 보호된 영역 |

연결 단계에서 로그에 나오는 FINS/TCP 오류:

| 코드 | 의미 | 조치 |
|------|------|------|
| 0x20 | PLC의 FINS/TCP 연결이 모두 사용 중 | 다른 클라이언트 연결 확인 |
| 0x21 | 같은 노드 번호가 이미 연결됨 | `client_node`를 0(자동) 또는 다른 번호로 변경 |
| 0x22 | 허용되지 않은 IP | PLC의 FINS/TCP 연결 보호 설정 확인 |
