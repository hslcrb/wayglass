# Wayglass — Integrated history

## ko
### E01 — 기록과 재생의 분리
Wayglass는 권한 있는 웹 자료를 수집하고 로컬에서 다시 열기 위한 도구다. Rust 코어와 CLI를 분리하고 Heritrix 3.19.0을 수집 엔진으로 사용한다. Tauri 2 데스크톱 셸은 별도 워크스페이스로 관리된다.
### E02 — 보존 정확도
WACZ 1.1.1 패키징은 WARC, CDXJ, 페이지 메타데이터와 해시를 연결한다. archive.rs는 인덱스가 맞지 않을 때 재구성하는 경로를 갖는다. 기존 개발기의 329개 캡처 검증은 당시 기록이며 이번 재시험은 아니다.
### E03 — 배포와 디자인
원본 4개 커밋은 최초 구현, 분할 패키지 설명, README 로고 추가, 상세 개발기 순이다. v0.1.0 릴리즈에는 6개 자산이 등록되어 있다. 검정과 흰색의 모래시계 SVG 및 UI 색상 토큰은 소스에서 확인했다. GUI 실행 검증은 남아 있다.
### E04 — 보호와 한계
접근 권한과 저작권을 존중해야 한다. 로컬 재생이 안전한 격리를 보장하는 것은 아니다. 기존 CSP 설정과 재생 콘텐츠의 외부 통신은 추가 검토가 필요하다. 이번 실행은 전체 checkout 및 Rust 빌드가 막혔으며 완수 판정이 아니다.

## en
### E01 — Separating capture and replay
Wayglass aims to preserve authorized web material and reopen it locally. It separates the Rust core and CLI and uses Heritrix 3.19.0 for capture. The Tauri 2 desktop shell is maintained separately from the workspace.
### E02 — Preservation accuracy
WACZ 1.1.1 packaging connects WARC, CDXJ, page metadata and hashes. archive.rs has a reconstruction path for mismatched indexes. The 329 captures verified in the original development log are historical evidence, not a new test.
### E03 — Distribution and design
The 4 original commits cover initial implementation, split-package documentation, a README logo and a detailed development log. The v0.1.0 release lists 6 assets. The monochrome hourglass SVG and UI color tokens were inspected in source. GUI execution remains unverified.
### E04 — Protection and limits
Respect access authorization and copyright. Local replay does not guarantee safe isolation. Existing CSP settings and outbound requests from replayed content require further review. Full checkout and Rust builds were blocked in this run; completion is not claimed.

## ja
### E01 — 収集と再生の分離
Wayglassは許可されたウェブ資料を保存し、ローカルで再び開くためのツールである。RustのコアとCLIを分離し、収集にはHeritrix 3.19.0を用いる。Tauri 2のデスクトップシェルは別のワークスペースとして管理される。
### E02 — 保存の正確性
WACZ 1.1.1のパッケージ化はWARC、CDXJ、ページのメタデータとハッシュを結び付ける。archive.rsには不一致のインデックスを再構築する経路がある。既存の開発記録にある329件の検証は当時の証拠であり、今回の再試験ではない。
### E03 — 配布とデザイン
元の4コミットは初期実装、分割パッケージの説明、READMEへのロゴ追加、詳細な開発記録の順である。v0.1.0のリリースには6件の資産が登録されている。白黒の砂時計SVGとUIの色トークンをソースで確認した。GUIの実行検証は未完了である。
### E04 — 保護と限界
アクセス権限と著作権を尊重する必要がある。ローカル再生は安全な隔離を保証しない。既存のCSP設定と再生コンテンツの外部通信は追加の検討を要する。今回は完全なチェックアウトとRustビルドが阻まれ、完了とは判定しない。
