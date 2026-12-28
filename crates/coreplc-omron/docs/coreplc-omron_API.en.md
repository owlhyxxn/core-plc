# coreplc-omron API

**English** | [한국어](coreplc-omron_API.md)

**Base URL**: `http://localhost:8000` (change it with `server.port` in config.yml)

**Content-Type**: `application/json`

**Authentication**: off by default. If `api.token` is set, requests need the `Authorization: Bearer <token>` header ([how to set it up](../../coreplc/docs/API.en.md#authentication))

Paths and request/response formats are the same as in coreplc-melsec. The differences are the [device addresses](#device-addresses) and the [byte order of strings](#reading-strings).

| Method | Endpoint | Request body | Response `data` |
|--------|----------|-----------|-------------|
| GET | `/api/v1/health` | - | - |
| GET | `/api/v1/plc/status` | - | `connected`, `protocol`, `host`, `port` |
| POST | `/api/v1/plc/read/word` | `device`, `count` (1-1000) | array of u16 |
| POST | `/api/v1/plc/read/bit` | `device`, `count` (1-1000) | array of 0/1 |
| POST | `/api/v1/plc/read/dword` | `device`, `count` (1-500, default 1) | array of u32 |
| POST | `/api/v1/plc/read/string` | `device`, `count` (number of words, 1-1000) | string |
| POST | `/api/v1/plc/write/word` | `device`, `values` (1-1000 u16 values) | - |
| POST | `/api/v1/plc/write/bit` | `device`, `values` (1-1000 values, 0/1) | - |
| POST | `/api/v1/plc/write/dword` | `device`, `values` (1-500 u32 values) | - |
| POST | `/api/v1/plc/time_sync` | `{}` | `values` |

Successful responses include `success: true` and `timestamp`.

---

## Device addresses

| Area | Notation | Example | Notes |
|------|------|------|------|
| CIO | `CIO` or omitted | `CIO100`, `0.05` | |
| Work | `W` | `W10`, `W10.00` | |
| Holding | `H` | `H5`, `H5.15` | |
| Auxiliary | `A` | `A351` | partly read-only |
| DM | `D` | `D100`, `D100.3` | |
| EM | `E<bank>_` | `E0_100`, `EC_0` | banks 0-C (hexadecimal) |
| Timer | `T` | `T0` | word: present value, bit: completion flag (read-only) |
| Counter | `C` | `C0` | word: present value, bit: completion flag (read-only) |

- Word numbers and bit numbers (0-15) are both **decimal**. `W10.1` and `W10.01` are the same bit 1.
- If the bit number is omitted in the bit API, it starts from bit 0 (`W10` = `W10.00`).
- A bit number in the word API returns 400.
- If an address is beyond the limit of the PLC model, the PLC replies with 0x1103/0x1104.

---

## Reading

```bash
# Words
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" -d '{"device": "D100", "count": 3}'
# {"success":true,"data":[1,65535,300],"timestamp":"..."}

# Bits (8 bits from W10.12; may cross a word boundary)
curl -X POST http://localhost:8000/api/v1/plc/read/bit \
  -H "Content-Type: application/json" -d '{"device": "W10.12", "count": 8}'

# Double word (first word = lower 16 bits)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" -d '{"device": "D100", "count": 1}'
```

### Reading strings

```bash
curl -X POST http://localhost:8000/api/v1/plc/read/string \
  -H "Content-Type: application/json" -d '{"device": "D400", "count": 5}'
```

Each word is read **upper byte first, then lower byte** (0x4845 = "HE"). This is the opposite of coreplc-melsec. Nulls (0x00) are removed.

## Writing

```bash
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" -d '{"device": "D200", "values": [1, 2, 3]}'

curl -X POST http://localhost:8000/api/v1/plc/write/bit \
  -H "Content-Type: application/json" -d '{"device": "W10.05", "values": [1, 0, 1]}'
```

A bit write only writes the requested bits. Other bits in the same word are neither read nor overwritten.

> Requests over the single-frame limit (999 words for reads, 996 for writes) and bit writes that span several words are split into several frames.
> In that case there is no guarantee that everything is processed in the same PLC scan.

## Time synchronization (time_sync)

Reads the year, month, day, hour, minute, second and millisecond from the devices set in `plc.time_sync` in `config.yml` and sets the PC clock.

- Each device value must be a plain integer. The PLC's built-in clock area, which is stored in BCD, cannot be used directly.
- The time zone of the PLC clock is taken from `offset_hours`, then `country`. If neither is set, UTC+9 is used.
- Requires root or `setcap cap_sys_time+ep ./coreplc-omron` on Linux, and administrator rights on Windows.
- On other systems (macOS), the values are read but the clock is not changed.

---

## Errors

```json
{ "error": "PLC returned error code: 0x1103 (start address is out of range)", "status": 502 }
```

| HTTP code | Meaning |
|-----------|------|
| 400 | Bad request (address format, count range, time_sync not set, etc.) |
| 401 | Token missing or wrong (when `api.token` is set) |
| 408 | Request timed out (`plc.timeout_ms`, default 5000) |
| 502 | PLC disconnected, communication error, or the PLC replied with an error code |
| 503 | Request queue is full (100) |
| 500 | Internal server error |

After a communication error, the connection is closed and retried every 3 seconds. If the PLC replied with an error code, the connection is kept.

Common PLC error codes:

| Code | Meaning |
|------|------|
| 0x1101 | Memory area does not exist (e.g. a missing EM bank) |
| 0x1103 / 0x1104 | Start / end address is out of range |
| 0x2101 | Read-only area |
| 0x2002 / 0x2102 | Protected area |

FINS/TCP errors that appear in the log while connecting:

| Code | Meaning | Action |
|------|------|------|
| 0x20 | All FINS/TCP connections of the PLC are in use | Check the connections of other clients |
| 0x21 | The same node number is already connected | Change `client_node` to 0 (automatic) or another number |
| 0x22 | IP address not allowed | Check the FINS/TCP connection protection settings of the PLC |
