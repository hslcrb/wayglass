# Wayglass 0.1.0 개발기

이 문서는 Wayglass를 처음부터 릴리즈까지 만든 과정을 기록합니다. 무엇을 만들었는지보다 왜 그렇게 만들었는지, 어디서 막혔고 무엇을 바꿔서 통과했는지에 무게를 두었습니다.

- 작업 시각: 2026-11-22 저녁부터 23:20까지 (약 1시간 28분)
- 릴리즈: https://github.com/hslcrb/wayglass/releases/tag/v0.1.0
- 저장소: https://github.com/hslcrb/wayglass (public, MIT)
- 커밋: `ba8e329` → `cc2d9cd` → `21b5016` (main), 태그 `v0.1.0`
- 핵심 결과: Linux와 Windows CLI, WACZ 1.1.1 쓰기와 읽기, 리플레이 서버, Tauri v2 앱 소스
- 검증: `cargo test --workspace` 12개 통과, 실제 54.9MB WACZ 329개 캡처 열기, 배포 패키지 그대로 풀어서 크롤과 검증 통과

## 1. 출발점

목표는 "명령줄에서 페이지를 수집하고, WACZ로 묶고, 웨이백머신처럼 다시 여는 도구"였습니다. 조건이 네 가지 있었습니다.

1. Heritrix 3.19.0을 수집 엔진으로 쓴다.
2. 결과는 WACZ 1.1.1 규격이어야 한다.
3. 에이전트가 다루기 쉬운 CLI와 사람이 쓰는 데스크톱 GUI를 함께 둔다.
4. GitHub Actions를 쓰지 않는다.

네 번째 조건은 사용자의 직접 지시에서 나왔습니다. 당시 계정의 GitHub Actions가 `startup_failure` 상태여서 워크플로가 돌지 않았고, "즉 rust로하라. 액션스 아직안되서 말라"는 지시에 따라 릴리즈 빌드를 로컬에서 직접 수행했습니다. 이 결정이 이후 툴체인 작업의 난도를 크게 높였습니다.

## 2. 환경 제약 확인

먼저 가능한 것과 불가능한 것을 나눴습니다.

| 항목 | 상태 | 영향 |
| --- | --- | --- |
| GitHub Actions | `startup_failure`, 사용 불가 | 모든 빌드를 로컬에서 |
| Rust | 없음 | rustup으로 `tools/`에 설치 |
| C 링커 | 없음 | zig를 링커와 크로스 C 컴파일러로 사용 |
| Windows 크로스 도구 | 없음 | LLVM-mingw를 내려받아 사용 |
| GTK, WebKit2GTK | 없음, root 아님 | Tauri Linux GUI 빌드 불가 |
| 프로세스 메모리 | `RLIMIT_DATA` 2GB, 상향 불가 | Windows Tauri 크로스 빌드 중 `windows` 크레이트 컴파일 실패 |
| CPU, RAM | 2코어, 제한된 메모리 | 렌더와 링크 시간이 길어짐 |
| Java | 시스템에 없음 | Temurin 21을 별도로 내려받아 jlink와 테스트에 사용 |

이 표를 먼저 만든 덕에 "무엇을 시도하지 말아야 하는지"가 명확해졌습니다. 예를 들어 GTK를 소스에서 빌드하는 선택지는 시간과 권한 모두에서 불가능했으므로, GUI는 소스 완성도를 높이고 빌드 절차를 문서로 남기는 쪽으로 방향을 정했습니다.

## 3. 로컬 툴체인 구축

### Rust

`rustup-init`을 내려받아 `tools/rust`에 설치했습니다. `rustc 1.100.0`, `cargo 1.100.0`이 최종적으로 쓰인 버전입니다. `CARGO_HOME`과 `RUSTUP_HOME`을 작업 폴더 안으로 잡아 다른 프로젝트와 섞이지 않게 했습니다.

### zig를 C 컴파일러와 링커로

시스템에 `cc`가 없어서 Rust의 기본 링크가 실패했습니다. zig의 `zig cc`는 C 컴파일러와 링커를 함께 제공하고, Linux와 Windows 타깃을 모두 지원합니다. pip로 받은 ziglang wheel에서 바이너리만 추출해 `tools/zig`에 두고, `tools/bin/cc`와 `tools/bin/cc-win` 래퍼를 만들어 `cargo`의 링커로 지정했습니다.

zig는 자기 캐시에 mingw 관련 오브젝트를 만들기 때문에 첫 Windows 링크가 오래 걸렸습니다. 캐시가 채워진 뒤에는 정상 속도로 돌아왔습니다.

### LLVM-mingw로 Windows 링크

zig만으로 Windows 링크를 시도했지만 `libgcc`와 `libunwind` 심볼에서 막혔습니다. LLVM-mingw 20261117을 내려받아 `x86_64-w64-windows-gnu` 링커로 바꿨습니다.

여기서 두 가지를 더 해야 했습니다.

1. 빈 `libgcc.a` 스텁을 만들어 링커가 찾는 이름을 채웠습니다.
2. LLVM-mingw가 제공하는 `libunwind.a`를 `libgcc_eh.a` 이름으로 복사해 예외 처리 심볼을 해결했습니다.

이 조합으로 `x86_64-pc-windows-gnu` 타깃의 Rust 바이너리가 링크됐습니다. 결과물은 PE32+ 콘솔 실행 파일이고, 임포트는 `msvcrt`, `kernel32`, `ntdll`, `ws2_32`, `bcryptprimitives`였습니다. Linux 호스트라 실행 검증은 하지 못했고, 그 사실을 릴리즈 노트에도 적었습니다.

## 4. 크레이트 설계

워크스페이스는 두 개의 크레이트로 나눴습니다.

- `wayglass-core`: WARC, CDXJ, WACZ, 아카이브 열기, 리플레이 서버, Heritrix 관리
- `wayglass-cli`: `wayglass` 바이너리와 인자 해석

`src-tauri`는 워크스페이스에서 제외했습니다. 포함하면 CLI만 빌드해도 GTK와 WebKit 의존성을 끌어오기 때문입니다. GUI는 같은 코어를 경로 의존성으로 가져다 씁니다.

의존성은 serde, serde_json, flate2, sha1, sha2, zip으로 제한했습니다. HTTP 서버는 `std::net::TcpListener`로 직접 썼습니다. 프레임워크를 넣지 않은 이유는 두 가지입니다. 첫째, 리플레이 서버가 하는 일이 정해져 있습니다. 둘째, 의존성이 줄면 크로스 컴파일과 패키징이 단순해집니다.

릴리즈 프로필은 `opt-level = "s"`, `lto = true`, `codegen-units = 1`, `strip = true`, `panic = "abort"`입니다. 바이너리 크기를 줄이는 쪽을 택했습니다.

## 5. WARC 읽기와 쓰기

### 스트리밍 파서

WARC는 헤더 블록, 빈 줄, 본문 블록, 두 개의 빈 줄로 이어집니다. gzip으로 압축된 WARC도 있어 파일 앞 두 바이트를 보고 `flate2`로 감쌀지 결정합니다. 레코드마다 다음 정보를 냅니다.

- 오프셋: 압축을 푼 스트림에서 레코드가 시작하는 위치
- 길이: 구분자까지 포함한 크기
- 헤더: `WARC-Type`, `WARC-Target-URI`, `WARC-Date`, `Content-Type` 등
- HTTP 메시지: 상태줄, 헤더, 본문

### 구분자 소비 버그

초기 구현은 다음 레코드의 첫 줄을 읽으면서 구분자 빈 줄을 함께 먹었습니다. 그 결과 두 번째 레코드의 오프셋이 한 줄씩 밀렸고, 인덱스가 가리키는 위치의 레코드가 실제 URL과 달라졌습니다.

수정은 `BufRead::fill_buf`로 버퍼를 직접 보면서 빈 줄 두 개만 정확히 소비하는 방식입니다. 버퍼 경계에 걸친 구분자도 처리해야 해서 단순 `read_line`보다 코드가 길어졌지만, 이 수정 뒤에는 새로 만든 아카이브와 제3자 아카이브 모두 오프셋이 맞았습니다.

## 6. Heritrix 연결

### 프로필 추출

Heritrix의 기본 작업 프로필은 `heritrix-engine-3.19.0.jar` 안의 `org/archive/crawler/restlet/profile-crawler-beans.cxml`에 있습니다. 이 파일을 꺼내 `assets/profile-crawler-beans.cxml`로 두고, 크롤 시점에 필요한 부분만 덮어쓰는 방식으로 갔습니다.

`build_cxml`이 바꾸는 것은 네 가지입니다.

- 시드 URL
- 홉 한도 (`--depth`)
- 문서 수 한도 (`--max-urls`)
- 연락처 URL과 작업 디렉터리

나머지 빈 정의와 주석은 원본 그대로 둡니다. 이 파일은 Apache 2.0이고 `NOTICE`에 유래를 적었습니다.

### 실행

Heritrix는 Java 프로세스입니다. `doctor`가 찾은 Java와 Heritrix 홈으로 다음 형태의 명령을 만듭니다.

```text
java -Dheritrix.home=<heritrix> -Xmx512m
  -cp <heritrix>/lib/* org.archive.crawler.Heritrix
  --jobs-dir <work>/jobs <job name> -a <operator>
```

처음에는 클래스패스를 `<heritrix>/lib/*.jar`로 넘겨서 와일드카드가 풀리지 않았습니다. JVM은 `lib/*` 형태만 확장하므로 `lib/*`로 고쳤습니다. 이 실수는 "heritrix가 실행되지 않는다"는 형태로 나타났고, 로그의 `ClassNotFoundException`을 보고 찾았습니다.

크롤이 끝나면 `jobs/<job>/latest/logs/progress-statistics.log`를 읽어 처리한 문서 수와 받은 바이트를 갱신하고, `warcs/`에서 `.warc.gz` 파일을 모읍니다. 진행률은 CLI에서는 표준오류로, GUI에서는 이벤트로 흘려보냅니다.

## 7. WACZ 쓰기

`wacz.rs`가 만드는 구조는 다음과 같습니다.

```text
datapackage.json
datapackage-digest.json
archive/data.warc.gz
indexes/index.cdx.gz
pages/pages.jsonl
```

- `datapackage.json`에는 프로필, WACZ 버전, 대표 페이지 URL, 소프트웨어 문자열, 리소스 배열(이름, 경로, SHA-256, 바이트)을 넣습니다.
- `datapackage-digest.json`에는 `datapackage.json`의 SHA-256을 넣습니다.
- `index.cdx.gz`는 WARC를 다시 훑어 만든 CDXJ를 SURT 키와 타임스탬프로 정렬해 gzip으로 씁니다.
- `pages.jsonl`은 HTML이고 상태가 200인 캡처마다 URL, 제목, 타임스탬프를 한 줄씩 씁니다.

패키징 후에는 같은 리더로 다시 열어 레코드 수와 해시를 확인합니다. 쓰기와 읽기가 같은 코드를 공유하므로, 쓰기 버그가 읽기에서 바로 드러나는 구조입니다.

## 8. 실제 데이터에서 나온 인덱스 불일치

사용자가 가진 `ai-league-learn-2026-11-22.wacz`(54.9MB)를 열었을 때 문제가 드러났습니다. 이 파일은 py-wacz 0.6.0이 만든 것으로, `software` 필드에 그렇게 적혀 있었습니다.

증상은 인덱스의 오프셋이 실제 레코드와 어긋나는 것이었습니다. 예를 들어 477을 가리키는 항목이 `warcinfo` 레코드 내부를 가리켰습니다. py-wacz가 다른 스트림 기준으로 오프셋을 기록한 것으로 보입니다.

대응은 두 단계입니다.

1. **표본 검사**: 인덱스 항목을 최대 12개까지 균등 간격으로 골라, 그 오프셋에서 실제 레코드를 읽고 `WARC-Target-URI`가 인덱스의 URL과 같은지 봅니다. 90% 이상 맞으면 정상으로 봅니다.
2. **재구성**: 표본 검사가 실패하면 WARC 멤버를 처음부터 다시 읽어 인덱스를 새로 만듭니다. 정렬 기준은 CDXJ와 같고, 페이지 제목도 다시 채웁니다. `ArchiveInfo.index_rebuilt`가 `true`가 됩니다.

이 아카이브는 재구성 후 329개 캡처가 정상적으로 인덱싱됐고, 리플레이에서 HTML, CSS, PNG가 올바른 MIME으로 나왔습니다. "남의 도구가 만든 파일도 열 수 있어야 한다"는 요구를 기능으로 만든 셈입니다.

## 9. 리플레이 서버

`std::net::TcpListener` 위에 최소 HTTP/1.1 서버를 썼습니다. 라우팅은 세 갈래입니다.

- `/api/*`: JSON API
- `/replay/{timestamp}/{url}`: 아카이브 페이지
- 그 외: 내장 홈 화면

리플레이 처리 순서:

1. CDX 인덱스에서 요청 타임스탬프 이전의 가장 가까운 캡처를 찾습니다. `latest`도 받습니다.
2. WARC 레코드를 오프셋으로 읽습니다. WACZ 멤버는 세션마다 한 번 임시 파일로 풀고, 이후에는 파일 탐색으로 읽습니다.
3. 저장된 상태코드와 MIME, 본문을 그대로 돌려줍니다. 리다이렉트는 `Location`을 리플레이 경로로 바꿉니다.
4. HTML이면 태그를 훑어 `href`, `src`, `action`, `poster`, `srcset`과 `<style>` 안의 `url(...)`을 다시 씁니다. `<base href>`도 리플레이를 가리키게 합니다.
5. CSS면 `url(...)`과 `@import`를 다시 씁니다.
6. CSP와 `X-Frame-Options`를 지우고 `X-Wayglass-*` 헤더를 붙입니다.
7. 데이터 URL, `javascript:`, `mailto:`, `#` 같은 참조는 건드리지 않습니다.

상대 경로는 리플레이 URL이 아니라 캡처된 페이지 URL을 기준으로 풉니다. 이 규칙이 없으면 `../style.css` 같은 참조가 `/replay/.../` 기준으로 풀려 404가 납니다.

## 10. 패키징과 64MB 벽

### 첫 시도

단일 플랫폼 패키지는 약 89MB였습니다. 여기에 Heritrix와 JRE를 넣으면 플랫폼당 86MB에서 89MB가 됩니다. 업로드가 실패했고, 원인은 이 연결의 프록시가 64MB를 넘는 본문을 HTTP 413으로 거부하는 것이었습니다.

20MB, 50MB, 64MB로 차례로 올려 한도를 확인했습니다. 64MB는 성공하고 86MB는 실패했습니다.

### 두 아카이브로 분할

그래서 플랫폼마다 두 개로 나눴습니다.

- `wayglass-<platform>`: 바이너리, Heritrix 3.19.0, 문서, `install.sh`
- `wayglass-jre21-<platform>`: jlink로 줄인 Java 21 런타임

같은 폴더에 둘 다 풀면 완성되고, Java 21이 있으면 JRE 쪽은 생략할 수 있습니다. 이 구조는 README와 릴리즈 노트에 적었고, `doctor`가 두 위치를 모두 찾도록 했습니다.

### jlink 런타임

Temurin JDK 21에서 다음 모듈로 런타임을 만들었습니다.

```text
java.base java.logging java.xml java.sql java.management java.naming
java.net.http java.security.jgss jdk.crypto.ec jdk.zipfs java.desktop
java.instrument jdk.unsupported jdk.httpserver java.scripting java.compiler
```

Linux 런타임은 67MB, Windows 런타임은 Windows jmods로 교차 생성해 56MB였습니다. 두 런타임 모두 `heritrix --help`와 실제 크롤에 성공했습니다.

### 업로드와 재검증

릴리즈는 `gh release create`가 토큰 권한 문제로 막혀 API 업로드와 브라우저를 함께 사용했습니다. 업로드 후 다섯 개 자산을 다시 내려받아 `sha256sum -c`로 전부 확인했습니다.

| 파일 | 바이트 | SHA-256 앞부분 |
| --- | ---: | --- |
| `wayglass-linux-x64.tar.gz` | 44,878,010 | `87e94897...` |
| `wayglass-jre21-linux-x64.tar.gz` | 44,696,829 | `4986dce2...` |
| `wayglass-windows-x64.zip` | 44,924,473 | `db1a7e3b...` |
| `wayglass-jre21-windows-x64.zip` | 41,139,739 | `db895a5d...` |
| `wayglass-0.1.0-source.tar.gz` | 178,113 | `1b1c2a4c...` |

## 11. 데스크톱 앱

Tauri v2 셸은 `src-tauri`에 있습니다.

- `ui/index.html`, `ui/style.css`, `ui/app.js`: Archive와 Replay 두 탭
- `src-tauri/src/main.rs`: 폴더 선택, 크롤 실행, 리플레이 서버 시작 명령
- 아이콘은 `scripts/make_icons.py`로 SVG에서 PNG, ICO, ICNS를 생성

UI는 검정과 흰색만 씁니다. 유리 패널, 굵은 제목, URL과 해시는 고정폭 글꼴입니다. 다이얼로그 브리지가 없는 환경에서도 동작하도록 파일 선택 실패 시 입력 필드로 대체하는 처리도 넣었습니다.

빌드는 두 번 시도했습니다.

1. **Linux**: `pkg-config`, GTK, WebKit2GTK가 없고 root가 아니어서 설치할 수 없었습니다.
2. **Windows 크로스**: `windows` 크레이트를 컴파일하다 프로세스당 `RLIMIT_DATA` 2GB에 걸려 SIGABRT가 났습니다. 디버그 정보를 줄여도 같은 지점에서 멈췄습니다.

그래서 GUI 바이너리는 이번 릴리즈에 넣지 않았습니다. 대신 다음을 남겼습니다.

- `ci/release.yml`: Actions가 가능해지면 그대로 쓸 수 있는 빌드 워크플로. 토큰이 워크플로 파일을 만들 수 없어 `.github/workflows` 밖에 두었습니다.
- `scripts/stage_resources.sh`: Heritrix와 JRE를 `resources/`로 복사하는 스크립트.
- README의 플랫폼별 빌드 절차.

## 12. 검증

### 단위 테스트

`cargo test --workspace`는 12개 테스트를 돌립니다. 2026-11-23에 다시 실행해 12개 모두 통과를 확인했습니다.

- CDXJ 실제 WACZ 라인 파싱
- Heritrix cxml에 시드와 한도가 들어가는지
- CSS `url()` 재작성
- 리플레이 링크 재작성
- URL 파싱, 퍼센트 왕복, SURT 형태, 상대 경로 해석
- base32 왕복, 사람이 읽는 바이트 표기, 타임스탬프 변환
- WARC 레코드와 오프셋

### 통합 검증

- `https://example.com/` 실제 크롤 → WACZ → `validate` 통과
- 배포 패키지를 그대로 풀어 `doctor` → `archive` → `validate` 전 과정 통과
- 54.9MB 제3자 WACZ 열기, 329개 캡처 인덱싱, 리플레이 MIME 확인
- 깨진 인덱스 아카이브에서 `index_rebuilt=true` 확인
- Windows 바이너리 PE 헤더와 임포트 확인

## 13. 남은 일

- GUI 바이너리: GTK/WebKit이 있는 Linux 또는 MSVC와 메모리 여유가 있는 Windows에서 빌드.
- Windows CLI 실행 검증: 실제 Windows 기기에서 `doctor`, `archive`, `serve`.
- WACZ authsign: 데이터패키지 서명과 공개키 검증.
- Heritrix 정책 노출: 제외 규칙, robots 정책, 대역폭 제한.
- 리플레이 JS 처리: 서비스 워커와 동적 요청을 아카이브 안에서 가로채는 옵션.
- 대용량 아카이브: 인덱스 메모리 사용량과 스트리밍 검증.

## 14. 재현 명령

```bash
# CLI 빌드와 테스트
cargo build --release -p wayglass-cli
cargo test --workspace

# 실제 크롤
./target/release/wayglass doctor
./target/release/wayglass archive https://example.com/ --out example.wacz
./target/release/wayglass validate example.wacz
./target/release/wayglass serve example.wacz --port 8080

# 릴리즈 패키지
scripts/stage_resources.sh <heritrix-3.19.0> <jre21>
scripts/package_release.sh
```
