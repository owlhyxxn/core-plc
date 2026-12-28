# coreplc-s7 API

**English** | [한국어](coreplc-s7_API.md)

**Base URL**: `http://localhost:8000` (change it with `server.port` in config.yml)

**Content-Type**: `application/json`

**Authentication**: off by default. If `api.token` is set, requests need the `Authorization: Bearer <token>` header ([how to set it up](../../coreplc/docs/API.en.md#authentication))

> This driver has not been verified with a real PLC. Check reading and writing first in an area that does not affect the equipment.

Communicates with S7-300/400/1200/1500 over Siemens S7 communication (S7comm, ISO-on-TCP). Paths and request/response formats are the same as in coreplc-melsec. The differences are the [PLC settings](#plc-settings) and the [device addresses](#device-addresses).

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
| `host` | (required) | IP address of the PLC |
| `port` | 102 | S7 communication (ISO-on-TCP) port |
| `rack` | 0 | Rack number (0-7) |
| `slot` | 1 | CPU slot number (0-31). Usually 1 for S7-1200/1500 and 2 for S7-300 |
| `connection_type` | pg | PLC connection resource type: `pg`, `op`, `basic` |

If there is a setting that is not listed above or a typo, the program exits with an error at startup.

### PLC settings

S7-1200/1500 can be read and written only after these settings in TIA Portal.

1. In the CPU properties, turn on "Permit access with PUT/GET communication from remote partner" and set the protection level to "Full access".
2. In the properties of each DB to read or write, turn off "Optimized block access" and download it again.

> With these settings, anyone on the same network can change PLC values without authentication. Keep the equipment network separate, and use a firewall so that only the PC running this program has access.

---

## Device addresses

| API | DB | Input I, output Q, memory M |
|-----|----|--------------------------|
| Word | `DB1.DBW10` | `IW0`, `QW0`, `MW10` |
| Double word | `DB1.DBD10` | `ID0`, `QD8`, `MD10` |
| Bit (0-7) | `DB1.DBX10.3` | `I0.0`, `Q0.0`, `M10.3` |
| String | `DB1.STRING10`, `DB1.DBB10` | `IB0`, `QB0`, `MB10` |

- Numbers are **byte positions**. The word after `DB1.DBW10` is `DB1.DBW12`.
- If the size of the address does not match the API, 400 is returned. For example, `DB1.DBD10` cannot be used with the word API.
- One area is limited to 64 KB. Going over it returns 400.
- **If the structure of a DB changes, byte positions shift and other variables may be read or written without any error.** It is best to use a separate DB for the variables exchanged with the PC.
- Timers, counters and the V area of S7-200 are not supported.

---

## Reading

```bash
# Words (DBW10, DBW12, DBW14)
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" -d '{"device": "DB1.DBW10", "count": 3}'
# {"success":true,"data":[1,65535,300],"timestamp":"..."}

# Bits (8 bits from 10.3; may cross a byte boundary)
curl -X POST http://localhost:8000/api/v1/plc/read/bit \
  -H "Content-Type: application/json" -d '{"device": "DB1.DBX10.3", "count": 8}'

# Double word (DInt, DWord, Real)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" -d '{"device": "DB1.DBD20", "count": 1}'
```

Double words are read as the PLC's own 32-bit values. Real is returned as IEEE-754 bits.

### Reading strings

```bash
curl -X POST http://localhost:8000/api/v1/plc/read/string \
  -H "Content-Type: application/json" -d '{"device": "DB1.STRING40", "count": 10}'
```

- `DB1.STRING40` is the S7 String type. The 2 length bytes at the front are checked and only the actual length is read. If the length bytes are not valid, 502 is returned.
- `DB1.DBB40` is an area with characters only and no length bytes (such as Array of Char).
- In both cases, up to `count` × 2 bytes are read and nulls (0x00) are removed.

## Writing

```bash
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" -d '{"device": "DB1.DBW30", "values": [1, 2, 3]}'

curl -X POST http://localhost:8000/api/v1/plc/write/bit \
  -H "Content-Type: application/json" -d '{"device": "DB1.DBX50.3", "values": [1, 0, 1]}'
```

A bit write only writes the requested bits. Parts that do not fill a whole byte are sent one bit at a time.

> The amount moved at once depends on the PDU size negotiated with the PLC when connecting. With 480 bytes it is 230 words for reads and 222 for writes; with 240 bytes it is 110 words for reads and 102 for writes.
> When a request is split, there is no guarantee that everything is processed in the same PLC scan, and if a write fails partway, only the first part is applied.

## Time synchronization (time_sync)

Reads the year, month, day, hour, minute, second and millisecond from the addresses set in `plc.time_sync` in `config.yml` and sets the PC clock.

- Each address must be a word, such as `DB1.DBW0`. The DTL type cannot be used directly because its month, day and hour are 1 byte each, so copy the values into 7 Int variables in the PLC program.
- The time zone of the PLC clock is taken from `offset_hours`, then `country`. If neither is set, UTC+9 is used.
- Requires root or `setcap cap_sys_time+ep ./coreplc-s7` on Linux, and administrator rights on Windows.
- On other systems (macOS), the values are read but the clock is not changed.

---

## Errors

```json
{ "error": "PLC returned item error code: 0x05 (address is out of range)", "status": 502 }
```

| HTTP code | Meaning |
|-----------|------|
| 400 | Bad request (address format, address size that does not match the API, count range, time_sync not set, etc.) |
| 401 | Token missing or wrong (when `api.token` is set) |
| 408 | Request timed out (`plc.timeout_ms`, default 5000). A write may already have reached the PLC, so read the value back to check |
| 502 | PLC disconnected, communication error, or the PLC replied with an error code |
| 503 | Request queue is full (100) |
| 500 | Internal server error |

After a communication error, the connection is closed and retried every 3 seconds. If the PLC replied with an error code, the connection is kept.

Common PLC error codes:

| Code | Meaning | Action |
|------|------|------|
| 0x03 | Access denied | Check PUT/GET access and the protection level in [PLC settings](#plc-settings) |
| 0x05 | Address is out of range | Check the size of the DB and the byte position |
| 0x0A | The DB does not exist or uses optimized block access | Check the DB number and the DB properties |
| 0x8104 | Function not available | Check PUT/GET access and the protection level |
| 0xD241 | PLC password required | Connecting with a password is not supported |

If `S7 connection refused` appears in the log, check that `rack` and `slot` are correct and that the PLC has free connection resources. They are shared with TIA Portal and HMIs.
