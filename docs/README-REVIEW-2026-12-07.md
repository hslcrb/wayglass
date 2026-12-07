# README review · 2026-12-07

Base commit: `ffd41a1e6ae43430de3b53dd5ed6d4baf94b7d84`.

## Corrections

The Status paragraph suggested that both CLI platforms had been tested on the original build machine, while the README's verification table and Known limits explicitly say the Windows binary was cross-built and never run on Windows. The opening now preserves that distinction. No additional runtime or platform verification is claimed.

The existing development-log link remains; a separate link now exposes the Korean, English and Japanese integrated history and its evidence/review limits.

## Inspection and verification

Read the whole README, integrated history and workspace manifest. Confirmed that Cargo includes the core/CLI and excludes the Tauri shell. Checked the new history destination and existing Markdown/image destinations against the base Git tree. No applicable AGENTS/CONTRIBUTING file was present in that tree.

This is a documentation-only inspection. Rust builds, release downloads, Heritrix crawls, replay behavior, desktop builds and Windows execution were not rerun. No release, workflow or product source was changed.

## Linked Korean edition

After integration of the English correction at `4c5173252cd22a2c50ec386251be79504aed1397`, read the linked Korean README in full. Its opening repeated the same claim that the CLI binaries had been executed, while its verification table and limits stated that Windows execution had not occurred. Applied the same Linux/Windows distinction and integrated-history entry point in Korean. The task branch was fast-forwarded to the inspected integration commit before this follow-up. No additional platform execution or release validation is claimed.
