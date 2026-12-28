# Common API

**English** | [한국어](API.md)

Applies to coreplc-server and the seven protocol-specific programs. For the addresses used in `device`, see [Address notation](#address-notation). For selecting a protocol and settings, see the [coreplc-server](../../coreplc-server/docs/coreplc-server.en.md) doc.

**Base URL**: `http://localhost:8000` (change it with `server.port` in config.yml)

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

Modbus and OPC-UA have additional paths of their own (`/api/v1/modbus/*`, `/api/v1/opcua/*`). See the [coreplc-modbus](../../coreplc-modbus/docs/coreplc-modbus_API.en.md) and [coreplc-opcua](../../coreplc-opcua/docs/coreplc-opcua_API.en.md) docs.

```bash
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" -d '{"device": "D100", "count": 3}'
# {"success":true,"data":[1,65535,300],"timestamp":"..."}
```

`connected` is the result of the last communication. OPC-UA checks the connection every 3 seconds, but the other protocols only notice a lost connection when a request is sent. While there are no requests, it stays `true` even if the PLC is powered off.

## Address notation

Put the address used on the PLC in `device`. It is not case-sensitive, except that EtherNet/IP tags and OPC-UA NodeIds are sent exactly as written.

| Protocol | Words, double words, strings | Bits |
|----------|-------------------------|------|
| MELSEC | `D100`, `ZR100`, `W256` | `M100`, `X1F` |
| Omron FINS | `D100`, `CIO100`, `E0_100` | `W10.01`, `0.05` |
| LS XGT | `D100`, `M172` | `M172.C`, `T5` |
| Siemens S7 | `DB1.DBW10`, `DB1.DBD10`, `DB1.STRING10` | `DB1.DBX10.3`, `M10.3` |
| EtherNet/IP | `Speed`, `Table[0]` | `Run`, `Program:Main.Run` |
| Modbus | `HR100`, `IR100` | `C100`, `DI100` |
| OPC-UA | `ns=2;s=Line1.Word` | `ns=2;s=Line1.Run` |

For details on each protocol, see its doc: [MELSEC](../../coreplc-melsec/docs/coreplc-melsec_API.en.md), [Omron FINS](../../coreplc-omron/docs/coreplc-omron_API.en.md), [LS XGT](../../coreplc-xgt/docs/coreplc-xgt_API.en.md), [Siemens S7](../../coreplc-s7/docs/coreplc-s7_API.en.md), [EtherNet/IP](../../coreplc-ethernetip/docs/coreplc-ethernetip_API.en.md), [Modbus](../../coreplc-modbus/docs/coreplc-modbus_API.en.md), [OPC-UA](../../coreplc-opcua/docs/coreplc-opcua_API.en.md)

### MELSEC

- Word devices are D, W, SD, Z, R and ZR. Bit devices are M, X, Y, L, F, V, B and SM. Timers and counters (T, C) are not supported.
- X and Y numbers are hexadecimal, for example `YF`, `X1F` and `XA0`.
- All other numbers are decimal. **B and W are numbered in hexadecimal on the PLC, so convert them to decimal.** W100 on the PLC is `W256`. Writing `W100` as it is accesses W64 without any error.
- With a word device, the bit API starts from bit 0 of that word. A bit number such as `D100.3` cannot be added.
- With a bit device, the word API treats 16 points from that number as one word.

### Omron FINS

- Word numbers are decimal. Write the bit after a dot, 0-15.
- For the notation of each area, see the [coreplc-omron](../../coreplc-omron/docs/coreplc-omron_API.en.md#device-addresses) doc.

### LS XGT

- The areas are P, M, L, K, F, T, C, D, N and R.
- Word numbers are decimal. Write the bit after a dot as one hexadecimal digit (0-F).
- **Always include the dot in bit addresses.** M172C in LS notation is `M172.C`, and M1720 is `M172.0`. Writing `M1720` without the dot accesses word 1720 without any error.
- T and C do not take a bit number. The word API reads the present value and the bit API reads the contact.
- Bits can be written only in P, M, L and K.

### Siemens S7

- The areas are DB, I, Q and M. Timers and counters are not supported.
- Numbers are byte positions. The word after `DB1.DBW10` is `DB1.DBW12`, and the double word after `DB1.DBD10` is `DB1.DBD14`.
- If the size of the address does not match the API, 400 is returned.

| API | DB | I, Q, M |
|-----|----|---------|
| Word | `DB1.DBW10` | `IW0`, `QW0`, `MW10` |
| Double word | `DB1.DBD10` | `ID0`, `QD8`, `MD10` |
| Bit (0-7) | `DB1.DBX10.3` | `I0.0`, `Q0.0`, `M10.3` |
| String | `DB1.STRING10` (STRING type), `DB1.DBB10` (area with characters only) | `IB0`, `QB0`, `MB10` |

### EtherNet/IP

- Write the tag name. Arrays are written as `Table[0]` or `Grid[1,2]` (up to 3 dimensions), structure members as `Table[3].Value`, and Logix program tags as `Program:Main.Speed`.
- To read or write several array elements, give the start index, as in `Table[0]`.
- Use the API that matches the tag type. Otherwise 400 is returned.

| API | Tag type |
|-----|-----------|
| Word | INT, UINT, WORD |
| Double word | DINT, UDINT, REAL, DWORD |
| Bit | BOOL (Logix BOOL arrays are read-only) |
| String | STRING (read-only) |

- Notation for a single bit of an integer, such as `Status.5`, is not supported.

## Connecting to multiple PLCs

Use `plcs` instead of `plc` in `res/config.yml` to connect one program to several PLCs. Each name takes the same settings as `plc`.

```yaml
plcs:
  press1:
    connection: { protocol: melsec, host: "192.168.1.5", port: 1050 }
  press2:                       # give a separate name even if only the port differs
    connection: { protocol: melsec, host: "192.168.1.5", port: 1051 }
```

Put the name in front of the paths in the table above, e.g. `/press1/api/v1/plc/read/word`. The same applies to `/api/v1/modbus/*` and `/api/v1/opcua/*`. Only these three paths are used without a name.

| Method | Endpoint | Response |
|--------|----------|------|
| GET | `/api/v1/health` | whether the server is up |
| GET | `/api/v1/plcs` | `name`, `connected`, `protocol`, `host`, `port` of every PLC |
| POST | `/api/v1/reload` | result of re-reading the config (see below) |

- Names can use letters, digits, `-` and `_`, up to 64 characters, and are not case-sensitive. `api` cannot be used.
- If both `plc` and `plcs` are present, the program exits with an error at startup.
- Connection, request queue (100) and reconnection work separately for each PLC. If one is slow or disconnected, requests to the others do not wait. Stopping the program stops all of them.
- Set `time_sync` only on the one PLC used as the reference for the PC clock. Setting it on two or more is an error.
- Environment variables that assume a single PLC, such as `PLC_HOST`, cause an error at startup. Put the addresses in the config file.
- Only one OPC-UA connection can set just `username` and take its password from `OPCUA_PASSWORD`. With two or more, set `password` on each.
- With `coreplc-call`, give the name like this: `coreplc-call --plc press1`.

### Reloading the config

Call this after editing the config file to reconnect only the PLCs that changed, without restarting the program.

```bash
curl -X POST http://localhost:8000/api/v1/reload
# {"success":true,"added":["press3"],"changed":["press2"],"removed":[],"unchanged":["press1"],"restart_required":[]}
```

- If the config has an error, it returns 400 with the reason and changes nothing. Current connections are kept.
- A changed PLC finishes the request in progress, disconnects and connects again. Requests waiting for that PLC and new requests to it fail in the meantime.
- `server`, `api` and `logging` take effect only after a restart. Changed sections are listed in `restart_required`.
- This is available only with `plcs`. If you connect a single PLC with `plc`, restart the program instead.

## Authentication

Authentication is off by default. If you set a token in `res/config.yml`, every request except `/api/v1/health` needs it, including `/api/v1/modbus/*` and `/api/v1/opcua/*`. With multiple PLCs, the same token is used for all of them.

```yaml
api:
  token: "a long value that is hard to guess"
```

```bash
# Create a token
openssl rand -hex 32

# Call the API
curl http://localhost:8000/api/v1/plc/status -H "Authorization: Bearer YOUR_TOKEN"
```

- Use letters, digits and symbols without spaces, and wrap the token in quotes. An empty token in the config file does not turn authentication off; the program exits with an error at startup.
- You can use the environment variable `API_TOKEN` instead of the config file. It applies to every program, and if it is empty the config file value is used.
- For `coreplc-call`, put the same value in `api.token` in `coreplc-call/res/config.yml` or in `API_TOKEN`.
- One token allows both reading and writing. There is no read-only token.
- Traffic is plain HTTP and not encrypted, so the token can be seen by someone listening on the same network. Put an HTTPS proxy in front when exposing it externally.
- If the program runs without a token on an address other PCs can reach, a warning is logged at startup. It does not affect operation.

## How values are represented

- Negative numbers appear as unsigned values. Word -1 is 65535 and double word -1 is 4294967295.
- In 32-bit values the first word is the lower 16 bits (S7, EtherNet/IP and OPC-UA use the PLC's own 32-bit types).
- Read real numbers (REAL) with `read/dword`; the IEEE-754 bits are returned as they are. 1.5 is 1069547520. Use the same format when writing. For OPC-UA real number nodes, use `/api/v1/opcua/*` instead.

## Large requests

Requests larger than the PLC can handle at once are split up and combined into one response. Values may come from slightly different moments, and if a write fails partway, only the first part is applied. Keep values that must be read or written together within these limits.

| Protocol | Read | Write |
|----------|------|------|
| MELSEC | 960 words | 960 words |
| Omron FINS | 999 words | 996 words |
| LS XGT | 224 words | 224 words |
| Modbus | 125 words | 123 words |

For S7 and EtherNet/IP, the limit depends on the size negotiated with the PLC when connecting or on the PLC's response.

## Errors

Errors have the form `{"error": "message", "status": code}`.

| Status code | Meaning |
|-----------|------|
| 400 | Invalid address, count or type |
| 401 | Token missing or wrong (when `api.token` is set) |
| 404 | Unknown path. With multiple PLCs, the name is missing or wrong |
| 408 | Time limit (`plc.timeout_ms`) exceeded. **A write may already have reached the PLC**, so read the value back to check |
| 500 | Internal server error. `PLC driver crashed` means a bug in the driver; it disconnects and reconnects automatically after 3 seconds |
| 502 | PLC disconnected, or the PLC rejected the request (the message includes the PLC error code) |
| 503 | Too many pending requests (100) |

## Logging

Logs always go to the console (standard output). To write them to files as well, turn it on in `res/config.yml`.

```yaml
logging:
  level: info      # info: one line per request, warn: only failures and connection problems
  file: true       # default false
  dir: "logs"      # default logs. Relative paths start from the folder that contains res
  keep_days: 30    # default 30
```

- One file is created per day, such as `logs/coreplc-server.2026-12-22.log`, and is appended to after a restart.
- With [multiple PLCs](#connecting-to-multiple-plcs), each PLC has its own file, such as `logs/coreplc-server.press1.2026-12-22.log`, and program-wide logs such as startup and config reloads go to `logs/coreplc-server.2026-12-22.log`. Every line also carries the name (`"plc":"press1"`), so you can tell them apart on the console. Files of PLCs removed from the config are also deleted after `keep_days`.
- Files older than `keep_days` are deleted at startup and every hour, **even when `file` is false**. Only files named by this program are deleted; other files are left alone.
- Dates follow the PC clock. If the PC clock is far ahead of the real time, files that should be kept may be deleted.
- If a log file cannot be created, the program exits with an error at startup.
- With `level: info`, each request adds about 200 bytes. At 50 requests per second that is about 860 MB per day.

## Environment variables

These take priority over `res/config.yml`. When coreplc-melsec and coreplc-modbus run on their own, only `API_TOKEN` applies, and coreplc-opcua uses different names (second table below).

| Variable | Setting |
|------|------|
| `PLC_HOST`, `PLC_PORT`, `PLC_TIMEOUT_MS` | PLC address, port, time limit |
| `API_HOST`, `API_PORT` | API server address, port |
| `API_TOKEN` | API token ([Authentication](#authentication)) |
| `LOG_LEVEL`, `LOG_FORMAT` | Log level, format (`json` or text) |

When coreplc-omron runs on its own, `client_node` can also be set with `PLC_CLIENT_NODE`.

When coreplc-opcua runs on its own, use these names.

| Variable | Setting |
|------|------|
| `OPCUA_ENDPOINT_URL`, `OPCUA_TIMEOUT_MS` | OPC-UA server address, time limit |
| `OPCUA_SECURITY_POLICY`, `OPCUA_SECURITY_MODE` | Security policy, security mode |
| `OPCUA_USERNAME`, `OPCUA_PASSWORD` | ID, password |
| `OPCUA_USER_CERTIFICATE`, `OPCUA_USER_PRIVATE_KEY` | Certificate and private key files for login |
| `API_HOST`, `SERVER_PORT` | API server address, port |
| `API_TOKEN`, `LOG_LEVEL`, `LOG_FORMAT` | Same as in the table above |
