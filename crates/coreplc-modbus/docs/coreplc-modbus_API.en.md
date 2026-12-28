# coreplc-modbus API

**English** | [한국어](coreplc-modbus_API.md)

**Base URL**: `http://localhost:8000` (default; can be changed with `server.port` in config.yml)

**API version**: v1

**Content-Type**: `application/json`

**Authentication**: off by default. If `api.token` is set, requests need the `Authorization: Bearer <token>` header ([how to set it up](../../coreplc/docs/API.en.md#authentication))

---

## Endpoints

| Method | Endpoint | Description |
|--------|----------|------|
| GET | `/api/v1/health` | Server health check |
| GET | `/api/v1/modbus/status` | MODBUS connection status |
| POST | `/api/v1/modbus/read` | Read MODBUS Holding Registers |
| POST | `/api/v1/modbus/write` | Write MODBUS Holding Registers |
| POST | `/api/v1/modbus/time_sync` | Read the time from Holding Registers and set the PC clock |

The common API shared with the other protocols (`/api/v1/plc/*`) is also available. Write `device` as shown below. For the format, see the [common API doc](../../coreplc/docs/API.en.md).

| Area | Notation | API |
|------|------|-----|
| Holding Register | `100` or `HR100` | read words, double words and strings; write words and double words |
| Input Register | `IR100` | read words, double words and strings |
| Coil | `C100` | read and write bits |
| Discrete Input | `DI100` | read bits |

Numbers are actual addresses starting from 0. Number 40001 in a manual is `HR0`. **If the address is off by one, the neighboring value is read or written without any error**, so read a value you already know first to check.

---

## 1. Health check

Checks that the server is running normally.

### Request

```http
GET /api/v1/health
```

### Response

**Success (200 OK)**

```json
{
  "status": "ok",
  "timestamp": "2026-01-27T12:00:00.000Z"
}
```

### Examples

#### cURL

```bash
curl http://localhost:8000/api/v1/health
```

#### Postman

- **Method**: `GET`
- **URL**: `http://localhost:8000/api/v1/health`

---

## 2. MODBUS connection status

Checks the connection to the MODBUS device.

### Request

```http
GET /api/v1/modbus/status
```

### Response

**Success (200 OK)**

```json
{
  "connected": true,
  "host": "192.168.1.100",
  "port": 502
}
```

| Field | Type | Description |
|------|------|------|
| `connected` | boolean | Whether a new connection to the device can be made (it tries to connect on every call). For the state of the connection used for communication, use `/api/v1/plc/status` |
| `host` | string | MODBUS device host address |
| `port` | number | MODBUS port number (default: 502) |

### Examples

#### cURL

```bash
curl http://localhost:8000/api/v1/modbus/status
```

---

## 3. Read MODBUS data

Reads data from MODBUS Holding Registers.

### Request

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

| Field | Type | Required | Description |
|------|------|------|------|
| `address` | number | ✅ | Start register address (0-65535) |
| `count` | number | ✅ | Number of registers to read (1-1000) |
| `data_type` | string | ❌ | Data type (default: "word"; only word is supported for now) |

**Note**: uses MODBUS Function Code 3 (Read Holding Registers).

### Response

**Success (200 OK)**

```json
{
  "success": true,
  "data": [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
  "timestamp": "2026-01-27T12:00:00.000Z"
}
```

| Field | Type | Description |
|------|------|------|
| `success` | boolean | Whether the request succeeded |
| `data` | array<number> | Array of values read (u16) |
| `timestamp` | string | Response time (ISO 8601) |

**Error (400 Bad Request)**

```json
{
  "error": "count must be between 1 and 1000",
  "status": 400
}
```

**Error (502 Bad Gateway)**

```json
{
  "error": "MODBUS read error: IllegalDataAddress",
  "status": 502
}
```

### Examples

#### cURL

```bash
# Basic read
curl -X POST http://localhost:8000/api/v1/modbus/read \
  -H "Content-Type: application/json" \
  -d '{
    "address": 0,
    "count": 10
  }'

# Read from another address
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
  console.log('Data:', data.data);
} else {
  console.error('Error:', data.error);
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
    print(f"Data: {data['data']}")
else:
    print(f"Error: {data.get('error')}")
```

---

## 4. Write MODBUS data

Writes data to MODBUS Holding Registers.

### Request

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

| Field | Type | Required | Description |
|------|------|------|------|
| `address` | number | ✅ | Start register address (0-65535) |
| `values` | array<number> | ✅ | Data to write (1-1000 u16 values) |
| `data_type` | string | ❌ | Data type (default: "word"; only word is supported for now) |

**Note**: uses MODBUS Function Code 16 (Write Multiple Holding Registers).

### Response

**Success (200 OK)**

```json
{
  "success": true,
  "timestamp": "2026-01-27T12:00:00.000Z"
}
```

| Field | Type | Description |
|------|------|------|
| `success` | boolean | Whether the request succeeded |
| `timestamp` | string | Response time (ISO 8601) |

**Error (400 Bad Request)**

```json
{
  "error": "values must be between 1 and 1000 items",
  "status": 400
}
```

**Error (502 Bad Gateway)**: the connection was lost or the device rejected the write (e.g. `MODBUS write error: IllegalDataAddress`)

### Examples

#### cURL

```bash
# Basic write
curl -X POST http://localhost:8000/api/v1/modbus/write \
  -H "Content-Type: application/json" \
  -d '{
    "address": 0,
    "values": [1, 2, 3, 4, 5]
  }'

# Write multiple values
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
  console.log('Write succeeded');
} else {
  console.error('Error:', data.error);
}
```

---

## 5. Time synchronization (time_sync)

Reads the year, month, day, hour, minute, second and millisecond from the addresses in the config (e.g. 1000 to 1006) and sets the system clock of the PC (server) to that time. Requires root or CAP_SYS_TIME on Linux, and administrator rights on Windows.

### Request

```http
POST /api/v1/modbus/time_sync
Content-Type: application/json
```

**Request Body**

```json
{}
```

Send no body or an empty object `{}`. The Holding Register addresses are read from `modbus.time_sync` in `config.yml`.

### Response

**Success (200 OK)**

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

| Field | Type | Description |
|------|------|------|
| `success` | boolean | Whether the request succeeded |
| `timestamp` | string | Time read over MODBUS and applied (ISO 8601) |
| `values` | object | Converted value of each component (year, month, day, hour, minute, second, millisecond) |

### Example (cURL)

```bash
curl -X POST http://localhost:8000/api/v1/modbus/time_sync \
  -H "Content-Type: application/json" \
  -d '{}'
```

### Config (`modbus.time_sync`)

| Field | Description |
|------|------|
| `year`, `month`, `day`, `hour`, `minute`, `second`, `millisecond` | `address` (register address) and `count` of each component |
| `address` | Start address of the Holding Register (0-65535) |
| `count` | Number of registers to read for the component (the first word is used as the value) |

### Permissions

| OS | Required permission |
|----|-------------|
| Linux | root or `setcap cap_sys_time+ep ./coreplc-modbus` |
| Windows | Run as administrator |

### Errors

- `time_sync config not configured` (400): `modbus.time_sync` is not set in the config
- `clock_settime failed: Operation not permitted` (500): insufficient permission on Linux
- `SetLocalTime failed` (500): insufficient permission on Windows

---

## Error codes

### HTTP status codes

| Code | Description |
|------|------|
| 200 | Success |
| 400 | Bad request (parameter validation failed) |
| 401 | Token missing or wrong (when `api.token` is set) |
| 408 | Timeout (the request took too long). A write may already have reached the device, so read the value back to check |
| 500 | Internal server error |
| 502 | MODBUS disconnected, communication error, or the device rejected the request |
| 503 | Too many pending requests |

---

## Notes

### 1. Queue-based processing

MODBUS communication cannot handle several requests at once, so all requests go through a queue and are processed one at a time.

- The response is returned after the MODBUS communication has finished
- A background worker handles the actual MODBUS communication one request at a time
- Requests may be rejected when the queue is full (default queue size: 100)

### 2. Timeout

- Default timeout: 5 seconds (set with `modbus.connection.timeout_ms` in config.yml)
- A timeout returns 408 Request Timeout

### 3. Register addresses

- MODBUS addresses start from 0
- Address range: 0-65535
- `/api/v1/modbus/*` supports only Holding Registers (Function Code 3, 16)

### 4. Data ranges

- Read: `count` from 1 to 1000
- Write: 1-1000 items in the `values` array
- Reads over 125 and writes over 123 registers are split into several exchanges. Values may come from slightly different moments, and if a write fails partway, only the first part is applied
- Data values: u16 range (0-65535)

### 5. Slave ID

- Set with `modbus.connection.slave_id` in config.yml (default: 1)
- The Unit Identifier used in MODBUS TCP

### 6. Connection management

- Connects to the MODBUS device automatically when the server starts
- Reconnects automatically every 3 seconds after a disconnect (the connection is kept when the device rejects a request)
- Check the connection with `/api/v1/modbus/status`

### 7. Time synchronization (time_sync)

- Set the Holding Register addresses in `modbus.time_sync` in `config.yml`
- Linux: requires root or `setcap cap_sys_time+ep ./coreplc-modbus`
- Windows: must be run as administrator

---

## Differences from coreplc-server

coreplc-server is an integrated server that supports seven protocols, while coreplc-modbus supports only MODBUS TCP. With `protocol: modbus`, the API in this document also works on coreplc-server.

| Item | coreplc-server | coreplc-modbus |
|------|-----------|--------------|
| Protocol | one of seven (`plc.connection.protocol`) | MODBUS TCP |
| Connection settings | `plc.connection` | `modbus.connection` |
| Time synchronization settings | `plc.time_sync` | `modbus.time_sync` |
| `/api/v1/modbus/*` | only with `protocol: modbus` | always |
| Environment variables | first table in the [common API doc](../../coreplc/docs/API.en.md#environment-variables) | only `API_TOKEN` |
| Where `res/config.yml` is looked for | executable folder, then current folder | current folder, then executable folder |

---

## Test scenarios

### Scenario 1: Basic read and write

```bash
# 1. Check the MODBUS status
curl http://localhost:8000/api/v1/modbus/status

# 2. Read 10 registers from address 0
curl -X POST http://localhost:8000/api/v1/modbus/read \
  -H "Content-Type: application/json" \
  -d '{"address": 0, "count": 10}'

# 3. Write data to address 0
curl -X POST http://localhost:8000/api/v1/modbus/write \
  -H "Content-Type: application/json" \
  -d '{"address": 0, "values": [100, 200, 300]}'

# 4. Check the written data
curl -X POST http://localhost:8000/api/v1/modbus/read \
  -H "Content-Type: application/json" \
  -d '{"address": 0, "count": 3}'
```

### Scenario 2: Reading several addresses

```bash
# Read from address 0
curl -X POST http://localhost:8000/api/v1/modbus/read \
  -H "Content-Type: application/json" \
  -d '{"address": 0, "count": 5}'

# Read from address 100
curl -X POST http://localhost:8000/api/v1/modbus/read \
  -H "Content-Type: application/json" \
  -d '{"address": 100, "count": 10}'
```

### Scenario 3: Time synchronization

```bash
# Read the time from Holding Registers and set the PC clock (time_sync must be set in the config)
curl -X POST http://localhost:8000/api/v1/modbus/time_sync \
  -H "Content-Type: application/json" \
  -d '{}'
```

---

## See also

- The server port is set with `server.port` in `res/config.yml` (default: 8000)
- The MODBUS connection is set in the `modbus` section of `res/config.yml`
- Standard MODBUS TCP port: 502
