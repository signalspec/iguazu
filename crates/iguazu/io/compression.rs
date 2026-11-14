use std::{borrow::Cow, pin::Pin};
use futures_lite::io::BufReader;
use thiserror::Error;

use crate::{cow_strs, send::SendAsyncBufRead};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compression {
    Gzip,
    Zstd,
}

impl Compression {
    pub(crate) fn from_file_extension(filename: &str) -> (&str, Option<Compression>) {
        if let Some(rest) = filename.strip_suffix(".gz") {
            (rest, Some(Compression::Gzip))
        } else if let Some(rest) = filename.strip_suffix(".zstd") {
            (rest, Some(Compression::Zstd))
        } else if let Some(rest) = filename.strip_suffix(".zst") {
            (rest, Some(Compression::Zstd))
        } else {
            (filename, None)
        }
    }

    pub(crate) fn suggestions<'a>() -> Cow<'a, [Cow<'a, str>]> {
        cow_strs!["gzip", "zstd"]
    }

    pub(crate) fn decompress(&self, compressed_bytes: Pin<Box<dyn SendAsyncBufRead>>) -> Result<Pin<Box<dyn SendAsyncBufRead>>, NotEnabledError> {
        match self {
            #[cfg(feature = "gzip")]
            Compression::Gzip => Ok(Box::pin(BufReader::new(async_compression::futures::bufread::GzipDecoder::new(compressed_bytes)))),
            #[cfg(feature = "zstd")]
            Compression::Zstd => Ok(Box::pin(BufReader::new(async_compression::futures::bufread::ZstdDecoder::new(compressed_bytes)))),
            #[allow(unreachable_patterns)]
            _ => Err(NotEnabledError(*self)),
        }
    }
}

impl std::str::FromStr for Compression {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "gzip" => Ok(Compression::Gzip),
            "zstd" => Ok(Compression::Zstd),
            _ => Err(()),
        }
    }
}

impl std::fmt::Display for Compression {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Compression::Gzip => write!(f, "gzip"),
            Compression::Zstd => write!(f, "zstd"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0} compression is not enabled at compile time")]
pub struct NotEnabledError(pub Compression);

macro_rules! compressed_extensions {
    [$($ext:literal),*] => {
        [$($ext, concat!($ext, ".gz"), concat!($ext, ".zstd"), concat!($ext, ".zst")),*]
    };
}
pub(crate) use compressed_extensions;
