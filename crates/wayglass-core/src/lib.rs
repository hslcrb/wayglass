//! Wayglass core: WARC/WACZ archiving, a local Wayback style replay server and
//! a Heritrix 3 crawl manager, usable from the CLI and the desktop app.

pub mod archive;
pub mod cdxj;
pub mod error;
pub mod heritrix;
pub mod replay;
pub mod url;
pub mod util;
pub mod wacz;
pub mod warc;

pub use archive::{Archive, ArchiveInfo, ArchiveKind, PageEntry, ValidationReport};
pub use error::{Error, Result};
pub use heritrix::{CrawlOptions, CrawlProgress, CrawlResult, DoctorReport, Toolchain};
pub use replay::ReplayServer;
pub use wacz::{BuildReport, WaczBuilder};
pub use warc::{HttpMessage, WarcReader, WarcRecord};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const TAGLINE: &str = "Minimal web archiver and Wayback replay";
