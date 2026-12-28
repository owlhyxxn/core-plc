# coreplc-server guide

**English** | [한국어](coreplc-server.md)

An integrated server that runs with the protocol selected in the config file. It supports seven protocols, and one program can connect to several PLCs. For the API, see the [common API doc](../../coreplc/docs/API.en.md).

## Running

Set the protocol and PLC address in `res/config.yml` and start the server.

```bash
cd crates/coreplc-server
cargo run --release
```

Check the connection like this.

```bash
curl http://localhost:8000/api/v1/plc/status
# {"connected":true,"protocol":"MELSEC","host":"192.168.1.5","port":1050}
```

### Running on another PC

Place `target/release/coreplc-server` (`coreplc-server.exe` on Windows), built with `cargo build --release`, and the config file as follows.

```
coreplc-server
res/
  config.yml
```

`res/config.yml` is looked for in the folder of the executable first, then in the current folder. The protocol cannot be set with an environment variable, so the config file is required.

---

## Selecting a protocol

Set the protocol in `plc.connection.protocol` and keep only the settings of that protocol.

```yaml
server:
  port: 8000
plc:
  connection:
    protocol: melsec
    host: "192.168.1.5"
    port: 1050
```

| `protocol` | PLC | Required | Optional (default) | Doc |
|------------|-----|-----------|--------------------|------|
| `melsec` | Mitsubishi MELSEC | `host` | `port` (1050), `plc_type` | [coreplc-melsec](../../coreplc-melsec/docs/coreplc-melsec_API.en.md) |
| `omron` | Omron FINS/TCP | `host` | `port` (9600), `client_node` (0) | [coreplc-omron](../../coreplc-omron/docs/coreplc-omron_API.en.md) |
| `xgt` | LS ELECTRIC XGT | `host` | `port` (2004), `hex_bit_address` (false) | [coreplc-xgt](../../coreplc-xgt/docs/coreplc-xgt_API.en.md) |
| `s7` | Siemens S7 | `host` | `port` (102), `rack` (0), `slot` (1), `connection_type` (pg) | [coreplc-s7](../../coreplc-s7/docs/coreplc-s7_API.en.md) |
| `eip` | Allen-Bradley Logix, Omron NJ/NX | `host` | `port` (44818), `slot` | [coreplc-ethernetip](../../coreplc-ethernetip/docs/coreplc-ethernetip_API.en.md) |
| `modbus` | Modbus TCP devices | `host` | `port` (502), `slave_id` (1), `timeout_ms` | [coreplc-modbus](../../coreplc-modbus/docs/coreplc-modbus_API.en.md) |
| `opcua` | OPC-UA servers | `endpoint_url` | security and login settings | [coreplc-opcua](../../coreplc-opcua/docs/coreplc-opcua_API.en.md#connection-settings-opcuaconnection) |

- `plc_type` is required for MELSEC iQ-R and iQ-L.
- `xgt`, `s7` and `eip` exit with an error at startup if there is a setting of another protocol or a typo. The others ignore unknown settings, so typos are not reported.
- With `modbus`, `/api/v1/modbus/*` is also available, and with `opcua`, `/api/v1/opcua/*`.

---

## All settings

| Setting | Default | Description |
|------|--------|------|
| `server.port` | 8000 | API server port |
| `api.host` | 0.0.0.0 | API server address. With `127.0.0.1`, only the same PC can connect |
| `api.token` | none | API token ([Authentication](../../coreplc/docs/API.en.md#authentication)) |
| `logging` | console only | Log level and log files ([Logging](../../coreplc/docs/API.en.md#logging)) |
| `plc.connection` | (required) | Protocol and connection settings |
| `plc.timeout_ms` | 5000 | Request time limit in milliseconds. `modbus` and `opcua` use `connection.timeout_ms` if it is set |
| `plc.time_sync` | none | Addresses to read when setting the PC clock |

`api_version` and `info` in the sample file are for reference only and are not used by the program. Some settings can also be given with [environment variables](../../coreplc/docs/API.en.md#environment-variables).

### Time synchronization

If the addresses for year, month, day, hour, minute, second and millisecond are set in `plc.time_sync`, `POST /api/v1/plc/time_sync` sets the clock of the PC this server runs on. Write `device` in the notation of the protocol.

| `protocol` | `device` example |
|------------|---------------|
| `melsec`, `omron`, `xgt` | `D1000` |
| `s7` | `DB1.DBW0` |
| `eip` | `PcClock[0]` |
| `modbus` | `HR1000` |
| `opcua` | `ns=2;s=Clock.Year` |

Requires root or `setcap cap_sys_time+ep ./coreplc-server` on Linux, and administrator rights on Windows. If you do not use it, delete the `time_sync` section.

---

## Connecting to multiple PLCs

Use `plcs` instead of `plc` and list the PLCs by name. Each one can use a different protocol.

```yaml
server:
  port: 8000
plcs:
  press1:
    connection:
      protocol: melsec
      host: "192.168.1.5"
      port: 1050
  line2:
    timeout_ms: 3000
    connection:
      protocol: s7
      host: "192.168.0.1"
```

Put the name in front of the API path.

```bash
curl -X POST http://localhost:8000/press1/api/v1/plc/read/word \
  -H "Content-Type: application/json" -d '{"device": "D100", "count": 3}'
```

For the naming rules and how to reload the config while running, see the [common API doc](../../coreplc/docs/API.en.md#connecting-to-multiple-plcs).
