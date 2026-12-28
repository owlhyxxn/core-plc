# coreplc-call guide

**English** | [한국어](coreplc-call.md)

An interactive console for calling the API with commands. It does not connect to the PLC directly but goes through `coreplc-server` or a protocol-specific server, so start the server first. Messages on the screen are in Korean.

## Running

```bash
cd crates/coreplc-call
cargo run --release             # MELSEC
cargo run --release -- --xgt    # LS XGT
```

| Option | Target |
|------|------|
| none | MELSEC |
| `--omron` | Omron FINS |
| `--xgt` | LS XGT |
| `--s7` | Siemens S7 |
| `--eip` | EtherNet/IP |
| `--modbus` | Modbus TCP (calls `/api/v1/modbus/*`) |
| `--opcua` | OPC-UA (calls `/api/v1/opcua/*`) |
| `--plc <name>` | PLC to call on a [server connected to several PLCs](../../coreplc/docs/API.en.md#connecting-to-multiple-plcs). Can be combined with the options above |

The actual protocol is decided by the server config. The options only change the examples in the help and the available commands.

---

## Settings

Set the server address in `res/config.yml`. It is looked for in the current folder first, then in the folder of the executable.

```yaml
api:
  host: localhost
  port: 8000
  # token: "token"
  # plc: press1
```

| Setting | If omitted | Description |
|------|-----------|------|
| `api.host` | localhost | Server address (without `http://`) |
| `api.port` | 8000 | Server port. Same value as `server.port` on the server |
| `api.token` | none | Same value as `api.token` on the server. If the environment variable `API_TOKEN` is set, it is used instead |
| `api.plc` | none | Name of the PLC to call. If `--plc` is given, it is used instead |

If the config file is missing or malformed, it connects to `http://localhost:8000` without any error. Use the `url` command to check the current address.

---

## Commands

| Command | Description | Example |
|------|------|------|
| `health` | Server status | `health` |
| `status` | PLC connection status | `status` |
| `read <address> <count>` | Read words (1-1000) | `read D100 10` |
| `read_double <address> [count]` | Read double words (1-500, default 1) | `read_double D100 6` |
| `read_string <address> <count>` | Read a string (maximum number of words, 1-1000) | `read_string D100 20` |
| `read_bits <address> <count>` | Read bits (1-1000) | `read_bits M100 16` |
| `write <address> <value> [...]` | Write words | `write D100 1 2 3` |
| `write_double <address> <value> [...]` | Write double words | `write_double D100 100000` |
| `write_bits <address> <value> [...]` | Write bits (`0`/`1`, `on`/`off`, `true`/`false`) | `write_bits M200 1 0 1` |
| `time_sync` | Set the clock of **the PC the server runs on** from the PLC clock | `time_sync` |
| `url` | Current address | `url` |
| `help`, `?` | Help | `help` |
| `exit`, `quit`, `q` | Exit | `exit` |

- Addresses follow the [address notation](../../coreplc/docs/API.en.md#address-notation).
- **Write commands write to the PLC immediately without asking for confirmation.**
- Negative numbers cannot be entered. Convert them to unsigned values (word -1 is 65535).
- If the count of `read_double` is outside 1-500 or not a number, only one value is read.
- The JSON sent by the server is shown as it is.
- The wait for a response is 2 seconds for `health` and `status` and 5 seconds for the rest (10 seconds for OPC-UA). Even if a write times out, it may already have reached the PLC, so read the value back to check.

### Modbus (`--modbus`)

Reads and writes only Holding Registers. Addresses are plain numbers starting from 0.

```
> read 0 10
> write 0 100 200 300
```

For Coils, Input Registers, double words and strings, run without `--modbus` and write addresses such as `C100`, `IR100` and `HR100`.

### OPC-UA (`--opcua`)

Reads and writes by NodeId. The server works out the type, so only `read` and `write` are used.

```
> read ns=2;s=Line1.Word ns=2;s=Line1.Bit
> write ns=2;s=Line1.Word 100
> write ns=2;s=Line1.Array 1 2 3
> read ns=3;s="DB1"."Temp"
```

- Several values are sent as an array. Write an array with one element as `[5]`.
- Wrap a string made of digits in quotes, as in `"123"`.
