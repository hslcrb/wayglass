# Wayglass

<p align="center"><img src="assets/logo/wayglass-256.png" width="96" alt="Wayglass"></p>

Heritrix 3.19.0과 Rust로 쓴 WARC/WACZ 코어 위에서 도는 미니멀 웹 아카이버이자 웨이백 리플레이입니다.

페이지를 수집해 WACZ로 묶고, 웨이백머신처럼 로컬에서 다시 열어 봅니다. HTML, CSS, JS, 이미지, 폰트까지 모두 아카이브에서 나옵니다.

```
wayglass archive https://example.com/ --out example.wacz
wayglass serve example.wacz --port 8080
```

- 릴리즈: https://github.com/hslcrb/wayglass/releases/tag/v0.1.0
- 개발기: [docs/DEVLOG.md](docs/DEVLOG.md)
- [한국어·English·日本語 통합 개발기](docs/integrated-history/history.md): 구현 근거와 조사·검증 범위
- English README: [README.md](README.md)

## 현재 상태

0.1.0은 Linux와 Windows용 CLI, WACZ 쓰기와 읽기, 로컬 리플레이 서버, Tauri v2 데스크톱 앱 소스를 담고 있습니다. Linux CLI는 로컬에서 실행해 검증했습니다. Windows CLI는 교차 빌드와 임포트 검사만 했으며 Windows에서 실행하지 않았습니다. 데스크톱 앱은 소스만 포함하며 바이너리는 이번 릴리즈에 없습니다. 빌드 환경에 GTK/WebKit 개발 라이브러리가 없고 프로세스당 메모리 한도가 2GB였기 때문입니다. 빌드 방법은 "데스크톱 앱" 절에 있습니다.

## 설계 원칙

1. **아카이브가 진실이다.** 캡처에 대한 정보를 별도 데이터베이스에 두지 않습니다. 다른 기기, 다른 도구로 `.wacz` 파일을 열어도 그 안에 리플레이에 필요한 모든 것이 있습니다.
2. **CLI는 에이전트를 먼저 생각한다.** 모든 명령이 `--json`을 받고 표준출력에 JSON 객체 하나만 냅니다. 종료 코드는 고정되어 있고 문서에 적혀 있습니다. 진행 메시지는 표준오류로 보내므로 표준출력을 그대로 파이프할 수 있습니다.
3. **의존성을 줄인다.** 코어는 serde, serde_json, flate2, sha1, sha2, zip만 씁니다. 비동기 런타임도, HTTP 프레임워크도, CLI 경로의 웹뷰도 없습니다.
4. **하나의 코어, 두 개의 껍데기.** 데스크톱 앱과 CLI가 같은 코어 크레이트를 호출합니다. UI는 검정과 흰색만 씁니다. 강조색은 없습니다.

## 아키텍처

```text
                     wayglass archive <url> --out site.wacz
                                    │
              ┌─────────────────────┴─────────────────────┐
              │  Heritrix 3.19.0 (Java 21)                │
              │  crawler-beans.cxml 생성:                 │
              │  시드, 홉 한도, 문서 수 한도,             │
              │  연락처 URL, 작업 디렉터리                │
              └─────────────────────┬─────────────────────┘
                                    │  *.warc.gz
                                    ▼
              ┌───────────────────────────────────────────┐
              │  wayglass-core (Rust)                     │
              │  WARC 리더 → CDXJ 인덱스 → WACZ 라이터    │
              │  페이지 목록, 다이제스트, 정렬된 인덱스   │
              └─────────────────────┬─────────────────────┘
                                    │  site.wacz
              ┌─────────────────────┴─────────────────────┐
              │  읽기 쪽                                  │
              │  ├ 리플레이 서버  /replay/{ts}/{url}      │
              │  ├ JSON API       /api/*                  │
              │  ├ CLI            inspect, timeline, ...  │
              │  └ Tauri 셸       Archive, Replay 탭      │
              └───────────────────────────────────────────┘
```

수집 쪽은 Heritrix를 감싼 얇은 관리자입니다. 작업 설정을 쓰고, 번들 또는 시스템 Java로 Heritrix jar를 실행하고, 크롤 로그를 따라가며, Heritrix가 만든 WARC를 찾아 WACZ 라이터에 넘깁니다. 읽기 쪽은 Java가 필요 없습니다.

## 무엇을 하는가

- **수집**: Heritrix 3.19.0. 릴리즈 패키지에는 jlink로 줄인 Java 21 런타임이 들어 있거나, 직접 설치한 Java 21을 지정할 수 있습니다.
- **패키징**: WACZ 1.1.1 규격.
  - `datapackage.json`: 리소스, 해시, 크기
  - `datapackage-digest.json`: 데이터패키지 다이제스트
  - `archive/*.warc.gz`
  - `indexes/index.cdx.gz`: 정렬된 CDXJ 인덱스
  - `pages/pages.jsonl`: HTML 캡처마다 한 줄
- **리플레이**: `/replay/{타임스탬프}/{URL}`이 저장된 상태코드와 MIME을 돌려주고, HTML과 CSS의 참조를 아카이브 안으로 다시 씁니다. CSP와 프레임 차단 헤더는 지우고 `X-Wayglass-*` 메타데이터 헤더를 붙입니다.
- **검사**: 상태코드, MIME, HTTP 헤더, WARC 오프셋, 페이로드 SHA-256, 레코드 SHA-256.
- **검증**: 데이터패키지 다이제스트, 리소스 해시와 크기, 인덱스 오프셋, 모든 레코드 판독 여부.
- **스스로 고치기**: 다른 도구가 만든 WACZ 가운데 인덱스 오프셋이 실제 레코드와 어긋난 경우를 감지하면 WARC를 다시 읽어 인덱스를 재구성합니다.
- **타임라인과 추출**: 캡처를 시간순으로 나열하고 URL 일부로 거르며, 브라우저 없이 캡처된 리소스 하나를 꺼냅니다.

### WACZ 구조

```text
site.wacz
├── datapackage.json          프로필, WACZ 버전, 리소스, 대표 페이지
├── datapackage-digest.json   datapackage.json의 sha256
├── archive/
│   └── data.warc.gz          Heritrix가 만든 WARC 1.1 레코드
├── indexes/
│   └── index.cdx.gz          CDXJ, SURT 키와 타임스탬프로 정렬
└── pages/
    └── pages.jsonl           HTML 페이지마다 URL, 제목, 타임스탬프
```

WACZ 멤버는 세션마다 한 번 임시 디렉터리에 풀립니다. 그 뒤 레코드 접근은 파일 탐색이므로, 50MB 아카이브를 요청마다 압축 해제하지 않습니다.

## 설치

### 릴리즈 패키지 (Linux, Windows)

플랫폼마다 두 개의 압축 파일로 나뉩니다. 업로드 경로가 64MB를 넘는 파일을 거부해서 생긴 분할이고, 같은 폴더에 둘 다 풀면 완성됩니다.

| 파일 | 크기 | 내용 |
| --- | ---: | --- |
| `wayglass-linux-x64.tar.gz` | 44,878,010 B | `wayglass`, `resources/heritrix`(Heritrix 3.19.0), 문서, `install.sh` |
| `wayglass-jre21-linux-x64.tar.gz` | 44,696,829 B | `resources/jre`, jlink로 줄인 Java 21 런타임(풀면 67MB) |
| `wayglass-windows-x64.zip` | 44,924,473 B | `wayglass.exe`, `resources/heritrix`, 문서 |
| `wayglass-jre21-windows-x64.zip` | 41,139,739 B | `resources/jre`(풀면 56MB) |
| `wayglass-0.1.0-source.tar.gz` | 178,113 B | v0.1.0 태그 소스 |
| `SHA256SUMS` | 473 B | 위 파일들의 체크섬 |

```bash
mkdir wayglass && cd wayglass
tar -xzf ../wayglass-linux-x64.tar.gz
tar -xzf ../wayglass-jre21-linux-x64.tar.gz
./wayglass doctor
```

Windows에서는 두 zip을 같은 폴더에 풀고 `wayglass.exe doctor`를 실행합니다.

이미 Java 21이 있으면 JRE 압축은 받지 않아도 됩니다. 도구 탐색 순서:

1. 실행 파일 옆의 `resources/heritrix`와 `resources/jre`
2. `WAYGLASS_HERITRIX_HOME`, `WAYGLASS_JAVA_HOME`
3. `PATH`의 `heritrix`와 `java`

`wayglass doctor`는 찾은 것과 찾아본 위치를 모두 보여 줍니다. 런타임이 없을 때 스택트레이스 대신 한 줄 진단이 나오는 이유입니다.

### 소스에서

```bash
cargo build --release -p wayglass-cli
./target/release/wayglass doctor
```

CLI는 C 툴체인 말고는 시스템 라이브러리가 필요 없습니다. 데스크톱 앱은 GTK와 WebKit이 필요하며 아래에 적었습니다.

## CLI

```
wayglass archive <url> --out <file.wacz> [--depth N] [--max-urls N] [--work-dir DIR]
wayglass inspect <archive> [--json]
wayglass timeline <archive> [--url FILTER] [--limit N] [--json]
wayglass fetch <archive> <url> [--timestamp TS] [--out FILE] [--json]
wayglass validate <archive> [--json]
wayglass serve <archive> [--port PORT] [--host HOST] [--json]
wayglass doctor [--json]
wayglass version | help
```

| 명령 | 하는 일 | 주요 옵션 | 사람용 출력 |
| --- | --- | --- | --- |
| `archive` | 사이트를 크롤해 WACZ 작성 | `--out`, `--depth`(기본 1), `--max-urls`(기본 200), `--work-dir` | 경로, 크기, sha256, 페이지 수 |
| `inspect` | 아카이브 요약 | `--json` | 형식, 크기, 캡처 수, 페이지, 시간 범위 |
| `timeline` | 캡처를 시간순으로 | `--url` 부분 문자열, `--limit` | 타임스탬프, 상태, MIME, URL |
| `fetch` | 캡처 하나를 꺼내기 | `--timestamp`, `--out` | 표준출력 또는 파일 |
| `validate` | 무결성 검사 | `--json` | 검사별 `[ok]` 또는 `[!!]` |
| `serve` | 리플레이 서버 실행 | `--port`(기본 8080), `--host`(기본 127.0.0.1) | 아카이브와 페이지 URL |
| `doctor` | 도구 점검 | `--json` | Java와 Heritrix 경로, 버전, 찾아본 위치 |

모든 명령이 `--json`과 `-q`/`--quiet`를 받습니다. `--json`이면 표준출력에 JSON 객체 하나가 나가고 진행 메시지는 표준오류로 갑니다. 종료 코드:

| 코드 | 의미 |
| ---: | --- |
| 0 | 정상 |
| 1 | 입출력 오류 |
| 2 | 사용법 오류 |
| 3 | 찾을 수 없음 |
| 4 | 아카이브 손상 |
| 5 | 미지원 |
| 6 | 도구 없음 |
| 7 | 수집 실패 |

`inspect --json`의 대표 형태:

```json
{
  "path": "example.wacz",
  "kind": "wacz",
  "wacz_version": "1.1.1",
  "size_bytes": 54900000,
  "snapshots": 329,
  "urls": 290,
  "pages": 12,
  "earliest": "2026-11-22T12:00:00Z",
  "latest": "2026-11-22T12:04:10Z",
  "index_rebuilt": false
}
```

`archive --json`은 `build`(경로, 바이트, sha256, 페이지, 리소스, WARC 파일), `documents`, `duration_secs`, `job_dir`, `finished_at`을 더합니다. `fetch --json`은 `status`, `mime`, `bytes`, `sha256`, `record_sha256`과 텍스트 `body` 또는 `body_base64`를 냅니다. `validate --json`은 `ok`, `entries`, `checks[]`, `issues[]`를 냅니다.

예시:

```bash
# 2홉까지 300페이지 수집
wayglass archive https://docs.example.org/ --out ~/captures/docs.wacz --depth 2 --max-urls 300

# 안에 뭐가 있나
wayglass inspect ~/captures/docs.wacz --json | jq '.snapshots, .pages'

# "pricing"이 들어간 캡처만 시간순으로
wayglass timeline ~/captures/docs.wacz --url pricing --json

# 캡처된 CSS 하나만 꺼내기
wayglass fetch ~/captures/docs.wacz https://docs.example.org/app.css --out /tmp/old.css

# 무결성 확인 후 열기
wayglass validate ~/captures/docs.wacz
wayglass serve ~/captures/docs.wacz --port 8080
```

## 리플레이 서버

`GET /replay/{타임스탬프}/{URL}`:

1. CDX 인덱스에서 해당 시각 이전의 가장 가까운 캡처를 찾습니다.
2. WARC 레코드를 오프셋으로 읽습니다. WACZ 멤버는 세션마다 한 번 임시 파일로 풀어 둡니다.
3. 저장된 상태코드, MIME, 본문을 그대로 돌려줍니다.
4. HTML이면 `href`, `src`, `action`, `poster`, `srcset`, 인라인 `url(...)`을 `/replay/{타임스탬프}/{절대 URL}`로 다시 씁니다. `<base href>`도 리플레이를 가리키게 바꿉니다.
5. CSS면 `url(...)`과 `@import`를 다시 씁니다.
6. CSP와 `X-Frame-Options`는 지우고 `X-Wayglass-*` 헤더로 캡처 정보를 붙입니다.
7. 상대 참조는 리플레이 URL이 아니라 캡처된 페이지 URL을 기준으로 풉니다. 그래서 아카이브된 페이지의 링크 구조가 원본과 같게 유지됩니다.

API:

| 엔드포인트 | 반환 |
| --- | --- |
| `/api/info` | 아카이브 요약 |
| `/api/pages` | 제목이 붙은 페이지 목록 |
| `/api/urls?q=&limit=` | 부분 문자열과 맞는 URL |
| `/api/timeline?url=` | 한 URL의 캡처를 시간순으로 |
| `/api/snapshots?url=` | 한 URL의 스냅샷 타임스탬프 |
| `/api/record?url=&ts=` | 레코드 하나의 상태, 헤더, MIME, SHA-256 |

한계도 분명합니다. 자바스크립트가 만드는 요청은 프레임 밖 실시간 웹으로 나가고, 서비스 워커에 기대는 페이지는 원래와 똑같이 동작하지 않습니다. 다만 아카이브가 가진 HTML과 CSS는 언제나 아카이브에서 나옵니다.

## 데스크톱 앱

`src-tauri`는 Tauri v2 셸입니다. 탭 두 개로 동작합니다.

- **Archive**: 저장 폴더 선택, URL 입력, 홉 수와 페이지 한도 설정, Heritrix 진행률과 로그 실시간 표시, 완료 후 폴더 열기나 리플레이 탭에서 바로 열기.
- **Replay**: `.wacz` 또는 `.warc` 열기, 수집된 URL 검색, 타임라인에서 스냅샷 선택, 내장 프레임에 페이지 표시, 헤더와 다이제스트 검사.

UI는 검정과 흰색만 씁니다. 유리 패널, `Noto Sans KR`에 URL·해시·로그는 `JetBrains Mono`. `ui/`에 `index.html`, `style.css`, `app.js`가 있고, Rust 쪽이 파일 선택, 크롤 실행, 리플레이 서버 시작 명령을 노출합니다.

빌드는 플랫폼 도구가 갖춰진 환경에서:

- Linux: `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libsoup-3.0-dev`, `build-essential`
- Windows: MSVC 빌드 도구와 WebView2(Windows 10, 11 기본 탑재)
- 먼저 도구를 묶습니다: `scripts/stage_resources.sh <heritrix home> <jre home>`가 `resources/`로 복사해 패키징된 앱이 찾을 수 있게 합니다.

```bash
cargo build --release --manifest-path src-tauri/Cargo.toml
```

`src-tauri`는 워크스페이스에서 제외되어 있어 CLI 빌드가 GTK나 WebKit을 끌어오지 않습니다. `ci/release.yml`에는 CLI와 GUI를 GitHub 러너에서 빌드하는 워크플로가 준비되어 있습니다. 저장소 토큰이 워크플로 파일을 만들 수 없어 `.github/workflows` 밖에 두었고, Actions가 가능해지면 그 자리로 옮기면 됩니다.

## 릴리즈 패키지 만들기

```bash
scripts/stage_resources.sh /path/to/heritrix-3.19.0 /path/to/jre21
scripts/package_release.sh
```

`package_release.sh`가 릴리즈 바이너리를 빌드하고, 플랫폼마다 두 압축 파일을 만들고, 소스 타르볼과 `SHA256SUMS`를 함께 기록합니다. Linux JRE는 Temurin 21에서 `jlink`로 만들고, Windows JRE는 빌드 호스트가 Linux라 Windows jmods로 교차 생성합니다.

0.1.0에 쓴 도구 체인:

- rustc 1.100.0, cargo 1.100.0
- Linux 링커: `tools/bin`의 `cc` 래퍼를 거친 zig 0.17.1
- Windows 크로스 링커: LLVM-mingw 20261117, 빈 `libgcc.a` 스텁과 `libunwind.a`를 `libgcc_eh.a` 대신 사용
- Java: Eclipse Temurin JDK 21 (JRE 생성과 테스트 중 Heritrix 실행)

0.1.0 바이너리는 GitHub Actions가 아니라 이 환경에서 직접 빌드해 릴리즈에 올렸습니다.

## 검증

| 항목 | 결과 |
| --- | --- |
| `cargo test --workspace` | 12개, 12개 통과 |
| 경량 JRE로 Heritrix | `--help` 동작, `https://example.com/` 실제 크롤 완료 |
| 배포 패키지 그대로 풀기 | 두 압축을 한 폴더에 풀자 `doctor`가 JRE와 Heritrix를 찾고, `archive`가 WACZ를 쓰고, `validate` 통과 |
| 실제 제3자 WACZ | 54.9MB `ai-league-learn-2026-11-22.wacz`, 329개 캡처 인덱싱, HTML/CSS/PNG가 올바른 MIME으로 서빙, 링크 재작성, `/api/record`가 헤더와 SHA-256 반환 |
| 깨진 인덱스 복구 | py-wacz 0.6.0 아카이브의 오프셋이 `warcinfo` 내부를 가리킴, 감지 후 재구성, `index_rebuilt=true` |
| Windows 바이너리 | PE32+ 콘솔 실행 파일, `msvcrt`, `kernel32`, `ntdll`, `ws2_32`, `bcryptprimitives` 임포트 확인. 교차 빌드만 했고 Windows에서 실행하지는 않음 |
| 릴리즈 자산 | 압축 5개와 `SHA256SUMS` 업로드 후 다시 내려받아 `sha256sum -c` 전부 ok |

0.1.0 자산의 체크섬은 릴리즈 페이지와 `SHA256SUMS`에 있습니다.

## 저장소 구조

```text
crates/wayglass-core   WARC 읽기/쓰기, CDXJ, WACZ 패키징, 리플레이 서버, Heritrix 관리
crates/wayglass-cli    `wayglass` 실행 파일
src-tauri              Tauri v2 데스크톱 앱 (ui/에 프런트엔드)
assets/profile-crawler-beans.cxml   Heritrix 작업 템플릿 (Apache 2.0, NOTICE 참고)
scripts                아이콘 생성, 리소스 준비, 릴리즈 패키징
ci/release.yml         GitHub Actions 워크플로, .github/workflows 밖에 보관
docs/DEVLOG.md         0.1.0을 만든 과정과 실패 기록
```

코어 모듈:

| 파일 | 역할 | 줄 수 |
| --- | --- | ---: |
| `warc.rs` | WARC 레코드 읽기와 쓰기, gzip 판별, 오프셋, 구분자 | 419 |
| `cdxj.rs` | CDXJ 줄 파싱과 정렬 | 155 |
| `wacz.rs` | 데이터패키지, 다이제스트, 인덱스와 페이지 목록 작성, 검증 | 395 |
| `archive.rs` | WACZ/WARC 열기, 인덱스 오프셋 표본 검사, 인덱스 재구성 | 696 |
| `replay.rs` | HTTP 서버, 리플레이 라우팅, HTML과 CSS 재작성 | 787 |
| `heritrix.rs` | 도구 탐색, cxml 생성, 크롤 프로세스와 진행률 | 612 |
| `url.rs` | URL 정규화, SURT 키, 상대 경로 해석 | 279 |

## 알려진 한계

- **GUI 바이너리**: 0.1.0은 소스만. Linux는 GTK/WebKit 개발 패키지가 필요하고, Windows 교차 빌드는 `windows` 크레이트를 컴파일하다 프로세스당 2GB 데이터 한도에 걸렸습니다.
- **Windows CLI**: 교차 빌드와 임포트 검사만 했고 Windows에서 실행하지 않았습니다.
- **리플레이 시 자바스크립트**: 동적으로 만드는 요청은 리플레이 계층이 잡지 않습니다. JS가 많은 사이트는 브라우저 기반 기록 도구가 필요합니다.
- **서비스 워커**: 서비스 워커에 의존하는 페이지는 똑같이 재현되지 않습니다.
- **WACZ 서명**: 데이터패키지 다이제스트는 쓰지만 암호학적 서명(authsign 블록)은 없습니다.
- **Heritrix 정책**: 생성 프로필은 홉, 문서 수, 연락처 URL만 노출합니다. Heritrix의 모든 정책 값을 다루지는 않습니다.

## 라이선스

이 저장소의 코드는 MIT. Heritrix는 Apache 2.0, 함께 배포하는 Java 런타임은 GPLv2 + Classpath Exception입니다. `NOTICE`를 보세요.

만든 사람: [hslcrb](https://github.com/hslcrb)
