# coreplc-melsec API

**English** | [한국어](coreplc-melsec_API.md)

**Base URL**: `http://localhost:8000` (default; change it with `server.port` in config.yml)

**API version**: v1

**Content-Type**: `application/json`

**Authentication**: off by default. If `api.token` is set, requests need the `Authorization: Bearer <token>` header ([how to set it up](../../coreplc/docs/API.en.md#authentication))

---

## Endpoints

| Method | Endpoint | Description |
|--------|----------|------|
| GET | `/api/v1/health` | Server health check |
| GET | `/api/v1/plc/status` | PLC connection status |
| POST | `/api/v1/plc/read/word` | Read words (16-bit) |
| POST | `/api/v1/plc/read/bit` | Read bit devices (M, X, Y, etc.) |
| POST | `/api/v1/plc/read/dword` | Read double words (32-bit) |
| POST | `/api/v1/plc/read/string` | Read a string (ASCII) |
| POST | `/api/v1/plc/write/word` | Write words (16-bit) |
| POST | `/api/v1/plc/write/bit` | Write bit devices |
| POST | `/api/v1/plc/write/dword` | Write double words (32-bit) (`device`, 1-500 `values`) |
| POST | `/api/v1/plc/time_sync` | Read the time from the PLC and set the PC clock |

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
- **Headers**: none

#### JavaScript (fetch)

```javascript
const response = await fetch('http://localhost:8000/api/v1/health');
const data = await response.json();
console.log(data);
```

---

## 2. PLC connection status

Checks the connection to the PLC.

### Request

```http
GET /api/v1/plc/status
```

### Response

**Success (200 OK)**

```json
{
  "connected": true,
  "protocol": "MELSEC",
  "host": "192.168.1.5",
  "port": 1050
}
```

| Field | Type | Description |
|------|------|------|
| `connected` | boolean | PLC connection status (true: connected, false: not connected) |
| `protocol` | string | Protocol name |
| `host` | string | PLC host address |
| `port` | number | PLC port number |

### Examples

#### cURL

```bash
curl http://localhost:8000/api/v1/plc/status
```

#### Postman

- **Method**: `GET`
- **URL**: `http://localhost:8000/api/v1/plc/status`
- **Headers**: none

#### JavaScript (fetch)

```javascript
const response = await fetch('http://localhost:8000/api/v1/plc/status');
const data = await response.json();
console.log(`PLC connection: ${data.connected ? 'connected' : 'not connected'}`);
```

---

## 3. Read words (read/word)

Reads word (16-bit) data from PLC devices.

### Request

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

| Field | Type | Required | Description |
|------|------|------|------|
| `device` | string | ✅ | Device address (e.g. "D100", "M200", "X0", "Y10") |
| `count` | number | ✅ | Number of words to read (1-1000) |

**Supported device types**:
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
  "error": "PLC returned error code: 0xC051",
  "status": 502
}
```

**Error (408 Request Timeout)**

```json
{
  "error": "Request timeout",
  "status": 408
}
```

### Examples

#### cURL

```bash
# Basic read
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 10}'

# Reading other devices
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
  console.log('Data:', data.data);
} else {
  console.error('Error:', data.error);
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
    print(f"Data: {data['data']}")
else:
    print(f"Error: {data.get('error')}")
```

---

## 4. Write words (write/word)

Writes word (16-bit) data to PLC devices.

### Request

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

| Field | Type | Required | Description |
|------|------|------|------|
| `device` | string | ✅ | Device address (e.g. "D200", "M100") |
| `values` | array<number> | ✅ | Words to write (1-1000 u16 values) |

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

**Error (502 Bad Gateway)**

```json
{
  "error": "PLC returned error code: 0xC051",
  "status": 502
}
```

**Error (408 Request Timeout)**

```json
{
  "error": "Request timeout",
  "status": 408
}
```

### Examples

#### cURL

```bash
# Basic write - single address, D200
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D200", "values": [1]}'

# Multiple values - D1000 to D1005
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
  console.log('Write succeeded');
} else {
  console.error('Error:', data.error);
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
    print("Write succeeded")
else:
    print(f"Error: {data.get('error')}")
```

---

## 5. Read bits (read/bit)

Reads data bit by bit from bit devices (M, X, Y, L, F, B, SM, etc.). Internally, the same addresses are read with a word batch read and then converted to bits.

### Request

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

| Field | Type | Required | Description |
|------|------|------|------|
| `device` | string | ✅ | Bit device address (e.g. "M100", "X0", "Y10") |
| `count` | number | ✅ | Number of bits to read (1-1000) |

### Response

**Success (200 OK)**

```json
{
  "success": true,
  "data": [1, 0, 1, 1, 0, 0, 0, 0, 0, 0],
  "timestamp": "2026-02-06T10:00:00.000Z"
}
```

| Field | Type | Description |
|------|------|------|
| `success` | boolean | Whether the request succeeded |
| `data` | array<number> | Array of bit values (0=OFF, 1=ON). Index 0 is the first device (LSB) |
| `timestamp` | string | Response time (ISO 8601) |

### Example (cURL)

```bash
curl -X POST http://localhost:8000/api/v1/plc/read/bit \
  -H "Content-Type: application/json" \
  -d '{"device": "M100", "count": 16}'
```

---

## 6. Write bits (write/bit)

Writes data bit by bit to bit devices. Internally this uses a word batch write. When only some bits of a word are written, the word is read, modified and written back so that the other bits are preserved.

### Request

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

| Field | Type | Required | Description |
|------|------|------|------|
| `device` | string | ✅ | Bit device address |
| `values` | array<number> | ✅ | Bits to write (1-1000 values, 0=OFF, 1=ON). Only 0 or 1 is allowed |

### Response

**Success (200 OK)**

```json
{
  "success": true,
  "timestamp": "2026-02-06T10:00:00.000Z"
}
```

### Example (cURL)

```bash
curl -X POST http://localhost:8000/api/v1/plc/write/bit \
  -H "Content-Type: application/json" \
  -d '{"device": "M200", "values": [1, 0, 1]}'
```

---

## 7. Read double words (read/dword)

Reads **two consecutive words** starting at the given device as one 32-bit value. With `count`, it reads `count*2` words and returns an array of `count` u32 values.

### Request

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

| Field | Type | Required | Description |
|------|------|------|------|
| `device` | string | ✅ | Device address (word device, e.g. D100) |
| `count` | number | ❌ | Number of double words to read (default 1, 1-500). With count=6, 12 words (D100 to D111) are read and 6 u32 values are returned |

**How words are combined**: first word = lower 16 bits of the 32-bit value, next word = upper 16 bits (little-endian).  
`value = (words[0] as u32) | ((words[1] as u32) << 16)`

### Response

**Success (200 OK)**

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

| Field | Type | Description |
|------|------|------|
| `data` | array<number> | Array of 32-bit values (u32) |

### Example (cURL)

```bash
# 1 double word (D100, D101 → one u32)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 1}'

# 6 double words (D100 to D111 → six u32)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 6}'
```

---

## 8. Read a string (read/string)

Reads **count words** starting at the given device, interprets each word as ASCII characters and joins them into one string. Each word gives two bytes, lower byte first and then upper byte. **Null (0x00) bytes are removed.**

### Request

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

| Field | Type | Required | Description |
|------|------|------|------|
| `device` | string | ✅ | Device address (word device, e.g. D1000) |
| `count` | number | ✅ | Number of words to read (1-1000). count=20 gives up to 40 characters (2 bytes per word) |

### Response

**Success (200 OK)**

```json
{
  "success": true,
  "data": "HEL48",
  "timestamp": "2026-02-06T10:00:00.000Z"
}
```

| Field | Type | Description |
|------|------|------|
| `data` | string | ASCII string extracted from the words. Nulls (0x00) are removed |

### Example (cURL)

```bash
curl -X POST http://localhost:8000/api/v1/plc/read/string \
  -H "Content-Type: application/json" \
  -d '{"device": "D1000", "count": 5}'
```

---

## 9. Time synchronization (time_sync)

Reads the year, month, day, hour, minute, second and millisecond from the PLC addresses in the config (such as D1000 to D1006) and sets the system clock of the PC (server) to that time. Requires root or CAP_SYS_TIME on Linux, and administrator rights on Windows.

### Request

```http
POST /api/v1/plc/time_sync
Content-Type: application/json
```

**Request Body**

```json
{}
```

Send no body or an empty object `{}`. The PLC addresses are read from `plc.time_sync` in `config.yml`.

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
| `timestamp` | string | Time read from the PLC and applied (ISO 8601) |
| `values` | object | Converted value of each component (year, month, day, hour, minute, second, millisecond) |

### Example (cURL)

```bash
curl -X POST http://localhost:8000/api/v1/plc/time_sync \
  -H "Content-Type: application/json" \
  -d '{}'
```

### Config (`plc.time_sync`)

| Field | Description |
|------|------|
| `year`, `month`, `day`, `hour`, `minute`, `second`, `millisecond` | `device` and `count` of each component |
| `count` | Number of words to read for the component (the first word is used as the value) |

### Permissions

| OS | Required permission |
|----|-------------|
| Linux | root or `setcap cap_sys_time+ep ./coreplc-melsec` |
| Windows | Run as administrator |

### Errors

- `time_sync config not configured` (400): `plc.time_sync` is not set in the config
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
| 408 | Timeout (the request took too long). A write may already have reached the PLC, so read the value back to check |
| 500 | Internal server error |
| 502 | PLC disconnected, communication error, or the PLC replied with an error code |
| 503 | Too many pending requests |

### PLC error codes

Common error codes during PLC communication:

| Code | Description |
|------|------|
| 0x0000 | Success |
| 0xC051 | Wrong command or subcommand |
| 0xC054 | Number of points to read or write is out of range |
| 0xC059 | Wrong or unsupported command or subcommand |
| 0xCF20 | The PLC is busy with another operation |
| 0xCF30 | Server not found |
| 0xCF31 | Timeout error |

---

## Notes

### 1. Queue-based processing

PLC communication cannot handle several requests at once, so all requests go through a queue and are processed one at a time.

- The response is returned after the PLC communication has finished
- A background worker handles the actual PLC communication one request at a time
- Requests may be rejected when the queue is full (default queue size: 100)

### 2. Timeout

- Default timeout: 5 seconds (set with `plc.timeout_ms` in config.yml)
- A timeout returns 408 Request Timeout

### 3. Device address format

- Device type + address (e.g. "D100", "M200", "X0", "Y10")
- **X and Y devices**: addresses are **hexadecimal** (e.g. `Y0` to `YF`, `Y10`, `Y1F`, `X0` to `XF`, `X10`)
  - Y0=0, Y1=1, … YF=15, Y10=16 (bit number), Y20=32, …
- **Other devices (D, M, etc.)**: addresses are **decimal** (e.g. D100, M200)
- **B and W devices**: numbered in hexadecimal on the PLC, but this API reads them as **decimal**. To access W100 on the PLC, request `W256`
- Addresses must be plain numbers (e.g. "D100" ✅, "D100.0" ❌)

### 4. Data ranges

- **read**: `count` 1-1000, values are u16 (0-65535)
- **write**: 1-1000 `values`, u16
- **read/bit**: `count` 1-1000
- **write/bit**: 1-1000 `values`
- **read/dword**: `count` 1-500 (default 1), returns an array of u32
- **read/string**: `count` 1-1000 (number of words)
- Requests over 960 words are split into several exchanges. Values may come from slightly different moments, and if a write fails partway, only the first part is applied

### 5. Connection management

- Connects to the PLC automatically when the server starts
- Reconnects automatically every 3 seconds after a disconnect (the connection is kept when the PLC replies with an error code)
- Check the connection with `/api/v1/plc/status`

### 6. Time synchronization (time_sync)

- Set the PLC addresses in `plc.time_sync` in `config.yml`
- Linux: requires root or `setcap cap_sys_time+ep ./coreplc-melsec`
- Windows: must be run as administrator

---

## Test scenarios

### Scenario 1: Basic read and write

```bash
# 1. Check the PLC status
curl http://localhost:8000/api/v1/plc/status

# 2. Read 10 words from D100
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 10}'

# 3. Write to D200 through D202
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D200", "values": [100, 200, 300]}'

# 4. Check the written data
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D200", "count": 3}'
```

### Scenario 2: Reading several devices

```bash
# Read D devices
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D1000", "count": 5}'

# Read M devices
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "M100", "count": 10}'

# Read X devices
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "X0", "count": 16}'
```

### Scenario 3: Bits, double words and strings

```bash
# Read bits (10 bits from M100)
curl -X POST http://localhost:8000/api/v1/plc/read/bit \
  -H "Content-Type: application/json" \
  -d '{"device": "M100", "count": 10}'

# Write bits (3 bits from M200)
curl -X POST http://localhost:8000/api/v1/plc/write/bit \
  -H "Content-Type: application/json" \
  -d '{"device": "M200", "values": [1, 0, 1]}'

# Read a double word (D100, D101 → one u32)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 1}'

# Read 6 double words (D100 to D111)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 6}'

# Read a string (20 words from D1000 → ASCII)
curl -X POST http://localhost:8000/api/v1/plc/read/string \
  -H "Content-Type: application/json" \
  -d '{"device": "D1000", "count": 20}'

# Set the PC clock from the PLC clock (time_sync must be set in the config)
curl -X POST http://localhost:8000/api/v1/plc/time_sync \
  -H "Content-Type: application/json" \
  -d '{}'
```

### Scenario 4: Error handling

```bash
# Invalid count (0)
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 0}'

# Invalid count (1001)
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D100", "count": 1001}'

# Empty values array
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" \
  -d '{"device": "D200", "values": []}'
```

---

## Postman Collection

Example collection for Postman:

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

## See also

- The server port is set with `server.port` in `res/config.yml` (default: 8000)
- The PLC connection is set in the `plc` section of `res/config.yml`
