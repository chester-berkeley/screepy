use std::path::Path;

use anyhow::Result;
use wl_clipboard_rs::copy::{MimeType, Options, Source};

use crate::files::file_uri;

fn put(bytes: Vec<u8>, mime: &str, sensitive: bool) -> Result<()> {
    let mut opts = Options::new();
    opts.sensitive(sensitive);
    opts.copy(
        Source::Bytes(bytes.into_boxed_slice()),
        MimeType::Specific(mime.to_owned()),
    )?;
    Ok(())
}

pub fn copy_png(bytes: Vec<u8>) -> Result<()> {
    put(bytes, "image/png", false)
}

pub fn copy_text(text: &str) -> Result<()> {
    let opts = Options::new();
    opts.copy(Source::Bytes(text.as_bytes().into()), MimeType::Text)?;
    Ok(())
}

pub fn copy_secret(text: &str) -> Result<()> {
    let mut opts = Options::new();
    opts.sensitive(true);
    opts.copy(Source::Bytes(text.as_bytes().into()), MimeType::Text)?;
    Ok(())
}

pub fn copy_file(path: &Path) -> Result<()> {
    put(file_uri(path).into_bytes(), "text/uri-list", false)
}

pub fn snapshot(_ours_mime: &str, _ours: &[u8]) {}

pub fn restore() {}
