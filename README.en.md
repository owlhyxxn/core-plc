# core-plc

**English** | [한국어](README.md)

A Rust server that reads and writes PLCs from different manufacturers through one REST API.
It connects directly with the protocol each device already uses, so you do not have to deal with a different communication method for every PLC.

- The same API for seven protocols
- One program connected to several PLCs
- Request queue, automatic reconnection, API token authentication, time synchronization

## Structure

All crates are under `crates/` and belong to one workspace.

| Crate | Role | Doc |
|-------|------|------|
| `coreplc` | Shared library (queue, REST API, reconnection, time synchronization, logging) | [API.en.md](crates/coreplc/docs/API.en.md) |
| `coreplc-server` | Integrated server that selects the protocol from the config | [coreplc-server.en.md](crates/coreplc-server/docs/coreplc-server.en.md) |
| `coreplc-call` | Interactive console for calling the API | [coreplc-call.en.md](crates/coreplc-call/docs/coreplc-call.en.md) |
| `coreplc-melsec` | Mitsubishi MELSEC (SLMP 3E) | [coreplc-melsec_API.en.md](crates/coreplc-melsec/docs/coreplc-melsec_API.en.md) |
| `coreplc-omron` | Omron FINS/TCP | [coreplc-omron_API.en.md](crates/coreplc-omron/docs/coreplc-omron_API.en.md) |
| `coreplc-xgt` | LS ELECTRIC XGT | [coreplc-xgt_API.en.md](crates/coreplc-xgt/docs/coreplc-xgt_API.en.md) |
| `coreplc-s7` | Siemens S7 | [coreplc-s7_API.en.md](crates/coreplc-s7/docs/coreplc-s7_API.en.md) |
| `coreplc-ethernetip` | EtherNet/IP (Allen-Bradley Logix, Omron NJ/NX) | [coreplc-ethernetip_API.en.md](crates/coreplc-ethernetip/docs/coreplc-ethernetip_API.en.md) |
| `coreplc-modbus` | Modbus TCP | [coreplc-modbus_API.en.md](crates/coreplc-modbus/docs/coreplc-modbus_API.en.md) |
| `coreplc-opcua` | OPC-UA | [coreplc-opcua_API.en.md](crates/coreplc-opcua/docs/coreplc-opcua_API.en.md) |

Each protocol crate can also run as a standalone server.

## Running

Set the protocol and PLC address in `crates/coreplc-server/res/config.yml` and start the server.

```bash
cd crates/coreplc-server
cargo run --release
```

The integrated server looks for `res/config.yml` in the folder of the executable first, then in the current folder. Run `coreplc-call` from `crates/coreplc-call` as well.

```bash
curl -X POST http://localhost:8000/api/v1/plc/read/word \
  -H "Content-Type: application/json" -d '{"device": "D100", "count": 3}'
```

For the API, multiple PLCs, authentication and logging, see the [common API doc](crates/coreplc/docs/API.en.md).

## Building and testing

Run these from the top-level folder.

```bash
cargo build --release              # integrated server
cargo build --release --workspace  # everything
cargo test --workspace             # all tests
cargo test -p coreplc-s7           # tests of one crate
```

## Before connecting to real equipment

- **The Omron FINS, XGT, S7 and EtherNet/IP drivers have not been verified with a real PLC.**
- With a wrong address notation or setting, other values may be read or written without any error. For example, B and W numbers on MELSEC are interpreted as decimal, so requesting `W100` accesses W64 on the PLC.
- API authentication is off by default. Set a token and keep the equipment network separate.

## License

[MIT](LICENSE)
