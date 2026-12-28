# coreplc-melsec API 문서

**한국어** | [English](coreplc-melsec_API.en.md)

**Base URL**: `http://localhost:8000` (기본값, config.yml의 `server.port`로 변경)

**API 버전**: v1

**Content-Type**: `application/json`

**인증**: 기본은 없음. `api.token`을 설정하면 `Authorization: Bearer <토큰>` 헤더 필요 ([설정 방법](../../coreplc/docs/API.md#인증))

---

## 엔드포인트 목록

| Method | Endpoint | 설명 |
|--------|----------|------|
| GET | `/api/v1/health` | 서버 헬스 체크 |
| GET | `/api/v1/plc/status` | PLC 연결 상태 확인 |
| POST | `/api/v1/plc/read/word` | 워드(16비트) 읽기 |
| POST | `/api/v1/plc/read/bit` | 비트 디바이스 읽기 (M, X, Y 등) |
| POST | `/api/v1/plc/read/dword` | 더블 워드(32비트) 읽기 |
| POST | `/api/v1/plc/read/string` | 문자열(ASCII) 읽기 |
| POST | `/api/v1/plc/write/word` | 워드(16비트) 쓰기 |
| POST | `/api/v1/plc/write/bit` | 비트 디바이스 쓰기 |
| POST | `/api/v1/plc/write/dword` | 더블 워드(32비트) 쓰기 (`device`, `values` 1-500개) |
| POST | `/api/v1/plc/time_sync` | PLC에서 시간 읽어 PC 시각 동기화 |

---

## 1. 헬스 체크

서버가 정상적으로 동작하는지 확인합니다.

### 요청

```http
GET /api/v1/health
```

### 응답

**성공 (200 OK)**

```json
{
  "status": "ok",
  "timestamp": "2026-01-27T12:00:00.000Z"
}
```

### 예제

#### cURL

```bash
curl http://localhost:8000/api/v1/health
```

#### Postman

- **Method**: `GET`
- **URL**: `http://localhost:8000/api/v1/health`
- **Headers**: 없음

#### JavaScript (fetch)

```javascript
const response = await fetch('http://localhost:8000/api/v1/health');
const data = await response.json();
console.log(data);
```

---

## 2. PLC 연결 상태 확인

PLC와의 연결 상태를 확인합니다.

### 요청

```http
GET /api/v1/plc/status
```

### 응답

**성공 (200 OK)**

```json
{
  "connected": true,
  "protocol": "MELSEC",
  "host": "192.168.1.5",
  "port": 1050
}
```

| 필드 | 타입 | 설명 |
|------|------|------|
| `connected` | boolean | PLC 연결 상태 (true: 연결됨, false: 연결 안됨) |
| `protocol` | string | 프로토콜 이름 |
| `host` | string | PLC 호스트 주소 |
| `port` | number | PLC 포트 번호 |

### 예제

#### cURL

```bash
curl http://localhost:8000/api/v1/plc/status
```

#### Postman

- **Method**: `GET`
- **URL**: `http://localhost:8000/api/v1/plc/status`
- **Headers**: 없음

#### JavaScript (fetch)

```javascript
const response = await fetch('http://localhost:8000/api/v1/plc/status');
const data = await response.json();
console.log(`PLC 연결 상태: ${data.connected ? '연결됨' : '연결 안됨'}`);
```

---

## 3. 워드 읽기 (read/word)

PLC 디바이스에서 워드(16비트) 데이터를 읽습니다.

### 요청

```http
POST /api/v1/plc/read/word
Content-Type: application/json
```

**Request Body**

```json
{
  "device": "D100",
  "count": 10
}
```

| 필드 | 타입 | 필수 | 설명 |
|------|------|------|------|
| `device` | string | ✅ | 디바이스 주소 (예: "D100", "M200", "X0", "Y10") |
| `count` | number | ✅ | 읽을 워드 개수 (1-1000) |

**지원하는 디바이스 타입**:
- `D`: Data register
- `M`: Internal relay
- `X`: Input
- `Y`: Output
- `W`: Link register
- `L`: Latch relay
- `F`: Annunciator
- `V`: Edge relay
- `B`: Link relay
- `SM`: Special relay
- `SD`: Special register
- `Z`: Index register
- `R`: File register
- `ZR`: File register (extended)

### 응답

**성공 (200 OK)**

```json
{
  "success": true,
  "data": [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
  "timestamp": "2026-01-27T12:00:00.000Z"
}
```

| 필드 | 타입 | 설명 |
|------|------|------|
| `success` | boolean | 요청 성공 여부 |
| `data` | array<number> | 읽은 데이터 배열 (u16 값) |
| `timestamp` | string | 응답 시간 (ISO 8601 형식) |

**에러 (400 Bad Request)**

```json
{
  "error": "count must be between 1 and 1000",
  "status": 400
}
```

**에러 (502 Bad Gateway)**

```json
{
  "error": "PLC returned error code: 0xC051",
  "status": 502
}
```

**에러 (408 Request Timeout)**

```json
{
  "error": "Request timeout",
  "status": 408
}
```

### 예제

#### cURL

```bash
# 기본 읽기
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 10}'

# 여러 디바이스 읽기 예제
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D2000", "count": 5}'

curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "M100", "count": 20}'
```

#### Postman

- **Method**: `POST`
- **URL**: `http://localhost:8000/api/v1/plc/read/word`
- **Headers**: 
  - `Content-Type: application/json`
- **Body** (raw JSON):
```json
{
  "device": "D100",
  "count": 10
}
```

#### JavaScript (fetch)

```javascript
const response = await fetch('http://localhost:8000/api/v1/plc/read/word', {
  method: 'POST',
  headers: {
    'Content-Type': 'application/json',
  },
  body: JSON.stringify({
    device: 'D100',
    count: 10
  })
});

const data = await response.json();
if (data.success) {
  console.log('읽은 데이터:', data.data);
} else {
  console.error('에러:', data.error);
}
```

#### Python (requests)

```python
import requests

url = "http://localhost:8000/api/v1/plc/read/word"
payload = {
    "device": "D100",
    "count": 10
}

response = requests.post(url, json=payload)
data = response.json()

if data.get("success"):
    print(f"읽은 데이터: {data['data']}")
else:
    print(f"에러: {data.get('error')}")
```

---

## 4. 워드 쓰기 (write/word)

PLC 디바이스에 워드(16비트) 데이터를 씁니다.

### 요청

```http
POST /api/v1/plc/write/word
Content-Type: application/json
```

**Request Body**

```json
{
  "device": "D200",
  "values": [1, 2, 3, 4, 5]
}
```

| 필드 | 타입 | 필수 | 설명 |
|------|------|------|------|
| `device` | string | ✅ | 디바이스 주소 (예: "D200", "M100") |
| `values` | array<number> | ✅ | 쓸 워드 배열 (1-1000개, u16 값) |

### 응답

**성공 (200 OK)**

```json
{
  "success": true,
  "timestamp": "2026-01-27T12:00:00.000Z"
}
```

| 필드 | 타입 | 설명 |
|------|------|------|
| `success` | boolean | 요청 성공 여부 |
| `timestamp` | string | 응답 시간 (ISO 8601 형식) |

**에러 (400 Bad Request)**

```json
{
  "error": "values must be between 1 and 1000 items",
  "status": 400
}
```

**에러 (502 Bad Gateway)**

```json
{
  "error": "PLC returned error code: 0xC051",
  "status": 502
}
```

**에러 (408 Request Timeout)**

```json
{
  "error": "Request timeout",
  "status": 408
}
```

### 예제

#### cURL

```bash
# 기본 쓰기 - D200 단일 주소 쓰기
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D200", "values": [1]}'

# 여러 값 쓰기 - D1000 ~ D1005 쓰기
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D1000", "values": [100, 200, 300, 400, 500, 600]}'
```

#### Postman

- **Method**: `POST`
- **URL**: `http://localhost:8000/api/v1/plc/write/word`
- **Headers**: 
  - `Content-Type: application/json`
- **Body** (raw JSON):
```json
{
  "device": "D200",
  "values": [1, 2, 3, 4, 5]
}
```

#### JavaScript (fetch)

```javascript
const response = await fetch('http://localhost:8000/api/v1/plc/write/word', {
  method: 'POST',
  headers: {
    'Content-Type': 'application/json',
  },
  body: JSON.stringify({
    device: 'D200',
    values: [1, 2, 3, 4, 5]
  })
});

const data = await response.json();
if (data.success) {
  console.log('쓰기 성공');
} else {
  console.error('에러:', data.error);
}
```

#### Python (requests)

```python
import requests

url = "http://localhost:8000/api/v1/plc/write/word"
payload = {
    "device": "D200",
    "values": [1, 2, 3, 4, 5]
}

response = requests.post(url, json=payload)
data = response.json()

if data.get("success"):
    print("쓰기 성공")
else:
    print(f"에러: {data.get('error')}")
```

---

## 5. 비트 읽기 (read/bit)

비트 디바이스(M, X, Y, L, F, B, SM 등)에서 비트 단위로 데이터를 읽습니다. 내부적으로 워드 배치 읽기로 같은 주소를 읽은 뒤 비트로 변환해 반환합니다.

### 요청

```http
POST /api/v1/plc/read/bit
Content-Type: application/json
```

**Request Body**

```json
{
  "device": "M100",
  "count": 16
}
```

| 필드 | 타입 | 필수 | 설명 |
|------|------|------|------|
| `device` | string | ✅ | 비트 디바이스 주소 (예: "M100", "X0", "Y10") |
| `count` | number | ✅ | 읽을 비트 개수 (1-1000) |

### 응답

**성공 (200 OK)**

```json
{
  "success": true,
  "data": [1, 0, 1, 1, 0, 0, 0, 0, 0, 0],
  "timestamp": "2026-02-06T10:00:00.000Z"
}
```

| 필드 | 타입 | 설명 |
|------|------|------|
| `success` | boolean | 요청 성공 여부 |
| `data` | array<number> | 비트 값 배열 (0=OFF, 1=ON). index 0이 첫 번째 디바이스(LSB) |
| `timestamp` | string | 응답 시간 (ISO 8601) |

### 예제 (cURL)

```bash
curl -X POST http://localhost:8000/api/v1/plc/read/bit \
  -H "Content-Type: application/json" \
  -d '{"device": "M100", "count": 16}'
```

---

## 6. 비트 쓰기 (write/bit)

비트 디바이스에 비트 단위로 데이터를 씁니다. 내부적으로 워드 배치 쓰기를 사용하며, 일부 비트만 쓸 때는 해당 워드를 읽은 뒤 수정·쓰기로 기존 비트를 보존합니다.

### 요청

```http
POST /api/v1/plc/write/bit
Content-Type: application/json
```

**Request Body**

```json
{
  "device": "M200",
  "values": [1, 0, 1, 0]
}
```

| 필드 | 타입 | 필수 | 설명 |
|------|------|------|------|
| `device` | string | ✅ | 비트 디바이스 주소 |
| `values` | array<number> | ✅ | 쓸 비트 배열 (1-1000개, 0=OFF, 1=ON). 0 또는 1만 허용 |

### 응답

**성공 (200 OK)**

```json
{
  "success": true,
  "timestamp": "2026-02-06T10:00:00.000Z"
}
```

### 예제 (cURL)

```bash
curl -X POST http://localhost:8000/api/v1/plc/write/bit \
  -H "Content-Type: application/json" \
  -d '{"device": "M200", "values": [1, 0, 1]}'
```

---

## 7. 더블 워드 읽기 (read/dword)

지정 디바이스부터 **연속 2워드**를 하나의 32비트 값으로 읽습니다. `count`개수를 지정하면 `count*2` 워드를 읽어 `count`개의 u32 배열로 반환합니다.

### 요청

```http
POST /api/v1/plc/read/dword
Content-Type: application/json
```

**Request Body**

```json
{
  "device": "D100",
  "count": 1
}
```

```json
{
  "device": "D100",
  "count": 6
}
```

| 필드 | 타입 | 필수 | 설명 |
|------|------|------|------|
| `device` | string | ✅ | 디바이스 주소 (워드 디바이스, 예: D100) |
| `count` | number | ❌ | 읽을 더블 워드 개수 (기본 1, 1-500). count=6이면 D100~D111 12워드 읽어 6개 u32 반환 |

**결합 규칙**: 첫 워드 = 32비트 값의 하위 16비트, 다음 워드 = 상위 16비트 (리틀엔디안).  
`value = (words[0] as u32) | ((words[1] as u32) << 16)`

### 응답

**성공 (200 OK)**

```json
{
  "success": true,
  "data": [12345678],
  "timestamp": "2026-02-06T10:00:00.000Z"
}
```

```json
{
  "success": true,
  "data": [100, 200, 300, 400, 500, 600],
  "timestamp": "2026-02-06T10:00:00.000Z"
}
```

| 필드 | 타입 | 설명 |
|------|------|------|
| `data` | array<number> | 32비트 값(u32) 배열 |

### 예제 (cURL)

```bash
# 1개 더블 워드 (D100, D101 → 1개 u32)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 1}'

# 6개 더블 워드 (D100~D111 → 6개 u32)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 6}'
```

---

## 8. 문자열 읽기 (read/string)

지정 디바이스부터 **count 워드**를 읽어, 각 워드를 ASCII 문자로 해석해 하나의 문자열로 이어 붙여 반환합니다. 워드당 하위 바이트·상위 바이트 순으로 2바이트를 사용하며, **null(0x00) 바이트는 제거**되어 빈 값으로 처리됩니다.

### 요청

```http
POST /api/v1/plc/read/string
Content-Type: application/json
```

**Request Body**

```json
{
  "device": "D1000",
  "count": 20
}
```

| 필드 | 타입 | 필수 | 설명 |
|------|------|------|------|
| `device` | string | ✅ | 디바이스 주소 (워드 디바이스, 예: D1000) |
| `count` | number | ✅ | 읽을 워드 개수 (1-1000). count=20이면 최대 40자(워드당 2바이트) |

### 응답

**성공 (200 OK)**

```json
{
  "success": true,
  "data": "HEL48",
  "timestamp": "2026-02-06T10:00:00.000Z"
}
```

| 필드 | 타입 | 설명 |
|------|------|------|
| `data` | string | 워드에서 추출한 ASCII 문자열. null(0x00)은 제거됨 |

### 예제 (cURL)

```bash
curl -X POST http://localhost:8000/api/v1/plc/read/string \
  -H "Content-Type: application/json" \
  -d '{"device": "D1000", "count": 5}'
```

---

## 9. 시간 동기화 (time_sync)

PLC의 config 주소(D1000~D1006 등)에서 연·월·일·시·분·초·밀리초를 읽어, PC(서버) 시스템 시각을 해당 값으로 설정합니다. Linux에서는 root 또는 CAP_SYS_TIME, Windows에서는 관리자 권한이 필요합니다.

### 요청

```http
POST /api/v1/plc/time_sync
Content-Type: application/json
```

**Request Body**

```json
{}
```

요청 본문은 없거나 빈 객체 `{}`를 보냅니다. PLC 주소는 `config.yml`의 `plc.time_sync`에서 읽습니다.

### 응답

**성공 (200 OK)**

```json
{
  "success": true,
  "timestamp": "2026-02-11T16:55:00Z",
  "values": {
    "year": [2026],
    "month": [2],
    "day": [11],
    "hour": [16],
    "minute": [55],
    "second": [0],
    "millisecond": [0]
  }
}
```

| 필드 | 타입 | 설명 |
|------|------|------|
| `success` | boolean | 요청 성공 여부 |
| `timestamp` | string | PLC에서 읽어 설정한 시각 (ISO 8601) |
| `values` | object | 컴포넌트별 변환된 값 (year, month, day, hour, minute, second, millisecond) |

### 예제 (cURL)

```bash
curl -X POST http://localhost:8000/api/v1/plc/time_sync \
  -H "Content-Type: application/json" \
  -d '{}'
```

### config 설정 (`plc.time_sync`)

| 필드 | 설명 |
|------|------|
| `year`, `month`, `day`, `hour`, `minute`, `second`, `millisecond` | 각 컴포넌트별 `device`, `count` 설정 |
| `count` | 해당 컴포넌트를 읽을 워드 수 (첫 워드를 값으로 사용) |

### 권한

| OS | 필요한 권한 |
|----|-------------|
| Linux | root 또는 `setcap cap_sys_time+ep ./coreplc-melsec` |
| Windows | 관리자 권한으로 실행 |

### 에러

- `time_sync config not configured` (400): config에 `plc.time_sync` 미설정
- `clock_settime failed: Operation not permitted` (500): Linux에서 권한 부족
- `SetLocalTime failed` (500): Windows에서 권한 부족

---

## 에러 코드

### HTTP 상태 코드

| 코드 | 설명 |
|------|------|
| 200 | 성공 |
| 400 | 잘못된 요청 (파라미터 검증 실패) |
| 401 | 토큰이 없거나 틀림 (`api.token`을 설정한 경우) |
| 408 | 타임아웃 (요청 처리 시간 초과). 쓰기는 PLC에 이미 반영됐을 수 있으므로 값을 읽어 확인 |
| 500 | 내부 서버 에러 |
| 502 | PLC 연결 끊김, 통신 오류, PLC가 오류 코드로 응답 |
| 503 | 대기 중인 요청이 너무 많음 |

### PLC 에러 코드

PLC 통신 중 발생할 수 있는 주요 에러 코드:

| 코드 | 설명 |
|------|------|
| 0x0000 | 성공 |
| 0xC051 | 명령 또는 서브명령이 잘못 지정됨 |
| 0xC054 | 읽기/쓰기 포인트 수가 허용 범위를 벗어남 |
| 0xC059 | 명령/서브명령이 잘못 지정됨 또는 지원하지 않음 |
| 0xCF20 | PLC가 다른 작업으로 인해 바쁨 |
| 0xCF30 | 서버를 찾을 수 없음 |
| 0xCF31 | 타임아웃 에러 |

---

## 주의사항

### 1. 큐 기반 처리

PLC 통신의 특성상 동시 다중 처리가 불가능하므로, 모든 요청은 큐를 통해 순차적으로 처리됩니다.

- 응답은 PLC 통신이 끝난 뒤 반환됩니다
- 실제 PLC 통신은 백그라운드 워커가 순차적으로 처리합니다
- 큐가 가득 차면 요청이 거부될 수 있습니다 (기본 큐 크기: 100)

### 2. 타임아웃

- 기본 타임아웃: 5초 (config.yml의 `plc.timeout_ms`로 설정 가능)
- 타임아웃 발생 시 408 Request Timeout 응답

### 3. 디바이스 주소 형식

- 디바이스 타입 + 주소 (예: "D100", "M200", "X0", "Y10")
- **X, Y 디바이스**: 주소는 **16진수**로 표기 (예: `Y0`~`YF`, `Y10`, `Y1F`, `X0`~`XF`, `X10`)
  - Y0=0, Y1=1, … YF=15, Y10=16(번째 비트), Y20=32, …
- **그 외 디바이스(D, M 등)**: 주소는 **10진수** (예: D100, M200)
- **B, W 디바이스**: PLC에서는 16진수 번호지만 이 API는 **10진수**로 해석합니다. PLC의 W100은 `W256`으로 요청하세요
- 주소는 숫자만 가능 (예: "D100" ✅, "D100.0" ❌)

### 4. 데이터 범위

- **read**: `count` 1-1000, 데이터 값 u16 (0-65535)
- **write**: `values` 1-1000개, u16
- **read/bit**: `count` 1-1000
- **write/bit**: `values` 1-1000개
- **read/dword**: `count` 1-500 (기본 1), 반환값 u32 배열
- **read/string**: `count` 1-1000 (워드 개수)
- 960워드를 넘으면 여러 번에 나눠 통신합니다. 앞뒤 값의 시점이 조금 다를 수 있고, 쓰기는 중간에 실패하면 앞부분만 반영됩니다

### 5. 연결 관리

- 서버 시작 시 자동으로 PLC에 연결 시도
- 연결이 끊어지면 3초마다 자동 재연결 시도 (PLC가 오류 코드로 응답한 경우에는 연결을 유지)
- `/api/v1/plc/status`로 연결 상태 확인 가능

### 6. 시간 동기화 (time_sync)

- PLC 주소는 `config.yml`의 `plc.time_sync`에서 설정
- Linux: root 또는 `setcap cap_sys_time+ep ./coreplc-melsec` 필요
- Windows: 관리자 권한으로 실행 필요

---

## 테스트 시나리오

### 시나리오 1: 기본 읽기/쓰기

```bash
# 1. PLC 상태 확인
curl http://localhost:8000/api/v1/plc/status

# 2. D100부터 10개 읽기
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 10}'

# 3. D200 ~ D202에 데이터 쓰기
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D200", "values": [100, 200, 300]}'

# 4. 쓴 데이터 확인
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D200", "count": 3}'
```

### 시나리오 2: 여러 디바이스 읽기

```bash
# D 디바이스 읽기
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D1000", "count": 5}'

# M 디바이스 읽기
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "M100", "count": 10}'

# X 디바이스 읽기
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "X0", "count": 16}'
```

### 시나리오 3: 비트 / 더블 워드 / 문자열

```bash
# 비트 읽기 (M100부터 10비트)
curl -X POST http://localhost:8000/api/v1/plc/read/bit \
  -H "Content-Type: application/json" \
  -d '{"device": "M100", "count": 10}'

# 비트 쓰기 (M200 3비트)
curl -X POST http://localhost:8000/api/v1/plc/write/bit \
  -H "Content-Type: application/json" \
  -d '{"device": "M200", "values": [1, 0, 1]}'

# 더블 워드 읽기 (D100~D101 → 1개 u32)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 1}'

# 더블 워드 6개 (D100~D111)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 6}'

# 문자열 읽기 (D1000부터 20워드 → ASCII)
curl -X POST http://localhost:8000/api/v1/plc/read/string \
  -H "Content-Type: application/json" \
  -d '{"device": "D1000", "count": 20}'

# PLC 시각으로 PC 시각 동기화 (config에 time_sync 설정 필요)
curl -X POST http://localhost:8000/api/v1/plc/time_sync \
  -H "Content-Type: application/json" \
  -d '{}'
```

### 시나리오 4: 에러 처리 테스트

```bash
# 잘못된 count (0)
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 0}'

# 잘못된 count (1001)
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 1001}'

# 빈 values 배열
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D200", "values": []}'
```

---

## Postman Collection

Postman에서 사용할 수 있는 Collection 예제:

```json
{
  "info": {
    "name": "coreplc-melsec API",
    "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
  },
  "item": [
    {
      "name": "Health Check",
      "request": {
        "method": "GET",
        "header": [],
        "url": {
          "raw": "http://localhost:8000/api/v1/health",
          "protocol": "http",
          "host": ["localhost"],
          "port": "8000",
          "path": ["api", "v1", "health"]
        }
      }
    },
    {
      "name": "PLC Status",
      "request": {
        "method": "GET",
        "header": [],
        "url": {
          "raw": "http://localhost:8000/api/v1/plc/status",
          "protocol": "http",
          "host": ["localhost"],
          "port": "8000",
          "path": ["api", "v1", "plc", "status"]
        }
      }
    },
    {
      "name": "Read PLC Data",
      "request": {
        "method": "POST",
        "header": [
          {
            "key": "Content-Type",
            "value": "application/json"
          }
        ],
        "body": {
          "mode": "raw",
          "raw": "{\n  \"device\": \"D100\",\n  \"count\": 10\n}"
        },
        "url": {
          "raw": "http://localhost:8000/api/v1/plc/read/word",
          "protocol": "http",
          "host": ["localhost"],
          "port": "8000",
          "path": ["api", "v1", "plc", "read"]
        }
      }
    },
    {
      "name": "Write PLC Data",
      "request": {
        "method": "POST",
        "header": [
          {
            "key": "Content-Type",
            "value": "application/json"
          }
        ],
        "body": {
          "mode": "raw",
          "raw": "{\n  \"device\": \"D200\",\n  \"values\": [1, 2, 3, 4, 5]\n}"
        },
        "url": {
          "raw": "http://localhost:8000/api/v1/plc/write/word",
          "protocol": "http",
          "host": ["localhost"],
          "port": "8000",
          "path": ["api", "v1", "plc", "write"]
        }
      }
    },
    {
      "name": "Read Bits",
      "request": {
        "method": "POST",
        "header": [{ "key": "Content-Type", "value": "application/json" }],
        "body": { "mode": "raw", "raw": "{\n  \"device\": \"M100\",\n  \"count\": 16\n}" },
        "url": { "raw": "http://localhost:8000/api/v1/plc/read/bit", "host": ["localhost"], "port": "8000", "path": ["api", "v1", "plc", "read", "bit"] }
      }
    },
    {
      "name": "Write Bits",
      "request": {
        "method": "POST",
        "header": [{ "key": "Content-Type", "value": "application/json" }],
        "body": { "mode": "raw", "raw": "{\n  \"device\": \"M200\",\n  \"values\": [1, 0, 1]\n}" },
        "url": { "raw": "http://localhost:8000/api/v1/plc/write/bit", "host": ["localhost"], "port": "8000", "path": ["api", "v1", "plc", "write", "bit"] }
      }
    },
    {
      "name": "Read Double",
      "request": {
        "method": "POST",
        "header": [{ "key": "Content-Type", "value": "application/json" }],
        "body": { "mode": "raw", "raw": "{\n  \"device\": \"D100\",\n  \"count\": 6\n}" },
        "url": { "raw": "http://localhost:8000/api/v1/plc/read/dword", "host": ["localhost"], "port": "8000", "path": ["api", "v1", "plc", "read", "dword"] }
      }
    },
    {
      "name": "Read String",
      "request": {
        "method": "POST",
        "header": [{ "key": "Content-Type", "value": "application/json" }],
        "body": { "mode": "raw", "raw": "{\n  \"device\": \"D1000\",\n  \"count\": 20\n}" },
        "url": { "raw": "http://localhost:8000/api/v1/plc/read/string", "host": ["localhost"], "port": "8000", "path": ["api", "v1", "plc", "read", "string"] }
      }
    },
    {
      "name": "Time Sync",
      "request": {
        "method": "POST",
        "header": [{ "key": "Content-Type", "value": "application/json" }],
        "body": { "mode": "raw", "raw": "{}" },
        "url": { "raw": "http://localhost:8000/api/v1/plc/time_sync", "host": ["localhost"], "port": "8000", "path": ["api", "v1", "plc", "time_sync"] }
      }
    }
  ]
}
```

---

## 참고

- 서버 포트는 `res/config.yml`의 `server.port`로 설정됩니다 (기본값: 8000)
- PLC 연결 정보는 `res/config.yml`의 `plc` 섹션에서 설정됩니다
