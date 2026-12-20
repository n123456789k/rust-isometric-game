//! Packs a directory of our own content into a `.hab` bundle.
//!
//! The client loads `.hab` archives and nothing else, so art authored outside the
//! project — sprite sheets, fonts, skins — has to be packed into that container
//! before it can be served. This is the packing step of the content pipeline.
//!
//! ```text
//! cargo run -p assets --example habpack -- <input-dir> <output.hab> [name]
//! ```
//!
//! Every file under the input directory is packed under its relative path, and
//! what was written is read back and compared before this reports success.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use assets::hab::{self, HabArchive};
use bytes::Bytes;

fn mime_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "json" => "application/json",
        "xml" => "application/xml",
        "css" => "text/css",
        "html" => "text/html",
        "txt" | "dat" => "text/plain",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, String, Vec<u8>)>) -> std::io::Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)?.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect(root, &path, out)?;
            continue;
        }
        let name = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        out.push((name, mime_for(&path).to_string(), fs::read(&path)?));
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(input), Some(output)) = (args.first(), args.get(1)) else {
        eprintln!("usage: habpack <input-dir> <output.hab> [name]");
        return ExitCode::from(2);
    };
    let root = Path::new(input);
    let name = args.get(2).cloned().unwrap_or_else(|| {
        root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "content".into())
    });

    let mut files = Vec::new();
    if let Err(e) = collect(root, root, &mut files) {
        eprintln!("reading {input}: {e}");
        return ExitCode::FAILURE;
    }
    if files.is_empty() {
        eprintln!("{input} has no files to pack");
        return ExitCode::FAILURE;
    }

    let borrowed: Vec<(&str, &str, &[u8])> =
        files.iter().map(|(name, mime, data)| (name.as_str(), mime.as_str(), data.as_slice())).collect();
    let packed = hab::pack(&name, &borrowed);
    if let Err(e) = fs::write(output, &packed) {
        eprintln!("writing {output}: {e}");
        return ExitCode::FAILURE;
    }

    // Read it back through the same parser the client uses: a bundle that packs
    // but does not load is worse than no bundle at all.
    let archive = match HabArchive::parse(Bytes::from(packed)) {
        Ok(archive) => archive,
        Err(e) => {
            eprintln!("what was written does not parse: {e}");
            return ExitCode::FAILURE;
        }
    };
    for (name, _, data) in &files {
        match archive.entry(name).map(|entry| archive.read(entry)) {
            Some(Ok(read)) if read.as_ref() == data.as_slice() => {}
            Some(Ok(_)) => {
                eprintln!("{name} read back with different bytes");
                return ExitCode::FAILURE;
            }
            Some(Err(e)) => {
                eprintln!("{name} did not read back: {e}");
                return ExitCode::FAILURE;
            }
            None => {
                eprintln!("{name} is missing from the index");
                return ExitCode::FAILURE;
            }
        }
    }

    let bytes = fs::metadata(output).map(|m| m.len()).unwrap_or(0);
    println!("packed {} files into {output} ({bytes} bytes, archive \"{}\")", files.len(), archive.name);
    ExitCode::SUCCESS
}
