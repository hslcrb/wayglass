# Wayglass

<p align="center"><img src="assets/logo/wayglass-256.png" width="96" alt="Wayglass"></p>

Minimal web archiver and Wayback replay, built on Heritrix 3.19.0 and a WARC/WACZ core written in Rust.
Capture a page, package it as a WACZ, and replay it locally like the Wayback Machine: HTML, CSS, JS, images and fonts all come from the archive.

```
wayglass archive https://example.com/ --out example.wacz
wayglass serve example.wacz --port 8080
```

## What it does

- **Capture** with Heritrix 3.19.0 (bundled JRE in the release packages, or your own Java 21 runtime).
- **Package** into WACZ 1.1.1: `datapackage.json`, `datapackage-digest.json`, `archive/*.warc.gz`, `indexes/index.cdx.gz`, `pages/pages.jsonl`.
- **Replay** through a local server: `/replay/{timestamp}/{url}` with HTML and CSS links rewritten to stay inside the archive, MIME types preserved, CSP and framing headers stripped so archived pages render.
- **Inspect** every capture: status, MIME, HTTP headers, WARC offset, payload SHA-256 and record SHA-256.
- **Validate** an archive: package digests, resource hashes and sizes, index offsets, every record readable.
- **Repair by reading**: if a WACZ index has bad offsets (some builders write them against a different stream), Wayglass detects it and rebuilds the index from the WARC members themselves.

## Install

### Release packages (Linux, Windows)

Each platform ships in two archives; extract both into the same folder:

- `wayglass-linux-x64.tar.gz`: `wayglass`, `resources/heritrix` (Heritrix 3.19.0), docs, `install.sh`.
- `wayglass-jre21-linux-x64.tar.gz`: `resources/jre`, a jlink trimmed Java 21 runtime.
- `wayglass-windows-x64.zip`: `wayglass.exe`, `resources/heritrix`, docs.
- `wayglass-jre21-windows-x64.zip`: `resources/jre`.

```bash
mkdir wayglass && cd wayglass
tar -xzf ../wayglass-linux-x64.tar.gz
tar -xzf ../wayglass-jre21-linux-x64.tar.gz
./wayglass doctor
```

The separate JRE archive is optional when you already have Java 21. The binary looks for `resources/heritrix` and `resources/jre` next to itself, then for `WAYGLASS_HERITRIX_HOME` and `WAYGLASS_JAVA_HOME`, then for a `java` on `PATH`.

### From source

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

Every command accepts `--json` and prints a single JSON object on stdout, so an agent can drive it without parsing text. Exit codes: `0` ok, `1` io, `2` usage, `3` not found, `4` invalid archive, `5` unsupported, `6` toolchain missing, `7` crawl failed.

Examples:

```bash
# capture up to 300 pages, two link hops out, into a folder
wayglass archive https://docs.example.org/ --out ~/captures/docs.wacz --depth 2 --max-urls 300

# what is inside?
wayglass inspect ~/captures/docs.wacz --json | jq '.snapshots, .pages'

# which captures mention "pricing"?
wayglass timeline ~/captures/docs.wacz --url pricing --json

# pull one captured stylesheet out for diffing
wayglass fetch ~/captures/docs.wacz https://docs.example.org/app.css --out /tmp/old.css

# check integrity, then browse
wayglass validate ~/captures/docs.wacz
wayglass serve ~/captures/docs.wacz --port 8080
```

## Desktop app

`src-tauri` is a Tauri v2 shell with two tabs:

- **Archive**: pick a folder, type a URL, choose hops and page budget, watch Heritrix progress and its log, then open the result in the folder or straight in the replay tab.
- **Replay**: open a `.wacz` or `.warc`, search captured URLs, pick a snapshot from the timeline, view the page in an embedded frame, inspect headers and digests.

The UI is monochrome black and white only, glass panels, `Noto Sans KR` with `JetBrains Mono` for urls, hashes and logs.

Build it on a machine with the platform toolchain:

- Linux: `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libsoup-3.0-dev`, `build-essential` (`cargo build --release --manifest-path src-tauri/Cargo.toml`).
- Windows: MSVC build tools plus WebView2 (present on Windows 10 and 11), `cargo build --release --manifest-path src-tauri/Cargo.toml`.
- Bundle the tools first: `scripts/stage_resources.sh <heritrix home> <jre home>` copies them into `resources/` so the packaged app finds them.

## How replay works

`GET /replay/{timestamp}/{url}`:

1. Look up the closest capture at or before `{timestamp}` in the CDX index.
2. Read the WARC record at its offset (WACZ members are unpacked to a plain temp file once per session).
3. Serve the stored status, MIME type and body.
4. For HTML, rewrite `href`, `src`, `action`, `poster`, `srcset` and inline `url(...)` so every reference points back at `/replay/{timestamp}/{absolute url}`; `<base href>` is repointed at the replay.
5. For CSS, rewrite `url(...)` and `@import`.
6. Drop CSP and `X-Frame-Options` so the page can render inside the app, and add `X-Wayglass-*` headers with the capture metadata.

API endpoints: `/api/info`, `/api/pages`, `/api/urls?q=&limit=`, `/api/timeline?url=`, `/api/snapshots?url=`, `/api/record?url=&ts=`.

Limits worth knowing: JavaScript generated requests still leave the frame for the live web, and pages that rely on a service worker will not behave exactly as they did live. The HTML and CSS that the archive holds always come from the archive.

## Repository layout

```
crates/wayglass-core   WARC reader/writer, CDXJ, WACZ packaging, replay server, Heritrix manager
crates/wayglass-cli    the `wayglass` binary
src-tauri              Tauri v2 desktop app (ui/ holds the frontend)
assets/profile-crawler-beans.cxml   Heritrix job template (Apache 2.0, see NOTICE)
scripts                icon generation, resource staging, release packaging
```

## License

MIT for the code in this repository. Heritrix is Apache 2.0 and the bundled Java runtime is GPLv2 with the Classpath Exception; see `NOTICE`.

Built by [hslcrb](https://github.com/hslcrb).
