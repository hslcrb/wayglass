# Wayglass · Integrated history

## ko
### E01 · 기록과 재생의 분리
Wayglass는 권한 있는 웹 자료를 로컬에서 보존하고 다시 열기 위한 도구다. 최초 커밋 ba8e329는 Rust 코어와 CLI, Heritrix 3.19.0 연동, Tauri 2 데스크톱 셸을 함께 도입했다. Cargo.toml은 core와 CLI만 기본 워크스페이스에 포함하여 GUI 의존성과 분리한다. core의 WARC 파서와 WACZ 패키징, CLI의 오류 코드와 GUI의 진행 표시가 서로 다른 사용 환경을 담당한다.
### E02 · 보존 정확도와 실패 복구
WACZ 1.1.1 패키징은 WARC, CDXJ, 페이지 메타데이터와 해시를 연결한다. warc.rs는 레코드 오프셋을 추적하고 archive.rs는 인덱스 불일치 시 재구성하는 경로를 갖는다. 기존 개발기는 구분자 처리 오류와 54.9MB 외부 아카이브의 329개 캡처 복구를 기록한다. 이것은 당시 기록이지 현재 시험 결과는 아니다. 해시 일치도 출처의 진정성이나 수집의 적법성을 보증하지 않는다.
### E03 · 배포와 시각 언어
원본 4개 커밋의 순서는 ba8e329 최초 구현, cc2d9cd 플랫폼별 2개 패키지, 21b5016 README 로고, c507ad7 상세 안내와 개발기다. v0.1.0 태그는 최초 커밋을 가리키며 릴리즈에는 체크섬을 포함한 6개 자산이 있다. 기존 개발기는 업로드 용량 제한으로 JRE를 분리했다고 설명한다. 검정 배경과 흰 모래시계의 PNG 8종을 실제 열람했고 ICO와 ICNS는 컨테이너 바이트를 확인했다. GUI 설치 및 릴리즈 실행은 다시 검증하지 못했다.
### E04 · 보호와 현재 검증의 경계
NOTICE는 Heritrix의 Apache 2.0 라이선스와 Temurin JRE의 별도 라이선스를 명시한다. 권한 없는 자료를 수집하지 않고 개인정보와 저작권을 존중해야 한다. 로컬 재생은 안전한 격리를 자동으로 보장하지 않으며 기존 CSP와 외부 통신은 추가 검증 대상이다. 이번 작업은 제품 런타임을 변경하지 않고 독립 문서 페이지를 구현했다. 전체 checkout과 Rust 빌드는 여전히 환경 차단 상태다.

## en
### E01 · Separating capture and replay
Wayglass aims to preserve authorized web material and reopen it locally. The root commit ba8e329 introduced the Rust core and CLI, Heritrix 3.19.0 integration and Tauri 2 desktop shell. Cargo.toml includes only core and CLI in the default workspace, separating GUI dependencies. The core WARC parser and WACZ packaging, CLI error codes and GUI progress display address different usage contexts.
### E02 · Preservation accuracy and recovery
WACZ 1.1.1 packaging connects WARC, CDXJ, page metadata and hashes. warc.rs tracks record offsets; archive.rs has a reconstruction path for mismatched indexes. The original development log describes a delimiter bug and recovery of 329 captures from a 54.9MB external archive. These are historical records, not current test results. Matching hashes do not guarantee provenance or lawful collection.
### E03 · Distribution and visual language
The 4 original commits are ba8e329 initial implementation, cc2d9cd split into 2 packages per platform, 21b5016 README logo and c507ad7 expanded guide and log. The v0.1.0 tag points to the root commit; its release lists 6 assets including checksums. The original log attributes the separate JRE package to upload size limits. All 8 distinct monochrome hourglass PNGs were viewed; ICO and ICNS container bytes were inspected. GUI installation and release execution were not retested.
### E04 · Protection and verification boundaries
NOTICE identifies the Apache 2.0 license for Heritrix and the separate Temurin JRE license. Capture only authorized material and respect privacy and copyright. Local replay does not automatically guarantee safe isolation; existing CSP and outbound requests require further verification. This work implements a standalone documentation page without changing product runtime. Full checkout and Rust builds remain blocked by the environment.

## ja
### E01 · 収集と再生の分離
Wayglassは許可されたウェブ資料をローカルに保存し、再び開くためのツールである。初回コミットba8e329はRustのコアとCLI、Heritrix 3.19.0との連携、Tauri 2のデスクトップシェルを導入した。Cargo.tomlの標準ワークスペースにはコアとCLIだけを含め、GUIの依存関係を分離する。コアのWARCパーサーとWACZパッケージ化、CLIのエラーコードとGUIの進捗表示は異なる利用場面に対応する。
### E02 · 保存の正確性と復旧
WACZ 1.1.1のパッケージ化はWARC、CDXJ、ページのメタデータとハッシュを結び付ける。warc.rsはレコードのオフセットを追跡し、archive.rsには不一致のインデックスを再構築する経路がある。既存の開発記録は区切り文字の不具合と54.9MBの外部アーカイブから329件を復旧した事例を記す。これは当時の記録であり、今回の試験結果ではない。ハッシュの一致も来歴や収集の適法性を保証しない。
### E03 · 配布と視覚表現
元の4コミットはba8e329の初期実装、cc2d9cdのプラットフォーム別2パッケージ、21b5016のREADMEロゴ、c507ad7の詳細ガイドと開発記録の順である。v0.1.0タグは初回コミットを指し、リリースにはチェックサムを含む6件の資産がある。既存の記録ではアップロード容量制限をJRE分離の理由としている。白黒の砂時計PNG全8種類を実際に閲覧し、ICOとICNSのコンテナのバイトを確認した。GUIのインストールやリリースの実行は再試験していない。
### E04 · 保護と検証範囲
NOTICEはHeritrixのApache 2.0ライセンスとTemurin JREの別個のライセンスを示す。許可された資料のみを収集し、個人情報と著作権を尊重する。ローカル再生は安全な隔離を自動的に保証せず、既存のCSPと外部通信は追加検証を要する。今回は製品の実行時動作を変更せず独立した文書ページを実装した。完全なチェックアウトとRustビルドは依然として環境に阻まれている。
