# coreplc-xgt API

**English** | [한국어](coreplc-xgt_API.md)

**Base URL**: `http://localhost:8000` (change it with `server.port` in config.yml)

**Content-Type**: `application/json`

**Authentication**: off by default. If `api.token` is set, requests need the `Authorization: Bearer <token>` header ([how to set it up](../../coreplc/docs/API.en.md#authentication))

> This driver has not been verified with a real PLC. Check reading and writing first in an area that does not affect the equipment.

Communicates with the LS ELECTRIC XGT dedicated protocol (FEnet, TCP). Paths and request/response formats are the same as in coreplc-melsec. The differences are the [connection settings](#connection-settings) and the [device addresses](#device-addresses).

| Method | Endpoint | Request body | Response `data` |
|--------|----------|-----------|-------------|
| GET | `/api/v1/health` | - | - |
| GET | `/api/v1/plc/status` | - | `connected`, `protocol`, `host`, `port` |
| POST | `/api/v1/plc/read/word` | `device`, `count` (1-1000) | array of u16 |
| POST | `/api/v1/plc/read/bit` | `device`, `count` (1-1000) | array of 0/1 |
| POST | `/api/v1/plc/read/dword` | `device`, `count` (1-500, default 1) | array of u32 |
| POST | `/api/v1/plc/read/string` | `device`, `count` (maximum number of words, 1-1000) | string |
| POST | `/api/v1/plc/write/word` | `device`, `values` (1-1000 u16 values) | - |
| POST | `/api/v1/plc/write/bit` | `device`, `values` (1-1000 values, 0/1) | - |
| POST | `/api/v1/plc/write/dword` | `device`, `values` (1-500 u32 values) | - |
| POST | `/api/v1/plc/time_sync` | `{}` | `values` |

Successful responses include `success: true` and `timestamp`. For how values are represented, multiple PLCs and logging, see the [common API doc](../../coreplc/docs/API.en.md).

---

## Connection settings

| `plc.connection` | Default | Description |
|------------------|--------|------|
| `host` | (required) | IP address of the PLC or FEnet module |
| `port` | 2004 | XGT dedicated protocol port |
| `hex_bit_address` | false | Address notation sent to the PLC for bit writes. false: `%MX2764`, true: `%MX172C` |

- If there is a setting that is not listed above or a typo, the program exits with an error at startup.
- **With the wrong `hex_bit_address`, a bit write may change a different bit without any error.** Write to an unused M area first and check it in XG5000. If the wrong bit changes, set it to true.

---

## Device addresses

| Area | Example | Read bits | Write bits |
|------|------|-----------|-----------|
| P, M, L, K | `M172`, `M172.C` | yes | yes |
| F, D, N, R | `D100`, `D100.3` | yes | no |
| T, C | `T5` | yes (contacts) | no |

- Word numbers are **decimal**. Write the bit after a dot as **one hexadecimal digit** (0-F).
- Write M172C in LS notation as `M172.C`. **`M1720` without the dot is read as word 1720.**
- If the bit number is omitted in the bit API, it starts from bit 0 (`M172` = `M172.0`). A bit number in the word API returns 400.
- T and C do not take a bit number. The word API reads the present value, and the bit API reads the contacts of consecutive timers starting from `T5`.
- The I and Q areas of XGI and XGR are not supported.

---

## Reading

```bash
# Words
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" -d '{"device": "D100", "count": 3}'
# {"success":true,"data":[1,65535,300],"timestamp":"..."}

# Bits (8 bits from M172.C; may cross a word boundary)
curl -X POST http://localhost:8000/api/v1/plc/read/bit \
  -H "Content-Type: application/json" -d '{"device": "M172.C", "count": 8}'

# Double word (first word = lower 16 bits)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" -d '{"device": "D100", "count": 1}'

# String (10 words = up to 20 characters)
curl -X POST http://localhost:8000/api/v1/plc/read/string \
  -H "Content-Type: application/json" -d '{"device": "D400", "count": 10}'
```

In strings, each word is read **lower byte first, then upper byte**. This is the same as coreplc-melsec and the opposite of coreplc-omron. Nulls (0x00) are removed.

## Writing

```bash
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" -d '{"device": "D200", "values": [1, 2, 3]}'

curl -X POST http://localhost:8000/api/v1/plc/write/bit \
  -H "Content-Type: application/json" -d '{"device": "M172.5", "values": [1, 0, 1]}'
```

A bit write only writes the requested bits. Other bits in the same word are neither read nor overwritten.

> Requests over 224 words and bit writes that span several words are split into several frames. Contacts (T, C) are read 16 at a time.
> In that case there is no guarantee that everything is processed in the same PLC scan, and if a write fails partway, only the first part is applied.

## Time synchronization (time_sync)

Reads the year, month, day, hour, minute, second and millisecond from the devices set in `plc.time_sync` in `config.yml` and sets the PC clock.

- Each device value must be a plain integer. Values stored in BCD cannot be used directly.
- The time zone of the PLC clock is taken from `offset_hours`, then `country`. If neither is set, UTC+9 is used.
- Requires root or `setcap cap_sys_time+ep ./coreplc-xgt` on Linux, and administrator rights on Windows.
- On other systems (macOS), the values are read but the clock is not changed.

---

## Errors

```json
{ "error": "PLC returned error code: 0x0004 (device address is out of range)", "status": 502 }
```

| HTTP code | Meaning |
|-----------|------|
| 400 | Bad request (address format, count range, time_sync not set, etc.) |
| 401 | Token missing or wrong (when `api.token` is set) |
| 408 | Request timed out (`plc.timeout_ms`, default 5000). A write may already have reached the PLC, so read the value back to check |
| 502 | PLC disconnected, communication error, or the PLC replied with an error code |
| 503 | Request queue is full (100) |
| 500 | Internal server error |

After a communication error, the connection is closed and retried every 3 seconds. If the PLC replied with an error code, the connection is kept.

Common PLC error codes:

| Code | Meaning |
|------|------|
| 0x0002 | Data type error |
| 0x0003 | Device not supported by this PLC |
| 0x0004 | Address is out of range |
| 0x0075 | Invalid company ID |
| 0x0076 | Invalid frame length or checksum |
| 0x0077 | Invalid command |

The protocol has no connection check, so `connected` becomes `true` as soon as TCP is connected. When connecting for the first time, read a value you already know to check.
