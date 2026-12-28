# coreplc-opcua API

**English** | [한국어](coreplc-opcua_API.md)

**Base URL**: `http://localhost:8000` (default; can be changed with `server.port` in config.yml)

**API version**: v1

**Content-Type**: `application/json`

**Authentication**: off by default. If `api.token` is set, requests need the `Authorization: Bearer <token>` header ([how to set it up](../../coreplc/docs/API.en.md#authentication))

---

## Endpoints

| Method | Endpoint | Description |
|--------|----------|------|
| GET | `/api/v1/health` | Server health check |
| GET | `/api/v1/opcua/status` | OPC-UA connection status |
| POST | `/api/v1/opcua/read` | Read node values |
| POST | `/api/v1/opcua/write` | Write node values |
| POST | `/api/v1/opcua/time_sync` | Read the time from nodes and set the PC clock |

The common API shared with the other protocols (`/api/v1/plc/*`) is also available. Put a NodeId in `device`. It handles only integer, Boolean and string nodes, and array nodes must be written as a whole. For the format, see the [common API doc](../../coreplc/docs/API.en.md).

### NodeId notation

A NodeId is used instead of a device address like `D100`. Look up the address in the PLC engineering tool or an OPC-UA browser such as UaExpert.

| Format | Example |
|------|----|
| String | `ns=2;s=Line1.Word` |
| Numeric | `ns=2;i=1001` |
| With quotes (written as `\"` in JSON) | `ns=3;s=\"DB1\".\"Temp\"` |

---

## 1. Health check

```bash
curl http://localhost:8000/api/v1/health
```

```json
{ "status": "ok", "timestamp": "2026-12-22T12:00:00Z" }
```

---

## 2. Connection status

```bash
curl http://localhost:8000/api/v1/opcua/status
```

```json
{ "connected": true, "endpoint_url": "opc.tcp://192.168.1.100:4840" }
```

---

## 3. Read (read)

```bash
curl -X POST http://localhost:8000/api/v1/opcua/read \
  -H "Content-Type: application/json" \
  -d '{"nodes": ["ns=2;s=Line1.Word", "ns=2;s=Line1.Array", "ns=2;s=Nope"]}'
```

| Field | Type | Required | Description |
|------|------|------|------|
| `nodes` | array<string> | ✅ | NodeIds to read (1-1000) |

### Response (200 OK)

```json
{
  "success": false,
  "data": [
    { "node_id": "ns=2;s=Line1.Word", "value": 100, "data_type": "UInt16", "status": "Good", "source_timestamp": "2026-12-22T12:00:00Z" },
    { "node_id": "ns=2;s=Line1.Array", "value": [1, 2, 3, 4, 5], "data_type": "Int16[]", "status": "Good", "source_timestamp": "2026-12-22T12:00:00Z" },
    { "node_id": "ns=2;s=Nope", "value": null, "data_type": null, "status": "BadNodeIdUnknown", "source_timestamp": null }
  ],
  "timestamp": "2026-12-22T12:00:00Z"
}
```

| Field | Description |
|------|------|
| `success` | true if **all** nodes were read successfully. A partial failure still returns HTTP 200, so always check this value |
| `data` | Result for each node, in the order requested |
| `data[].status` | OPC-UA status code. Do not trust the value unless it is `Good` |
| `data[].source_timestamp` | When the value was updated, as reported by the server |
| `data[].error` | Present only when the value cannot be expressed in JSON (structures, NaN, etc.) |

---

## 4. Write (write)

```bash
curl -X POST http://localhost:8000/api/v1/opcua/write \
  -H "Content-Type: application/json" \
  -d '{"values": [{"node_id": "ns=2;s=Line1.Word", "value": 777}, {"node_id": "ns=2;s=Line1.Bit", "value": 1}]}'
```

| Field | Type | Required | Description |
|------|------|------|------|
| `values` | array | ✅ | Nodes and values to write (1-100) |
| `values[].node_id` | string | ✅ | NodeId |
| `values[].value` | depends on the node type | ✅ | JSON array for array nodes |

The data type of each node is read first and the value is converted, so you do not need to specify a type. If any value has the wrong type or is out of range, **nothing is written** and 400 is returned.

### Response (200 OK)

```json
{
  "success": true,
  "data": [
    { "node_id": "ns=2;s=Line1.Word", "status": "Good" },
    { "node_id": "ns=2;s=Line1.Bit", "status": "Good" }
  ],
  "timestamp": "2026-12-22T12:00:00Z"
}
```

For items the server rejected, such as nodes without write permission, `status` is `Bad...` and `success` is false. The values are still written to the other nodes.

### Value notation

| OPC-UA type | JSON |
|-------------|------|
| Boolean | `0`/`1` when reading, `0`/`1` or `true`/`false` when writing |
| SByte, Byte, Int16 ~ UInt64 | integer |
| Float, Double | number |
| String | string |
| DateTime | RFC 3339 string (`2026-02-11T07:55:00Z`) |
| ByteString | Base64 string |
| Guid, NodeId, LocalizedText, etc. | string (read only) |
| Structure (ExtensionObject) | not supported |
| Multidimensional array | flattened to one dimension when reading, not supported for writing |

---

## 5. Time synchronization (time_sync)

Reads the year, month, day, hour, minute, second and millisecond at once from the nodes set in the config and sets the system clock of the PC (server).

```bash
curl -X POST http://localhost:8000/api/v1/opcua/time_sync \
  -H "Content-Type: application/json" \
  -d '{}'
```

```json
{
  "success": true,
  "timestamp": "2026-02-11T07:55:30.123Z",
  "values": { "year": [2026], "month": [2], "day": [11], "hour": [16], "minute": [55], "second": [30], "millisecond": [123] }
}
```

`values` is the local time read from the PLC, and `timestamp` is that time converted to UTC.

### Config (`opcua.time_sync`)

| Field | Description |
|------|------|
| `year` ~ `millisecond` | `node_id` of each component (integer node) |
| `offset_hours` | UTC offset of the PLC clock. Takes priority over `country` |
| `country` | Country code (KR, CN, JP, etc.). If neither is set, 9 (KST) is used |

### Permissions

| OS | Required permission |
|----|-------------|
| Linux | root or `setcap cap_sys_time+ep ./coreplc-opcua` |
| Windows | Run as administrator |
| macOS | Values are read but the clock is not changed |

---

## Connection settings (`opcua.connection`)

| Field | Default | Description |
|------|--------|------|
| `endpoint_url` | (required) | `opc.tcp://<address>:<port>` |
| `timeout_ms` | 5000 | Time limit for connecting and for requests |
| `security_policy` | None | None, Basic256Sha256, Aes128-Sha256-RsaOaep, Aes256-Sha256-RsaPss |
| `security_mode` | None | None, Sign, SignAndEncrypt |
| `username`, `password` | none | ID/password login |
| `user_certificate`, `user_private_key` | none | Certificate login. File paths |
| `pki_dir` | pki | Certificate folder. Relative paths start from the working directory |
| `trust_server_cert` | false | Automatically trust server certificates seen for the first time |

### Login methods

Set either an ID/password or a certificate, not both. With neither, the connection is anonymous.

If the settings do not match the server, the log shows the policies, modes and authentication methods the server supports (`Available: [...]`).

Even when `security_policy` is None, the password is encrypted if the server supports it. It is sent in plain text to servers that do not, and a warning is logged.

**Certificate login** identifies the user with a certificate instead of a password. Set a certificate registered as a user on the PLC (server) and its private key.

- The certificate can be DER or PEM. The private key must be an RSA key in PKCS#8 PEM without a passphrase (`-----BEGIN PRIVATE KEY-----`).
- Relative paths start from the working directory.
- This is separate from the certificate used for encrypted connections below, and it is not created automatically.
- If the log shows `Certificate` but the connection still fails, the server either gives no signing policy for login (None) or uses an unsupported one (e.g. Basic128Rsa15). Try setting `security_policy` to something other than None.

Issued token (IssuedToken) login is not supported. It appears as `Other` in the list in the log.

### Exchanging certificates for encrypted connections

1. **Trusting the server certificate**: the first connection is refused and the server certificate is saved in `pki/rejected`. Check it and move it to `pki/trusted`, and the next reconnection will succeed.
2. **Registering the client certificate**: you may need to add the automatically generated `pki/own/cert.der` (valid for 20 years) to the trust list of the PLC (server).

To use a certificate you issued yourself, put it in `pki/own/cert.der` (DER) and `pki/private/private.pem` (PKCS#8 PEM, RSA). The program does not start if only one of the two files exists.

Do not share the private key in `pki/private` or the `user_private_key` file.

---

## Error codes

```json
{ "error": "OPC-UA server is not connected", "status": 502 }
```

| Code | Description |
|------|------|
| 400 | Bad request (NodeId format, count, type or range of a value, time_sync not set) |
| 401 | Token missing or wrong (when `api.token` is set) |
| 408 | Timeout. A write **may already have been applied** on the server, so read it back to check |
| 502 | Not connected to the OPC-UA server, or communication error |
| 503 | Queue is full (up to 100) |
| 500 | Internal error (no permission to change the PC clock, etc.) |

---

## Notes

- All requests go through a queue and are processed one at a time. A request that has already been answered with a timeout is dropped when it is taken from the queue.
- The server is checked every 3 seconds. If the connection is lost or there is no response within `timeout_ms`, the session is closed and reconnection is tried every 3 seconds.
- In string values that are not UTF-8, characters that cannot be decoded are returned as `�`.
- If the program is killed (kill -9), its session stays on the server for up to 30 seconds. PLCs that allow few concurrent sessions may refuse to reconnect during that time.
- The `ns=` numbers can change when the server program changes. If `BadNodeIdUnknown` suddenly appears, check the NodeIds first.
