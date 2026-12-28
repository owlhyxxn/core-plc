# coreplc-opcua API 문서

**한국어** | [English](coreplc-opcua_API.en.md)

**Base URL**: `http://localhost:8000` (기본값, config.yml의 `server.port`로 변경 가능)

**API 버전**: v1

**Content-Type**: `application/json`

**인증**: 기본은 없음. `api.token`을 설정하면 `Authorization: Bearer <토큰>` 헤더 필요 ([설정 방법](../../coreplc/docs/API.md#인증))

---

## 엔드포인트 목록

| Method | Endpoint | 설명 |
|--------|----------|------|
| GET | `/api/v1/health` | 서버 헬스 체크 |
| GET | `/api/v1/opcua/status` | OPC-UA 연결 상태 확인 |
| POST | `/api/v1/opcua/read` | 노드 값 읽기 |
| POST | `/api/v1/opcua/write` | 노드 값 쓰기 |
| POST | `/api/v1/opcua/time_sync` | 노드에서 시간 읽어 PC 시각 동기화 |

다른 프로토콜과 같은 공통 API(`/api/v1/plc/*`)도 사용할 수 있습니다. `device`에 NodeId를 적습니다. 정수, Boolean, 문자열 노드만 다루며, 배열 노드는 통째로 써야 합니다. 형식은 [공통 API 문서](../../coreplc/docs/API.md)를 참고하세요.

### NodeId 표기

`D100` 같은 디바이스 주소 대신 NodeId를 사용합니다. 주소는 PLC 엔지니어링 툴이나 UaExpert 같은 OPC-UA 탐색 툴에서 확인합니다.

| 형식 | 예 |
|------|----|
| 문자열 | `ns=2;s=Line1.Word` |
| 숫자 | `ns=2;i=1001` |
| 따옴표 포함 (JSON에서 `\"`로 표기) | `ns=3;s=\"DB1\".\"Temp\"` |

---

## 1. 헬스 체크

```bash
curl http://localhost:8000/api/v1/health
```

```json
{ "status": "ok", "timestamp": "2026-12-22T12:00:00Z" }
```

---

## 2. 연결 상태 확인

```bash
curl http://localhost:8000/api/v1/opcua/status
```

```json
{ "connected": true, "endpoint_url": "opc.tcp://192.168.1.100:4840" }
```

---

## 3. 읽기 (read)

```bash
curl -X POST http://localhost:8000/api/v1/opcua/read \
  -H "Content-Type: application/json" \
  -d '{"nodes": ["ns=2;s=Line1.Word", "ns=2;s=Line1.Array", "ns=2;s=Nope"]}'
```

| 필드 | 타입 | 필수 | 설명 |
|------|------|------|------|
| `nodes` | array<string> | ✅ | 읽을 NodeId 목록 (1-1000개) |

### 응답 (200 OK)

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

| 필드 | 설명 |
|------|------|
| `success` | **모든** 노드를 정상적으로 읽었으면 true. 일부만 실패해도 HTTP 200이므로 이 값을 확인해야 함 |
| `data` | 요청한 순서대로 노드별 결과 |
| `data[].status` | OPC-UA 상태 코드. `Good`이 아니면 값을 신뢰하지 말 것 |
| `data[].source_timestamp` | 서버가 알려준 값 갱신 시각 |
| `data[].error` | 값을 JSON으로 표현할 수 없을 때만 포함 (구조체, NaN 등) |

---

## 4. 쓰기 (write)

```bash
curl -X POST http://localhost:8000/api/v1/opcua/write \
  -H "Content-Type: application/json" \
  -d '{"values": [{"node_id": "ns=2;s=Line1.Word", "value": 777}, {"node_id": "ns=2;s=Line1.Bit", "value": 1}]}'
```

| 필드 | 타입 | 필수 | 설명 |
|------|------|------|------|
| `values` | array | ✅ | 쓸 노드와 값 목록 (1-100개) |
| `values[].node_id` | string | ✅ | NodeId |
| `values[].value` | 노드 타입에 따름 | ✅ | 배열 노드는 JSON 배열 |

노드의 데이터 타입을 먼저 읽어 변환하므로 타입을 지정할 필요가 없습니다. 타입이 맞지 않거나 범위를 벗어난 값이 하나라도 있으면 **아무것도 쓰지 않고** 400을 반환합니다.

### 응답 (200 OK)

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

쓰기 권한이 없는 노드처럼 서버가 거부한 항목은 해당 `status`가 `Bad...`로 표시되고 `success`가 false가 됩니다. 나머지 노드에는 값이 써집니다.

### 값 표기

| OPC-UA 타입 | JSON |
|-------------|------|
| Boolean | 읽기는 `0`/`1`, 쓰기는 `0`/`1` 또는 `true`/`false` |
| SByte, Byte, Int16 ~ UInt64 | 정수 |
| Float, Double | 숫자 |
| String | 문자열 |
| DateTime | RFC 3339 문자열 (`2026-02-11T07:55:00Z`) |
| ByteString | Base64 문자열 |
| Guid, NodeId, LocalizedText 등 | 문자열 (읽기만 지원) |
| 구조체(ExtensionObject) | 미지원 |
| 다차원 배열 | 읽기는 1차원으로 펼쳐서 반환, 쓰기는 미지원 |

---

## 5. 시간 동기화 (time_sync)

config에 지정한 노드에서 연·월·일·시·분·초·밀리초를 한 번에 읽어 PC(서버) 시스템 시각을 설정합니다.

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

`values`는 PLC에서 읽은 현지 시각, `timestamp`는 이를 UTC로 바꾼 값입니다.

### config 설정 (`opcua.time_sync`)

| 필드 | 설명 |
|------|------|
| `year` ~ `millisecond` | 각 컴포넌트의 `node_id` (정수형 노드) |
| `offset_hours` | PLC 시각의 UTC 시차. 지정 시 `country`보다 우선 |
| `country` | 국가 코드 (KR, CN, JP 등). 둘 다 없으면 9(KST) |

### 권한

| OS | 필요한 권한 |
|----|-------------|
| Linux | root 또는 `setcap cap_sys_time+ep ./coreplc-opcua` |
| Windows | 관리자 권한으로 실행 |
| macOS | 값만 읽고 시각은 변경하지 않음 |

---

## 접속 설정 (`opcua.connection`)

| 필드 | 기본값 | 설명 |
|------|--------|------|
| `endpoint_url` | (필수) | `opc.tcp://<주소>:<포트>` |
| `timeout_ms` | 5000 | 접속 및 요청 제한 시간 |
| `security_policy` | None | None, Basic256Sha256, Aes128-Sha256-RsaOaep, Aes256-Sha256-RsaPss |
| `security_mode` | None | None, Sign, SignAndEncrypt |
| `username`, `password` | 없음 | ID/PW 로그인 |
| `user_certificate`, `user_private_key` | 없음 | 인증서 로그인. 파일 경로 |
| `pki_dir` | pki | 인증서 폴더. 상대 경로는 실행 위치 기준 |
| `trust_server_cert` | false | 처음 보는 서버 인증서를 자동으로 신뢰 |

### 로그인 방식

ID/PW와 인증서 중 하나만 지정하며, 둘 다 없으면 익명으로 접속합니다.

설정이 서버와 맞지 않으면 로그에 서버가 지원하는 정책/모드/인증 목록(`Available: [...]`)이 출력됩니다.

`security_policy`가 None이어도 서버가 지원하면 비밀번호는 암호화해서 보냅니다. 지원하지 않는 서버에는 평문으로 보내며 로그에 경고가 남습니다.

**인증서 로그인**은 비밀번호 대신 인증서로 사용자를 확인하는 방식입니다. PLC(서버)에 사용자로 등록한 인증서와 그 개인키를 지정합니다.

- 인증서는 DER 또는 PEM, 개인키는 암호가 걸리지 않은 PKCS#8 PEM(`-----BEGIN PRIVATE KEY-----`) RSA 키를 사용합니다.
- 상대 경로는 실행 위치 기준입니다.
- 아래의 암호화 접속용 인증서와는 별개이며 자동으로 만들어지지 않습니다.
- 로그에 `Certificate`가 보이는데도 접속되지 않으면, 서버가 로그인 서명 정책을 주지 않거나(None) 지원하지 않는 정책(예: Basic128Rsa15)을 쓰는 경우입니다. `security_policy`를 None이 아닌 값으로 바꿔 보세요.

발급 토큰(IssuedToken) 로그인은 지원하지 않습니다. 로그의 목록에는 `Other`로 표시됩니다.

### 암호화 접속 시 인증서 교환

1. **서버 인증서 신뢰**: 첫 접속은 거부되고 서버 인증서가 `pki/rejected`에 저장됩니다. 확인 후 `pki/trusted`로 옮기면 다음 재연결 때 접속됩니다.
2. **클라이언트 인증서 등록**: 자동 생성된 `pki/own/cert.der`(유효 기간 20년)를 PLC(서버)의 신뢰 목록에 등록해야 할 수 있습니다.

직접 발급한 인증서를 쓰려면 `pki/own/cert.der`(DER)와 `pki/private/private.pem`(PKCS#8 PEM, RSA)에 두세요. 두 파일 중 하나만 있으면 실행되지 않습니다.

`pki/private`의 개인키와 `user_private_key` 파일은 외부에 공유하지 마세요.

---

## 에러 코드

```json
{ "error": "OPC-UA server is not connected", "status": 502 }
```

| 코드 | 설명 |
|------|------|
| 400 | 잘못된 요청 (NodeId 형식, 개수, 값의 타입/범위, time_sync 미설정) |
| 401 | 토큰이 없거나 틀림 (`api.token`을 설정한 경우) |
| 408 | 타임아웃. 쓰기는 서버에 **반영되었을 수도 있으므로** 다시 읽어서 확인 |
| 502 | OPC-UA 서버와 연결되지 않았거나 통신 오류 |
| 503 | 큐가 가득 참 (최대 100개) |
| 500 | 내부 오류 (PC 시각 변경 권한 부족 등) |

---

## 주의사항

- 모든 요청은 큐를 통해 순차 처리됩니다. 타임아웃으로 이미 응답한 요청은 큐에서 꺼낼 때 버려집니다.
- 3초마다 서버가 응답하는지 확인하고, 연결이 끊기거나 `timeout_ms` 안에 응답이 없으면 세션을 정리한 뒤 3초마다 재연결합니다.
- UTF-8이 아닌 문자열 값은 해석할 수 없는 글자를 `�`로 바꿔 반환합니다.
- 프로그램을 강제 종료(kill -9)하면 서버에 세션이 최대 30초 남습니다. 동시 세션 수가 적은 PLC는 그동안 재접속이 거부될 수 있습니다.
- 서버 프로그램이 바뀌면 `ns=` 번호가 달라질 수 있습니다. 갑자기 `BadNodeIdUnknown`이 나오면 NodeId부터 확인하세요.
