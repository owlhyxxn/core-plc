# coreplc-call 사용 안내

**한국어** | [English](coreplc-call.en.md)

API를 명령어로 호출해 보는 대화형 콘솔입니다. PLC에 직접 연결하지 않고 `coreplc-server`나 프로토콜별 서버를 거치므로, 서버를 먼저 실행해야 합니다.

## 실행

```bash
cd crates/coreplc-call
cargo run --release             # MELSEC
cargo run --release -- --xgt    # LS XGT
```

| 옵션 | 대상 |
|------|------|
| 없음 | MELSEC |
| `--omron` | Omron FINS |
| `--xgt` | LS XGT |
| `--s7` | Siemens S7 |
| `--eip` | EtherNet/IP |
| `--modbus` | Modbus TCP (`/api/v1/modbus/*` 호출) |
| `--opcua` | OPC-UA (`/api/v1/opcua/*` 호출) |
| `--plc <이름>` | [여러 대에 연결한 서버](../../coreplc/docs/API.md#여러-대-연결)에서 호출할 PLC. 위 옵션과 함께 사용 가능 |

실제 프로토콜은 서버의 설정으로 정해집니다. 옵션은 도움말의 예시와 사용할 수 있는 명령만 바꿉니다.

---

## 설정

`res/config.yml`에 서버의 주소를 적습니다. 현재 폴더에서 먼저 찾고, 없으면 실행 파일이 있는 폴더에서 찾습니다.

```yaml
api:
  host: localhost
  port: 8000
  # token: "토큰"
  # plc: press1
```

| 항목 | 생략할 때 | 설명 |
|------|-----------|------|
| `api.host` | localhost | 서버의 주소 (`http://`는 적지 않음) |
| `api.port` | 8000 | 서버의 포트. 서버의 `server.port`와 같은 값 |
| `api.token` | 없음 | 서버의 `api.token`과 같은 값. 환경 변수 `API_TOKEN`이 있으면 그 값을 사용 |
| `api.plc` | 없음 | 호출할 PLC의 이름. `--plc`를 지정하면 그 값을 사용 |

설정 파일이 없거나 형식이 틀리면 오류 없이 `http://localhost:8000`에 연결합니다. 지금 연결된 주소는 `url` 명령으로 확인합니다.

---

## 명령

| 명령 | 설명 | 예시 |
|------|------|------|
| `health` | 서버 상태 | `health` |
| `status` | PLC 연결 상태 | `status` |
| `read <주소> <개수>` | 워드 읽기 (1-1000) | `read D100 10` |
| `read_double <주소> [개수]` | 더블 워드 읽기 (1-500, 기본 1) | `read_double D100 6` |
| `read_string <주소> <개수>` | 문자열 읽기 (최대 워드 수, 1-1000) | `read_string D100 20` |
| `read_bits <주소> <개수>` | 비트 읽기 (1-1000) | `read_bits M100 16` |
| `write <주소> <값> [...]` | 워드 쓰기 | `write D100 1 2 3` |
| `write_double <주소> <값> [...]` | 더블 워드 쓰기 | `write_double D100 100000` |
| `write_bits <주소> <값> [...]` | 비트 쓰기 (`0`/`1`, `on`/`off`, `true`/`false`) | `write_bits M200 1 0 1` |
| `time_sync` | PLC의 시각으로 **서버가 실행되는 PC**의 시각 설정 | `time_sync` |
| `url` | 연결된 주소 | `url` |
| `help`, `?` | 도움말 | `help` |
| `exit`, `quit`, `q` | 종료 | `exit` |

- 주소는 [주소 표기](../../coreplc/docs/API.md#주소-표기)를 따릅니다.
- **쓰기 명령은 확인을 묻지 않고 바로 PLC에 씁니다.**
- 음수는 입력할 수 없습니다. 부호 없는 값으로 바꿔 적습니다(워드 -1은 65535).
- `read_double`의 개수가 1-500을 벗어나거나 숫자가 아니면 1개만 읽습니다.
- 응답은 서버가 보낸 JSON을 그대로 보여 줍니다.
- 응답을 기다리는 시간은 `health`와 `status`가 2초, 나머지는 5초(OPC-UA는 10초)입니다. 쓰기가 시간 초과로 끝나도 PLC에는 이미 전달됐을 수 있으므로 값을 읽어 확인하세요.

### Modbus (`--modbus`)

Holding Register만 읽고 씁니다. 주소는 0부터 시작하는 숫자로 적습니다.

```
> read 0 10
> write 0 100 200 300
```

Coil, Input Register, 더블 워드, 문자열을 다룰 때는 `--modbus` 없이 실행하고 주소를 `C100`, `IR100`, `HR100`처럼 적습니다.

### OPC-UA (`--opcua`)

NodeId로 읽고 씁니다. 타입은 서버가 구분하므로 `read`와 `write`만 사용합니다.

```
> read ns=2;s=Line1.Word ns=2;s=Line1.Bit
> write ns=2;s=Line1.Word 100
> write ns=2;s=Line1.Array 1 2 3
> read ns=3;s="DB1"."Temp"
```

- 값을 여러 개 적으면 배열로 보냅니다. 요소가 1개인 배열은 `[5]`로 적습니다.
- 숫자로 된 문자열은 `"123"`처럼 따옴표로 감쌉니다.
