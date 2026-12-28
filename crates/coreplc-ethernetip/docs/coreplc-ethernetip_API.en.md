# coreplc-ethernetip API

**English** | [한국어](coreplc-ethernetip_API.md)

**Base URL**: `http://localhost:8000` (change it with `server.port` in config.yml)

**Content-Type**: `application/json`

**Authentication**: off by default. If `api.token` is set, requests need the `Authorization: Bearer <token>` header ([how to set it up](../../coreplc/docs/API.en.md#authentication))

> This driver has not been verified with a real PLC. Check reading and writing first in an area that does not affect the equipment.

Communicates with the Allen-Bradley Logix family and Omron NJ/NX using EtherNet/IP tags. Paths and request/response formats are the same as in coreplc-melsec. [Tag names](#tag-names) are used instead of device addresses.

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
| `host` | (required) | IP address of the PLC or communication module |
| `port` | 44818 | EtherNet/IP port |
| `slot` | none | CPU slot number of ControlLogix/CompactLogix (0 for CompactLogix) |

- **Set `slot` only for Allen-Bradley Logix.** For Omron NJ/NX and Micro800, delete it or comment it out. The sample config file has `slot: 0` turned on.
- If there is a setting that is not listed above or a typo, the program exits with an error at startup.

### PLC settings

- Allen-Bradley Logix: set External Access of the tag to Read/Write.
- Omron NJ/NX: turn on the network publish attribute of the variable.

A tag without this setting is treated as nonexistent and gives error 0x04. Tag communication has no authentication, so keep the equipment network separate.

---

## Tag names

Put the tag name in `device`.

| Kind | Example |
|------|------|
| Plain tag | `Speed` |
| Array | `Table[0]`, `Grid[1,2]` (up to 3 dimensions) |
| Structure member | `Table[3].Value` |
| Logix program tag | `Program:Main.Speed` |

Use the API that matches the tag type. Otherwise 400 is returned, and the message tells you the tag type and which API to use.

| API | Tag type |
|-----|-----------|
| Word | INT, UINT, WORD |
| Double word | DINT, UDINT, REAL, DWORD |
| Bit | BOOL |
| String (read-only) | STRING |

- To read or write several array elements, give the start index, as in `Table[0]`.
- With `slot` set, a Logix BOOL array is read by BOOL number, as in `Flags[35]`. Writing it is not supported.
- Omron arrays that do not start at 0 (such as `ARRAY[1..10]`) have not been checked. Compare with a value you already know first.
- Not supported: a single bit of an integer (`Status.5`), 1-byte and 8-byte types (SINT, LINT, LREAL, etc.), whole structures other than STRING, and PLC-5/SLC-500/MicroLogix, which have no tags

---

## Reading

```bash
# Words (3 elements from Table[0])
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" -d '{"device": "Table[0]", "count": 3}'
# {"success":true,"data":[1,65535,300],"timestamp":"..."}

# Bit
curl -X POST http://localhost:8000/api/v1/plc/read/bit \
  -H "Content-Type: application/json" -d '{"device": "Running", "count": 1}'

# Double word (DINT, UDINT, REAL)
curl -X POST http://localhost:8000/api/v1/plc/read/dword \
  -H "Content-Type: application/json" -d '{"device": "Position", "count": 1}'

# String (up to 10 words = 20 characters)
curl -X POST http://localhost:8000/api/v1/plc/read/string \
  -H "Content-Type: application/json" -d '{"device": "Name", "count": 10}'
```

A string is read up to the length stored in the tag, and anything beyond `count` × 2 bytes is cut off.

## Writing

```bash
curl -X POST http://localhost:8000/api/v1/plc/write/word \
  -H "Content-Type: application/json" -d '{"device": "Table[0]", "values": [1, 2, 3]}'

curl -X POST http://localhost:8000/api/v1/plc/write/bit \
  -H "Content-Type: application/json" -d '{"device": "Running", "values": [1]}'
```

- Before writing, the tag is read once to check its type.
- **For REAL, send the value converted to IEEE-754 bits.** Sending 100 as it is gives a value close to 0, not 100.0. 100.0 is 1120403456.

> Up to 400 bytes (200 words or 100 double words) are moved at once, and the first request of a read is limited to 50 elements. A long tag name reduces the amount written at once. BOOLs are read and written one at a time (except when reading a Logix BOOL array).
> When a request is split, there is no guarantee that everything is processed in the same PLC scan, and if a write fails partway, only the first part is applied.

## Time synchronization (time_sync)

Reads the year, month, day, hour, minute, second and millisecond from the tags set in `plc.time_sync` in `config.yml` and sets the PC clock.

- Each tag must be INT, UINT or WORD. The PLC program must write the current time to them.
- The time zone of the PLC clock is taken from `offset_hours`, then `country`. If neither is set, UTC+9 is used.
- Requires root or `setcap cap_sys_time+ep ./coreplc-ethernetip` on Linux, and administrator rights on Windows.
- On other systems (macOS), the values are read but the clock is not changed.

---

## Errors

```json
{ "error": "PLC returned error code: 0x05 (tag or array element does not exist)", "status": 502 }
```

| HTTP code | Meaning |
|-----------|------|
| 400 | Bad request (tag name format, type that does not match the API, count range, time_sync not set, etc.) |
| 401 | Token missing or wrong (when `api.token` is set) |
| 408 | Request timed out (`plc.timeout_ms`, default 5000). A write may already have reached the PLC, so read the value back to check |
| 502 | PLC disconnected, communication error, or the PLC replied with an error code |
| 503 | Request queue is full (100) |
| 500 | Internal server error |

After a communication error, the connection is closed and retried every 3 seconds. If the PLC replied with an error code, the connection is kept.

Common PLC error codes:

| Code | Meaning | Action |
|------|------|------|
| 0x04 | The tag does not exist or is not accessible from the network | Check the tag name and the [PLC settings](#plc-settings) |
| 0x05 | The tag or array element does not exist | Check the array index |
| 0x08 | Function not supported by this PLC | Check the PLC model |
| 0x0F | Access denied | Check the access rights of the tag |
| 0xFF/0x2105 | Array index is out of range | Check the array size |
| 0xFF/0x2107 | Data type mismatch | Check the tag type |

If `Could not reach the CPU, check the slot number` appears, check `slot`.
