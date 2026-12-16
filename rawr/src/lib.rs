//! RAWR: a clean-room RAR5 archive writer.
//!
//! Stage 1 supports store-mode (uncompressed) archives with files and
//! directories. See `DESIGN/CLEANROOM.md` for the provenance of every part.
//!
//! ```
//! use rawr::{Writer, Entry};
//! let mut buf = Vec::new();
//! let mut w = Writer::new(&mut buf).unwrap();
//! w.add_dir("docs", &Entry::default()).unwrap();
//! w.add_file("docs/hello.txt", b"hello", &Entry::default()).unwrap();
//! w.finish().unwrap();
//! assert!(buf.starts_with(&rawr::SIGNATURE));
//! ```

pub mod compress;
pub mod crc32;
pub mod crypto;
pub mod filters;
pub mod progress;
pub mod vint;
mod writer;

pub use filters::Filter;
pub use progress::{Progress, Stage};
pub use writer::{Entry, Error, Method, Options, Writer, SIGNATURE};
