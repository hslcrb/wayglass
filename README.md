# Wayglass

<p align="center"><img src="assets/logo/wayglass-256.png" width="96" alt="Wayglass"></p>

Minimal web archiver and Wayback replay, built on Heritrix 3.19.0 and a WARC/WACZ core written in Rust.

Capture a page, package it as a WACZ, and replay it locally like the Wayback Machine: HTML, CSS, JS, images and fonts all come from the archive.

```
wayglass archive https://example.com/ --out example.wacz
wayglass serve example.wacz --port 8080
```

- Release: https://github.com/hslcrb/wayglass/releases/tag/v0.1.0
- Development log: [docs/DEVLOG.md](docs/DEVLOG.md)
- Integrated history (KO / EN / JA): [evidence and review limits](docs/integrated-history/history.md)
- Korean README: [README_ko.md](README_ko.md)

## Status

Wayglass 0.1.0 ships a working CLI for Linux and Windows, a WACZ writer and reader, a local replay server, and the complete source of a Tauri v2 desktop app. The Linux CLI was tested locally. The Windows CLI was cross-built and inspected, but has not been run on Windows. The desktop app source is included but no desktop binary is part of this release, because the build machine has no GTK/WebKit development libraries and a 2 GB per process memory limit. Section "Desktop app" explains how to build it.

## Design

Four rules shaped the code.

1. **The archive is the source of truth.** Nothing about a capture is kept in a side database. A `.wacz` file opened on another machine, by another tool, contains everything needed to replay it.
2. **The CLI is for agents first.** Every command accepts `--json` and prints exactly one JSON object on stdout. Exit codes are stable and documented. Progress goes to stderr, so stdout can be piped.
3. **Few dependencies.** The core uses serde, serde_json, flate2, sha1, sha2 and zip. There is no async runtime, no HTTP framework and no web view in the CLI path.
4. **One interface, two skins.** The desktop app and the CLI call the same core crate. The UI is strictly monochrome: black, white, glass panels, no accent color.

## Architecture

```text
                     wayglass archive <url> --out site.wacz
                                    │
              ┌─────────────────────┴─────────────────────┐
              │  Heritrix 3.19.0 (Java 21)                │
              │  generated crawler-beans.cxml:            │
              │  seed, hop limit, document budget,        │
              │  contact url, job directory               │
              └─────────────────────┬─────────────────────┘
                                    │  *.warc.gz
                                    ▼
              ┌───────────────────────────────────────────┐
              │  wayglass-core (Rust)                     │
              │  WARC reader → CDXJ index → WACZ writer   │
              │  page list, digests, sorted index         │
              └─────────────────────┬─────────────────────┘
                                    │  site.wacz
              ┌─────────────────────┴─────────────────────┐
              │  read side                               │
              │  ├ replay server  /replay/{ts}/{url}      │
              │  ├ JSON API       /api/*                  │
              │  ├ CLI            inspect, timeline, ...  │
              │  └ Tauri shell    Archive and Replay tabs │
              └───────────────────────────────────────────┘
```

The capture side is a thin manager around Heritrix: it writes a job configuration, runs the Heritrix jar with the bundled or system Java runtime, follows the crawl log, finds the WARCs Heritrix produced, and hands them to the WACZ writer. The read side never needs Java.

## What it does

- **Capture** with Heritrix 3.19.0. Release packages bundle a jlink trimmed Java 21 runtime, or you can point Wayglass at your own Java 21.
- **Package** into WACZ 1.1.1:
  - `datapackage.json` with resources, hashes and sizes
  - `datapackage-digest.json` with the package digest
  - `archive/*.warc.gz`
  - `indexes/index.cdx.gz`, a sorted CDXJ index
  - `pages/pages.jsonl`, one page record per HTML capture
- **Replay** through a local server: `/replay/{timestamp}/{url}` returns the stored status and MIME type, rewrites HTML and CSS references to stay inside the archive, drops CSP and framing headers, and adds `X-Wayglass-*` metadata headers.
- **Inspect** every capture: status, MIME, HTTP headers, WARC offset, payload SHA-256 and record SHA-256.
- **Validate** an archive: package digests, resource hashes and sizes, index offsets, and every record readable.
- **Repair by reading**: if a WACZ index has bad offsets, which happens with some builders that write offsets against a different stream, Wayglass detects it and rebuilds the index from the WARC members themselves.
- **Timeline and fetch**: list captures in time order, filter by URL substring, and extract one captured resource without opening a browser.

### WACZ layout

```text
site.wacz
├── datapackage.json          profile, wacz version, resources, main page
├── datapackage-digest.json   sha256 of datapackage.json
├── archive/
│   └── data.warc.gz          WARC 1.1 records from Heritrix
├── indexes/
│   └── index.cdx.gz          CDXJ, sorted by SURT key and timestamp
└── pages/
    └── pages.jsonl           url, title, timestamp for each HTML page
```

WACZ members are unpacked to a temporary directory once per session. Record access after that is a file seek, so replay of a 50 MB archive does not unzip it per request.

## Install

### Release packages (Linux, Windows)

Each platform ships in two archives. The split exists because the release upload path refuses files above 64 MB; both archives extracted into the same folder make a complete install.

| File | Size | Contents |
| --- | ---: | --- |
| `wayglass-linux-x64.tar.gz` | 44,878,010 B | `wayglass`, `resources/heritrix` (Heritrix 3.19.0), docs, `install.sh` |
| `wayglass-jre21-linux-x64.tar.gz` | 44,696,829 B | `resources/jre`, a jlink trimmed Java 21 runtime (67 MB unpacked) |
| `wayglass-windows-x64.zip` | 44,924,473 B | `wayglass.exe`, `resources/heritrix`, docs |
| `wayglass-jre21-windows-x64.zip` | 41,139,739 B | `resources/jre` (56 MB unpacked) |
| `wayglass-0.1.0-source.tar.gz` | 178,113 B | source at the v0.1.0 tag |
| `SHA256SUMS` | 473 B | checksums of the files above |

```bash
mkdir wayglass && cd wayglass
tar -xzf ../wayglass-linux-x64.tar.gz
tar -xzf ../wayglass-jre21-linux-x64.tar.gz
./wayglass doctor
```

On Windows, expand both zips into one folder and run `wayglass.exe doctor`.

The separate JRE archive is optional when you already have Java 21. Toolchain lookup order:

1. `resources/heritrix` and `resources/jre` next to the binary
2. `WAYGLASS_HERITRIX_HOME` and `WAYGLASS_JAVA_HOME`
3. `heritrix` and `java` on `PATH`

`wayglass doctor` prints what it found and what it searched, so a missing runtime is a one line diagnosis rather than a stack trace.

### From source

```bash
cargo build --release -p wayglass-cli
./target/release/wayglass doctor
```

The CLI needs no system libraries beyond a C toolchain. The desktop app needs GTK and WebKit, listed below.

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

| Command | Purpose | Main options | Human output |
| --- | --- | --- | --- |
| `archive` | Crawl a site and write a WACZ | `--out`, `--depth` (default 1), `--max-urls` (default 200), `--work-dir` | path, size, sha256, page count |
| `inspect` | Summary of an archive | `--json` | format, size, captures, pages, time span |
| `timeline` | Captures in time order | `--url` substring, `--limit` | timestamp, status, MIME, URL |
| `fetch` | Write one captured resource | `--timestamp`, `--out` | bytes to stdout or file |
| `validate` | Check integrity | `--json` | per check `[ok]` or `[!!]` lines |
| `serve` | Run the replay server | `--port` (default 8080), `--host` (default 127.0.0.1) | URLs for the archive and pages |
| `doctor` | Report the toolchain | `--json` | java and heritrix paths, versions, searched locations |

Every command accepts `--json` and `-q`/`--quiet`. With `--json`, stdout carries a single JSON object and progress messages move to stderr. Exit codes:

| Code | Meaning |
| ---: | --- |
| 0 | ok |
| 1 | io error |
| 2 | usage error |
| 3 | not found |
| 4 | invalid archive |
| 5 | unsupported |
| 6 | toolchain missing |
| 7 | crawl failed |

Representative JSON shapes:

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

`archive --json` adds `build` (path, bytes, sha256, pages, resources, warc files), `documents`, `duration_secs`, `job_dir` and `finished_at`. `fetch --json` adds `status`, `mime`, `bytes`, `sha256`, `record_sha256` and either a text `body` or `body_base64`. `validate --json` returns `ok`, `entries`, `checks[]` and `issues[]`.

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

## Replay server

`GET /replay/{timestamp}/{url}`:

1. Look up the closest capture at or before `{timestamp}` in the CDX index.
2. Read the WARC record at its offset. WACZ members are unpacked to a plain temporary file once per session.
3. Serve the stored status, MIME type and body.
4. For HTML, rewrite `href`, `src`, `action`, `poster`, `srcset` and inline `url(...)` so every reference points back at `/replay/{timestamp}/{absolute url}`. `<base href>` is repointed at the replay.
5. For CSS, rewrite `url(...)` and `@import`.
6. Drop CSP and `X-Frame-Options` so the page can render inside the app, and add `X-Wayglass-*` headers with the capture metadata.
7. Relative references resolve against the captured page URL, not the replay URL, so an archived page keeps its original link graph.

API endpoints:

| Endpoint | Returns |
| --- | --- |
| `/api/info` | archive summary |
| `/api/pages` | page list with titles |
| `/api/urls?q=&limit=` | captured URLs matching a substring |
| `/api/timeline?url=` | captures for one URL in time order |
| `/api/snapshots?url=` | snapshot timestamps for one URL |
| `/api/record?url=&ts=` | status, headers, MIME, SHA-256 of one record |

Limits worth knowing: JavaScript generated requests still leave the frame for the live web, and pages that rely on a service worker will not behave exactly as they did live. The HTML and CSS that the archive holds always come from the archive.

## Desktop app

`src-tauri` is a Tauri v2 shell with two tabs:

- **Archive**: pick a folder, type a URL, choose hops and page budget, watch Heritrix progress and its log, then open the result in the folder or straight in the replay tab.
- **Replay**: open a `.wacz` or `.warc`, search captured URLs, pick a snapshot from the timeline, view the page in an embedded frame, inspect headers and digests.

The UI is monochrome black and white only, glass panels, `Noto Sans KR` with `JetBrains Mono` for URLs, hashes and logs. `ui/` holds `index.html`, `style.css` and `app.js`; the Rust side exposes commands for picking files, running the crawler and starting the replay server.

Build it on a machine with the platform toolchain:

- Linux: `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libsoup-3.0-dev`, `build-essential`
- Windows: MSVC build tools plus WebView2 (present on Windows 10 and 11)
- Bundle the tools first: `scripts/stage_resources.sh <heritrix home> <jre home>` copies them into `resources/` so the packaged app finds them.

```bash
cargo build --release --manifest-path src-tauri/Cargo.toml
```

`src-tauri` is excluded from the workspace, so the CLI build never pulls GTK or WebKit. `ci/release.yml` contains a ready workflow for building both CLI and GUI on GitHub runners; it is kept outside `.github/workflows` because the repository token cannot create workflow files. Move it back once Actions is available.

## Building the release packages

```bash
scripts/stage_resources.sh /path/to/heritrix-3.19.0 /path/to/jre21
scripts/package_release.sh
```

`package_release.sh` builds release binaries, creates the two archives per platform, copies the source tarball, and writes `SHA256SUMS`. The Linux JRE is produced with `jlink` from Temurin 21. The Windows JRE is produced by cross jlinking with the Windows jmods, because the build host is Linux.

Toolchain used for 0.1.0, for reproducibility:

- rustc 1.100.0, cargo 1.100.0
- Linux linker: zig 0.17.1 through a `cc` wrapper in `tools/bin`
- Windows cross linker: LLVM-mingw 20261117, with empty `libgcc.a` stubs and `libunwind.a` standing in for `libgcc_eh.a`
- Java: Eclipse Temurin JDK 21 for the JRE and for running Heritrix during tests

No GitHub Actions run produced the 0.1.0 binaries. They were built locally and uploaded to the release.

## Verification

| Check | Result |
| --- | --- |
| `cargo test --workspace` | 12 tests, 12 passed |
| Heritrix with trimmed JRE | `--help` works, real crawl of `https://example.com/` completes |
| Package extracted as shipped | both archives into one folder, `doctor` finds JRE and Heritrix, `archive` writes a WACZ, `validate` passes |
| Real third party WACZ | 54.9 MB `ai-league-learn-2026-11-22.wacz`, 329 captures indexed, HTML/CSS/PNG served with correct MIME, links rewritten, `/api/record` returns headers and SHA-256 |
| Broken index recovery | py-wacz 0.6.0 archive with offsets pointing inside `warcinfo`, detected and rebuilt, `index_rebuilt=true` |
| Windows binary | PE32+ console executable importing `msvcrt`, `kernel32`, `ntdll`, `ws2_32`, `bcryptprimitives`; cross built, not executed on Windows |
| Release assets | 5 archives plus `SHA256SUMS` uploaded, downloaded again, `sha256sum -c` all ok |

Checksums of the 0.1.0 assets are in `SHA256SUMS` on the release page.

## Repository layout

```text
crates/wayglass-core   WARC reader/writer, CDXJ, WACZ packaging, replay server, Heritrix manager
crates/wayglass-cli    the `wayglass` binary
src-tauri              Tauri v2 desktop app (ui/ holds the frontend)
assets/profile-crawler-beans.cxml   Heritrix job template (Apache 2.0, see NOTICE)
scripts                icon generation, resource staging, release packaging
ci/release.yml         GitHub Actions workflow, parked outside .github/workflows
docs/DEVLOG.md         how 0.1.0 was built, including the failures
```

Core modules:

| File | Role | Lines |
| --- | --- | ---: |
| `warc.rs` | WARC record reader and writer, gzip probe, offsets, separators | 419 |
| `cdxj.rs` | CDXJ line parsing and sorting | 155 |
| `wacz.rs` | datapackage, digest, index and pages writing, validation | 395 |
| `archive.rs` | opening WACZ/WARC, sampling index offsets, rebuilding the index | 696 |
| `replay.rs` | HTTP server, replay routing, HTML and CSS rewriting | 787 |
| `heritrix.rs` | toolchain discovery, cxml generation, crawl process and progress | 612 |
| `url.rs` | URL normalization, SURT keys, relative resolution | 279 |

## Known limits

- **GUI binaries**: source only in 0.1.0. Linux needs GTK/WebKit development packages; the Windows cross build hit a 2 GB per process data limit while compiling the `windows` crate.
- **Windows CLI**: cross built and inspected, not executed on a Windows machine.
- **JavaScript at replay time**: dynamic requests are not captured by the replay layer. Use a browser based recorder for JS heavy sites if that matters.
- **Service workers**: pages that depend on them do not replay exactly.
- **WACZ signing**: datapackage digests are written, but there is no cryptographic signature (no authsign block).
- **Heritrix scope**: the generated profile sets hops, document budget and a contact URL. It does not expose every Heritrix policy knob.

## License

MIT for the code in this repository. Heritrix is Apache 2.0 and the bundled Java runtime is GPLv2 with the Classpath Exception; see `NOTICE`.

Built by [hslcrb](https://github.com/hslcrb).
