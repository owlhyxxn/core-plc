# coreplc-modbus API 문서

**한국어** | [English](coreplc-modbus_API.en.md)

**Base URL**: `http://localhost:8000` (기본값, config.yml의 `server.port`로 변경 가능)

**API 버전**: v1

**Content-Type**: `application/json`

**인증**: 기본은 없음. `api.token`을 설정하면 `Authorization: Bearer <토큰>` 헤더 필요 ([설정 방법](../../coreplc/docs/API.md#인증))

---

## 엔드포인트 목록

| Method | Endpoint | 설명 |
|--------|----------|------|
| GET | `/api/v1/health` | 서버 헬스 체크 |
| GET | `/api/v1/modbus/status` | MODBUS 연결 상태 확인 |
| POST | `/api/v1/modbus/read` | MODBUS Holding Registers 읽기 |
| POST | `/api/v1/modbus/write` | MODBUS Holding Registers 쓰기 |
| POST | `/api/v1/modbus/time_sync` | Holding Register에서 시간 읽어 PC 시각 동기화 |

다른 프로토콜과 같은 공통 API(`/api/v1/plc/*`)도 사용할 수 있습니다. 이때 `device`는 다음과 같이 적습니다. 형식은 [공통 API 문서](../../coreplc/docs/API.md)를 참고하세요.

| 영역 | 표기 | API |
|------|------|-----|
| Holding Register | `100` 또는 `HR100` | 워드, 더블 워드, 문자열 읽기와 워드, 더블 워드 쓰기 |
| Input Register | `IR100` | 워드, 더블 워드, 문자열 읽기 |
| Coil | `C100` | 비트 읽기/쓰기 |
| Discrete Input | `DI100` | 비트 읽기 |

번호는 0부터 시작하는 실제 주소입니다. 매뉴얼의 40001번은 `HR0`입니다. **주소가 하나 어긋나도 오류 없이 옆 값을 읽고 쓰므로** 알고 있는 값을 읽어 먼저 확인하세요.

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

---

## 2. MODBUS 연결 상태 확인

MODBUS 디바이스와의 연결 상태를 확인합니다.

### 요청

```http
GET /api/v1/modbus/status
```

### 응답

**성공 (200 OK)**

```json
{
  "connected": true,
  "host": "192.168.1.100",
  "port": 502
}
```

| 필드 | 타입 | 설명 |
|------|------|------|
| `connected` | boolean | 장치에 새로 접속할 수 있는지 (조회할 때마다 접속해 봄). 통신에 쓰는 연결의 상태는 `/api/v1/plc/status`로 확인 |
| `host` | string | MODBUS 디바이스 호스트 주소 |
| `port` | number | MODBUS 포트 번호 (기본값: 502) |

### 예제

#### cURL

```bash
curl http://localhost:8000/api/v1/modbus/status
```

---

## 3. MODBUS 데이터 읽기

MODBUS Holding Registers에서 데이터를 읽습니다.

### 요청

```http
POST /api/v1/modbus/read
Content-Type: application/json
```

**Request Body**

```json
{
  "address": 0,
  "count": 10,
  "data_type": "word"
}
```

| 필드 | 타입 | 필수 | 설명 |
|------|------|------|------|
| `address` | number | ✅ | 시작 레지스터 주소 (0-65535) |
| `count` | number | ✅ | 읽을 레지스터 개수 (1-1000) |
| `data_type` | string | ❌ | 데이터 타입 (기본값: "word", 현재는 word만 지원) |

**참고**: MODBUS는 Function Code 3 (Read Holding Registers)를 사용합니다.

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
  "error": "MODBUS read error: IllegalDataAddress",
  "status": 502
}
```

### 예제

#### cURL

```bash
# 기본 읽기
curl -X POST http://localhost:8000/api/v1/modbus/read \
  -H "Content-Type: application/json" \
  -d '{
    "address": 0,
    "count": 10
  }'

# 다른 주소에서 읽기
curl -X POST http://localhost:8000/api/v1/modbus/read \
  -H "Content-Type: application/json" \
  -d '{"address": 100, "count": 5}'
```

#### Postman

- **Method**: `POST`
- **URL**: `http://localhost:8000/api/v1/modbus/read`
- **Headers**: 
  - `Content-Type: application/json`
- **Body** (raw JSON):
```json
{
  "address": 0,
  "count": 10,
  "data_type": "word"
}
```

#### JavaScript (fetch)

```javascript
const response = await fetch('http://localhost:8000/api/v1/modbus/read', {
  method: 'POST',
  headers: {
    'Content-Type': 'application/json',
  },
  body: JSON.stringify({
    address: 0,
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

url = "http://localhost:8000/api/v1/modbus/read"
payload = {
    "address": 0,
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

## 4. MODBUS 데이터 쓰기

MODBUS Holding Registers에 데이터를 씁니다.

### 요청

```http
POST /api/v1/modbus/write
Content-Type: application/json
```

**Request Body**

```json
{
  "address": 0,
  "values": [1, 2, 3, 4, 5],
  "data_type": "word"
}
```

| 필드 | 타입 | 필수 | 설명 |
|------|------|------|------|
| `address` | number | ✅ | 시작 레지스터 주소 (0-65535) |
| `values` | array<number> | ✅ | 쓸 데이터 배열 (1-1000개, u16 값) |
| `data_type` | string | ❌ | 데이터 타입 (기본값: "word", 현재는 word만 지원) |

**참고**: MODBUS는 Function Code 16 (Write Multiple Holding Registers)를 사용합니다.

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

**에러 (502 Bad Gateway)**: 연결이 끊겼거나 장치가 쓰기를 거부함 (예: `MODBUS write error: IllegalDataAddress`)

### 예제

#### cURL

```bash
# 기본 쓰기
curl -X POST http://localhost:8000/api/v1/modbus/write \
  -H "Content-Type: application/json" \
  -d '{
    "address": 0,
    "values": [1, 2, 3, 4, 5]
  }'

# 여러 값 쓰기
curl -X POST http://localhost:8000/api/v1/modbus/write \
  -H "Content-Type: application/json" \
  -d '{
    "address": 100,
    "values": [100, 200, 300, 400, 500]
  }'
```

#### Postman

- **Method**: `POST`
- **URL**: `http://localhost:8000/api/v1/modbus/write`
- **Headers**: 
  - `Content-Type: application/json`
- **Body** (raw JSON):
```json
{
  "address": 0,
  "values": [1, 2, 3, 4, 5],
  "data_type": "word"
}
```

#### JavaScript (fetch)

```javascript
const response = await fetch('http://localhost:8000/api/v1/modbus/write', {
  method: 'POST',
  headers: {
    'Content-Type': 'application/json',
  },
  body: JSON.stringify({
    address: 0,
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

---

## 5. 시간 동기화 (time_sync)

config 주소(예: 1000~1006)에서 연·월·일·시·분·초·밀리초를 읽어, PC(서버) 시스템 시각을 해당 값으로 설정합니다. Linux에서는 root 또는 CAP_SYS_TIME, Windows에서는 관리자 권한이 필요합니다.

### 요청

```http
POST /api/v1/modbus/time_sync
Content-Type: application/json
```

**Request Body**

```json
{}
```

요청 본문은 없거나 빈 객체 `{}`를 보냅니다. Holding Register 주소는 `config.yml`의 `modbus.time_sync`에서 읽습니다.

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
| `timestamp` | string | MODBUS에서 읽어 설정한 시각 (ISO 8601) |
| `values` | object | 컴포넌트별 변환된 값 (year, month, day, hour, minute, second, millisecond) |

### 예제 (cURL)

```bash
curl -X POST http://localhost:8000/api/v1/modbus/time_sync \
  -H "Content-Type: application/json" \
  -d '{}'
```

### config 설정 (`modbus.time_sync`)

| 필드 | 설명 |
|------|------|
| `year`, `month`, `day`, `hour`, `minute`, `second`, `millisecond` | 각 컴포넌트별 `address`(레지스터 주소), `count` 설정 |
| `address` | Holding Register 시작 주소 (0-65535) |
| `count` | 해당 컴포넌트를 읽을 레지스터 수 (첫 워드를 값으로 사용) |

### 권한

| OS | 필요한 권한 |
|----|-------------|
| Linux | root 또는 `setcap cap_sys_time+ep ./coreplc-modbus` |
| Windows | 관리자 권한으로 실행 |

### 에러

- `time_sync config not configured` (400): config에 `modbus.time_sync` 미설정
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
| 408 | 타임아웃 (요청 처리 시간 초과). 쓰기는 장치에 이미 반영됐을 수 있으므로 값을 읽어 확인 |
| 500 | 내부 서버 에러 |
| 502 | MODBUS 연결 끊김, 통신 오류, 장치가 요청을 거부 |
| 503 | 대기 중인 요청이 너무 많음 |

---

## 주의사항

### 1. 큐 기반 처리

MODBUS 통신의 특성상 동시 다중 처리가 불가능하므로, 모든 요청은 큐를 통해 순차적으로 처리됩니다.

- 응답은 MODBUS 통신이 끝난 뒤 반환됩니다
- 실제 MODBUS 통신은 백그라운드 워커가 순차적으로 처리합니다
- 큐가 가득 차면 요청이 거부될 수 있습니다 (기본 큐 크기: 100)

### 2. 타임아웃

- 기본 타임아웃: 5초 (config.yml의 `modbus.connection.timeout_ms`로 설정 가능)
- 타임아웃 발생 시 408 Request Timeout 응답

### 3. 레지스터 주소

- MODBUS는 0부터 시작하는 주소를 사용합니다
- 주소 범위: 0-65535
- `/api/v1/modbus/*`는 Holding Registers만 지원 (Function Code 3, 16)

### 4. 데이터 범위

- 읽기: `count`는 1-1000 사이
- 쓰기: `values` 배열은 1-1000개 항목
- 읽기 125개, 쓰기 123개를 넘으면 여러 번에 나눠 통신합니다. 앞뒤 값의 시점이 조금 다를 수 있고, 쓰기는 중간에 실패하면 앞부분만 반영됩니다
- 데이터 값: u16 범위 (0-65535)

### 5. Slave ID

- config.yml의 `modbus.connection.slave_id`로 설정 (기본값: 1)
- MODBUS TCP에서 사용하는 Unit Identifier

### 6. 연결 관리

- 서버 시작 시 자동으로 MODBUS 디바이스에 연결 시도
- 연결이 끊어지면 3초마다 자동 재연결 시도 (장치가 요청을 거부한 경우에는 연결을 유지)
- `/api/v1/modbus/status`로 연결 상태 확인 가능

### 7. 시간 동기화 (time_sync)

- Holding Register 주소는 `config.yml`의 `modbus.time_sync`에서 설정
- Linux: root 또는 `setcap cap_sys_time+ep ./coreplc-modbus` 필요
- Windows: 관리자 권한으로 실행 필요

---

## coreplc-server와의 차이점

coreplc-server는 7개 프로토콜을 지원하는 통합 서버이고, coreplc-modbus는 MODBUS TCP만 지원합니다. coreplc-server에서도 `protocol: modbus`로 설정하면 이 문서의 API를 그대로 쓸 수 있습니다.

| 항목 | coreplc-server | coreplc-modbus |
|------|-----------|--------------|
| 프로토콜 | 7개 중 선택 (`plc.connection.protocol`) | MODBUS TCP |
| 연결 설정 | `plc.connection` | `modbus.connection` |
| 시각 동기화 설정 | `plc.time_sync` | `modbus.time_sync` |
| `/api/v1/modbus/*` | `protocol: modbus`일 때만 | 항상 |
| 환경 변수 | [공통 API 문서](../../coreplc/docs/API.md#환경-변수)의 첫 번째 표 | `API_TOKEN`만 |
| `res/config.yml`을 찾는 순서 | 실행 파일 폴더, 현재 폴더 | 현재 폴더, 실행 파일 폴더 |

---

## 테스트 시나리오

### 시나리오 1: 기본 읽기/쓰기

```bash
# 1. MODBUS 상태 확인
curl http://localhost:8000/api/v1/modbus/status

# 2. 주소 0부터 10개 읽기
curl -X POST http://localhost:8000/api/v1/modbus/read \
  -H "Content-Type: application/json" \
  -d '{"address": 0, "count": 10}'

# 3. 주소 0에 데이터 쓰기
curl -X POST http://localhost:8000/api/v1/modbus/write \
  -H "Content-Type: application/json" \
  -d '{"address": 0, "values": [100, 200, 300]}'

# 4. 쓴 데이터 확인
curl -X POST http://localhost:8000/api/v1/modbus/read \
  -H "Content-Type: application/json" \
  -d '{"address": 0, "count": 3}'
```

### 시나리오 2: 여러 주소 읽기

```bash
# 주소 0에서 읽기
curl -X POST http://localhost:8000/api/v1/modbus/read \
  -H "Content-Type: application/json" \
  -d '{"address": 0, "count": 5}'

# 주소 100에서 읽기
curl -X POST http://localhost:8000/api/v1/modbus/read \
  -H "Content-Type: application/json" \
  -d '{"address": 100, "count": 10}'
```

### 시나리오 3: 시간 동기화

```bash
# Holding Register에서 시간 읽어 PC 시각 동기화 (config에 time_sync 설정 필요)
curl -X POST http://localhost:8000/api/v1/modbus/time_sync \
  -H "Content-Type: application/json" \
  -d '{}'
```

---

## 참고

- 서버 포트는 `res/config.yml`의 `server.port`로 설정됩니다 (기본값: 8000)
- MODBUS 연결 정보는 `res/config.yml`의 `modbus` 섹션에서 설정됩니다
- MODBUS TCP 표준 포트: 502
