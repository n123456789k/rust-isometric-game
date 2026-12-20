use std::io::Read;

use bytes::Bytes;
use flate2::read::ZlibDecoder;
use serde::Deserialize;

const MAGIC: &[u8; 4] = b"HAB\0";
const MAX_INDEX: usize = 64 << 20;

#[derive(Debug, thiserror::Error)]
pub enum HabError {
    #[error("not a hab archive")]
    Magic,
    #[error("hab archive is truncated or has trailing bytes")]
    Size,
    #[error("hab index: {0}")]
    Index(#[from] serde_json::Error),
    #[error("inflate: {0}")]
    Inflate(#[from] std::io::Error),
    #[error("entry {0} has the wrong length")]
    Length(String),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub mime_type: String,
    pub offset: usize,
    pub stored_length: usize,
    pub original_length: usize,
    #[serde(default)]
    pub compression: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Alias {
    pub name: String,
    #[serde(rename = "ref")]
    pub target: String,
    #[serde(default)]
    pub params: serde_json::Map<String, serde_json::Value>,
}

impl Alias {
    pub fn is_rename(&self) -> bool {
        self.params.is_empty()
    }
}

#[derive(Debug, Deserialize)]
struct Index {
    #[serde(default)]
    name: String,
    entries: Vec<Entry>,
    #[serde(default)]
    aliases: Vec<Alias>,
}

pub struct HabArchive {
    pub name: String,
    pub entries: Vec<Entry>,
    pub aliases: Vec<Alias>,
    payload: Bytes,
}

fn inflate(data: &[u8], expected: usize) -> Result<Vec<u8>, std::io::Error> {
    let mut out = Vec::with_capacity(expected);
    ZlibDecoder::new(data).read_to_end(&mut out)?;
    Ok(out)
}

impl HabArchive {
    pub fn parse(bytes: Bytes) -> Result<Self, HabError> {
        if bytes.len() < 20 || &bytes[..4] != MAGIC {
            return Err(HabError::Magic);
        }
        let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        let (packed, index_len, payload_len) = (u32_at(8), u32_at(12), u32_at(16));
        if index_len > MAX_INDEX || 20 + packed + payload_len != bytes.len() {
            return Err(HabError::Size);
        }
        let index: Index = serde_json::from_slice(&inflate(&bytes[20..20 + packed], index_len)?)?;
        let payload = bytes.slice(20 + packed..);
        if index.entries.iter().any(|e| e.offset + e.stored_length > payload.len()) {
            return Err(HabError::Size);
        }
        Ok(Self { name: index.name, entries: index.entries, aliases: index.aliases, payload })
    }

    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.name == name)
    }

    pub fn first_of(&self, mime: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.mime_type == mime)
    }

    pub fn read(&self, entry: &Entry) -> Result<Bytes, HabError> {
        let stored = self.payload.slice(entry.offset..entry.offset + entry.stored_length);
        if entry.compression.as_deref() != Some("deflate") {
            return Ok(stored);
        }
        let data = inflate(&stored, entry.original_length)?;
        if data.len() != entry.original_length {
            return Err(HabError::Length(entry.name.clone()));
        }
        Ok(Bytes::from(data))
    }
}

/// Packs named files into the `.hab` container the client loads.
///
/// This is the other half of [`HabArchive::parse`]: content assembled outside the
/// client — our own sprite libraries, font bundles and skins — is written into
/// this format so the loader can read it exactly as it reads a shipped archive.
/// Every entry is deflated; the index is deflated separately and precedes the
/// payload.
pub fn pack(name: &str, files: &[(&str, &str, &[u8])]) -> Vec<u8> {
    pack_aliased(name, files, &[])
}

/// As [`pack`], with aliases naming regions of other entries.
pub fn pack_aliased(name: &str, files: &[(&str, &str, &[u8])], aliases: &[(&str, &str, Option<&str>)]) -> Vec<u8> {
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use std::io::Write;

    let deflate = |data: &[u8]| {
        let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    };
    let mut payload = Vec::new();
    let mut entries = Vec::new();
    for (entry, mime, data) in files {
        let packed = deflate(data);
        entries.push(serde_json::json!({"name": entry, "mimeType": mime, "offset": payload.len(),
            "storedLength": packed.len(), "originalLength": data.len(), "compression": "deflate"}));
        payload.extend(packed);
    }
    let index = serde_json::to_vec(&serde_json::json!({"format": "hab", "version": 1, "name": name, "entries": entries,
        "aliases": aliases.iter().map(|(n, r, region)| match region {
            Some(region) => serde_json::json!({"name": n, "ref": r, "params": {"region": region}}),
            None => serde_json::json!({"name": n, "ref": r, "params": {}}),
        }).collect::<Vec<_>>()})).unwrap();
    let packed = deflate(&index);
    let mut out = b"HAB\0".to_vec();
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend((packed.len() as u32).to_le_bytes());
    out.extend((index.len() as u32).to_le_bytes());
    out.extend((payload.len() as u32).to_le_bytes());
    out.extend(packed);
    out.extend(payload);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let bytes = pack("lib", &[("lib.json", "application/json", b"{\"a\":1}"), ("lib.png", "image/png", &[1, 2, 3])]);
        let hab = HabArchive::parse(Bytes::from(bytes.clone())).unwrap();
        assert_eq!(hab.name, "lib");
        assert_eq!(&hab.read(hab.entry("lib.png").unwrap()).unwrap()[..], &[1, 2, 3]);
        assert_eq!(&hab.read(hab.first_of("application/json").unwrap()).unwrap()[..], b"{\"a\":1}");
        assert!(HabArchive::parse(Bytes::from(bytes[..bytes.len() - 1].to_vec())).is_err());
    }

    #[test]
    fn aliases_name_their_target() {
        let aliases = [("button_png", "skin_png", None), ("corner", "skin_png", Some("0,0,3,3"))];
        let bytes = pack_aliased("lib", &[("skin_png", "image/png", &[1])], &aliases);
        let hab = HabArchive::parse(Bytes::from(bytes)).unwrap();
        assert_eq!((hab.aliases[0].name.as_str(), hab.aliases[0].target.as_str()), ("button_png", "skin_png"));
        assert_eq!((hab.aliases[0].is_rename(), hab.aliases[1].is_rename()), (true, false));
    }
}
