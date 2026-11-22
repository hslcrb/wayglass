# Wayglass

<p align="center"><img src="assets/logo/wayglass-256.png" width="96" alt="Wayglass"></p>

미니멀 웹 아카이버와 웨이백 리플레이. Heritrix 3.19.0과 Rust로 작성한 WARC/WACZ 코어 위에서 동작합니다.
페이지를 수집해 WACZ로 묶고, 웨이백머신처럼 로컬에서 다시 열어 봅니다. HTML, CSS, JS, 이미지, 폰트까지 모두 아카이브에서 나옵니다.

```
wayglass archive https://example.com/ --out example.wacz
wayglass serve example.wacz --port 8080
```

## 무엇을 하는가

- **수집**: Heritrix 3.19.0 사용. 릴리즈 패키지에는 잘라낸 Java 21 런타임이 함께 들어 있어 별도 설치가 필요 없습니다.
- **패키징**: WACZ 1.1.1 규격. `datapackage.json`, `datapackage-digest.json`, `archive/*.warc.gz`, `indexes/index.cdx.gz`, `pages/pages.jsonl`.
- **리플레이**: `http://127.0.0.1:{port}/replay/{타임스탬프}/{원본 URL}`. HTML과 CSS 안의 링크를 아카이브 안으로 다시 써 주고, 원본 MIME 타입과 상태코드를 그대로 돌려줍니다. CSP와 프레임 차단 헤더는 걷어내 앱 안에서 렌더되게 합니다.
- **검사**: 상태코드, MIME, HTTP 헤더, WARC 오프셋, 페이로드 SHA-256, 레코드 SHA-256.
- **검증**: 데이터패키지 다이제스트, 리소스 해시와 크기, 인덱스 오프셋, 모든 레코드 판독 여부.
- **스스로 고치기**: 다른 도구가 만든 WACZ 가운데 인덱스 오프셋이 실제 레코드와 어긋난 경우를 감지하면, WARC를 다시 읽어 인덱스를 스스로 재구성합니다.

## 설치

### 릴리즈 패키지 (Linux, Windows)

플랫폼마다 두 개로 나뉘어 있습니다. 같은 폴더에 둘 다 풀면 완성됩니다.

- `wayglass-linux-x64.tar.gz`: `wayglass` 실행 파일, `resources/heritrix`(Heritrix 3.19.0), 문서, `install.sh`.
- `wayglass-jre21-linux-x64.tar.gz`: `resources/jre`, jlink로 줄인 Java 21 런타임.
- `wayglass-windows-x64.zip`: `wayglass.exe`, `resources/heritrix`, 문서.
- `wayglass-jre21-windows-x64.zip`: `resources/jre`.

```bash
mkdir wayglass && cd wayglass
tar -xzf ../wayglass-linux-x64.tar.gz
tar -xzf ../wayglass-jre21-linux-x64.tar.gz
./wayglass doctor
```

이미 Java 21이 있으면 JRE 압축은 받지 않아도 됩니다. 실행 파일은 자기 옆의 `resources/heritrix`와 `resources/jre`를 먼저 찾고, 그다음 `WAYGLASS_HERITRIX_HOME`, `WAYGLASS_JAVA_HOME`, 마지막으로 `PATH`의 `java`를 사용합니다.

### 소스에서

```bash
cargo build --release -p wayglass-cli
./target/release/wayglass doctor
```

## CLI

```
wayglass archive <url> --out <file.wacz> [--depth N] [--max-urls N] [--work-dir DIR]
wayglass inspect <archive> [--json]
wayglass timeline <archive> [--url FILTER] [--limit N] [--json]
wayglass fetch <archive> <url> [--timestamp TS] [--out FILE] [--json]
wayglass validate <archive> [--json]
wayglass serve <archive> [--port PORT] [--host HOST] [--json]
wayglass doctor [--json]
```

모든 명령이 `--json`을 받고 표준출력에 JSON 객체 하나를 냅니다. AI 에이전트가 화면을 긁지 않고 그대로 파싱할 수 있습니다.
종료 코드: `0` 정상, `1` 입출력, `2` 사용법, `3` 찾을 수 없음, `4` 아카이브 손상, `5` 미지원, `6` 도구 없음, `7` 수집 실패.

```bash
# 2홉까지 300페이지 수집
wayglass archive https://docs.example.org/ --out ~/captures/docs.wacz --depth 2 --max-urls 300

# 안에 뭐가 있나
wayglass inspect ~/captures/docs.wacz --json

# "pricing"이 들어간 캡처만 시간순으로
wayglass timeline ~/captures/docs.wacz --url pricing

# 캡처된 CSS 하나만 꺼내기
wayglass fetch ~/captures/docs.wacz https://docs.example.org/app.css --out /tmp/old.css

# 무결성 확인 후 열기
wayglass validate ~/captures/docs.wacz
wayglass serve ~/captures/docs.wacz --port 8080
```

## 데스크톱 앱

`src-tauri`는 Tauri v2 앱입니다. 탭 두 개로 동작합니다.

- **Archive**: 저장 폴더 선택, URL 입력, 홉 수와 페이지 한도 설정, Heritrix 진행률과 로그 실시간 표시, 완료 후 폴더 열기나 리플레이 탭에서 바로 열기.
- **Replay**: `.wacz` 또는 `.warc` 열기, 수집된 URL 검색, 타임라인에서 스냅샷 선택, 내장 프레임에 페이지 표시, 헤더와 다이제스트 검사.

UI는 검정과 흰색만 씁니다. 유리 패널, `Noto Sans KR`에 URL·해시·로그는 `JetBrains Mono`.

빌드는 플랫폼 도구가 갖춰진 환경에서:

- Linux: `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libsoup-3.0-dev`, `build-essential`
- Windows: MSVC 빌드 도구와 WebView2 (Windows 10, 11 기본 탑재)

```bash
cargo build --release --manifest-path src-tauri/Cargo.toml
```

## 리플레이 동작 방식

`GET /replay/{타임스탬프}/{URL}` 요청이 오면:

1. CDX 인덱스에서 해당 시각 이전의 가장 가까운 캡처를 찾습니다.
2. WARC 레코드를 오프셋으로 읽습니다. WACZ 멤버는 세션마다 한 번 임시 파일로 풀어 둡니다.
3. 저장된 상태코드, MIME 타입, 본문을 그대로 돌려줍니다.
4. HTML이면 `href`, `src`, `action`, `poster`, `srcset`, 인라인 `url(...)`을 `/replay/{타임스탬프}/{절대 URL}`로 다시 씁니다. `<base href>`도 리플레이를 가리키게 바꿉니다.
5. CSS면 `url(...)`과 `@import`를 다시 씁니다.
6. CSP와 `X-Frame-Options`는 지우고 `X-Wayglass-*` 헤더로 캡처 정보를 붙입니다.

API: `/api/info`, `/api/pages`, `/api/urls?q=&limit=`, `/api/timeline?url=`, `/api/snapshots?url=`, `/api/record?url=&ts=`.

한계도 분명합니다. 자바스크립트가 만드는 요청은 프레임 밖 실시간 웹으로 나가고, 서비스 워커에 기대는 페이지는 원래와 똑같이 동작하지 않습니다. 다만 아카이브가 가진 HTML과 CSS는 언제나 아카이브에서 나옵니다.

## 저장소 구조

```
crates/wayglass-core   WARC 읽기/쓰기, CDXJ, WACZ 패키징, 리플레이 서버, Heritrix 관리
crates/wayglass-cli    `wayglass` 실행 파일
src-tauri              Tauri v2 데스크톱 앱 (ui/에 프런트엔드)
assets/profile-crawler-beans.cxml   Heritrix 작업 템플릿 (Apache 2.0, NOTICE 참고)
scripts                아이콘 생성, 리소스 준비, 릴리즈 패키징
```

## 라이선스

이 저장소의 코드는 MIT. Heritrix는 Apache 2.0, 함께 배포하는 Java 런타임은 GPLv2 + Classpath Exception입니다. `NOTICE`를 보세요.

만든 사람: [hslcrb](https://github.com/hslcrb)
