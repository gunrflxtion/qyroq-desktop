//! File descriptors belong to one run. Never reopen a model-supplied path.
use crate::Result;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    os::unix::fs::FileExt,
    sync::Arc,
};
use zip::ZipArchive;

pub const LIMIT: u64 = 1024 * 1024 * 1024;
const PAGE: u64 = 4096;
#[derive(Debug, Clone)]
pub struct Document {
    file: Arc<File>,
    len: u64,
    modified: std::time::SystemTime,
    pub zip: bool,
}
struct Reader<'a> {
    source: &'a Document,
    pos: u64,
}
impl Read for Reader<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let len = b
            .len()
            .min(self.source.len.saturating_sub(self.pos) as usize);
        let n = self.source.file.read_at(&mut b[..len], self.pos)?;
        self.pos += n as u64;
        Ok(n)
    }
}
impl Seek for Reader<'_> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.pos = match from {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
            SeekFrom::End(d) => self.source.len.checked_add_signed(d),
        }
        .filter(|p| *p <= self.source.len)
        .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}
impl Document {
    pub fn new(file: File, zip: bool) -> Result<Self> {
        let m = file.metadata()?;
        if !m.is_file() || m.len() > LIMIT {
            return Err("Maximum document size is 1 GiB".into());
        }
        Ok(Self {
            file: Arc::new(file),
            len: m.len(),
            modified: m.modified()?,
            zip,
        })
    }
    fn reader(&self) -> Result<Reader<'_>> {
        let m = self.file.metadata()?;
        if m.len() != self.len || m.modified()? != self.modified {
            return Err("Attachment changed. Attach it again.".into());
        }
        Ok(Reader {
            source: self,
            pos: 0,
        })
    }
    pub fn byte_len(&self) -> u64 {
        self.len
    }
    pub fn skills(&self) -> Result<BTreeMap<String, String>> {
        if !self.zip {
            return Err("Attach a ZIP of skills.".into());
        }
        skills(self.reader()?)
    }
    pub fn page(&self, args: &Value) -> Result<String> {
        let offset = match args.get("offset") {
            None => 0,
            Some(v) => v.as_u64().ok_or("Invalid offset")?,
        };
        let mut reader = self.reader()?;
        if !self.zip {
            reader.seek(SeekFrom::Start(offset))?;
            return read_or_find(reader, offset, self.len, args);
        }
        let mut archive = bounded_zip(reader)?;
        if let Some(entry) = args.get("entry") {
            let mut f = archive.by_name(entry.as_str().ok_or("Invalid entry")?)?;
            let size = f.size();
            if !f.is_file()
                || f.enclosed_name().is_none()
                || f.encrypted()
                || size > LIMIT
                || offset > size
            {
                return Err("Unsupported ZIP entry or offset".into());
            }
            if io::copy(&mut f.by_ref().take(offset), &mut io::sink())? != offset {
                return Err("Short ZIP entry".into());
            }
            return read_or_find(f, offset, size, args);
        }
        // Scan within the archive. Never materialize entry paths in the workspace.
        {
            let query = args.get("query").and_then(Value::as_str);
            let mut expanded = 0u64;
            let mut index = Vec::new();
            let mut budget = 5600usize;
            let mut matched = 0;
            let mut next = None;
            for i in 0..archive.len() {
                let mut f = archive.by_index(i)?;
                if f.is_dir() {
                    continue;
                }
                if !f.is_file()
                    || f.enclosed_name().is_none()
                    || f.encrypted()
                    || f.name()?.len() > 1024
                {
                    return Err("Unsupported ZIP member".into());
                }
                let size = f.size();
                expanded = expanded
                    .checked_add(size)
                    .filter(|n| *n <= LIMIT)
                    .ok_or("ZIP exceeds 1 GiB expanded")?;
                if (i as u64) < offset {
                    continue;
                }
                let mut item = json!({"entry":f.name()?,"bytes":size});
                if query.is_some() {
                    let hits: Value =
                        serde_json::from_str(&read_or_find(f.by_ref().take(size), 0, size, args)?)?;
                    if hits["match_offsets"].as_array().is_none_or(Vec::is_empty) {
                        continue;
                    }
                    item["matches"] = hits["match_offsets"].clone();
                } else if budget > 0 {
                    let mut sample = Vec::new();
                    f.by_ref().take(384).read_to_end(&mut sample)?;
                    if !sample.contains(&0) {
                        item["preview"] =
                            Value::String(String::from_utf8_lossy(&sample).into_owned());
                    }
                }
                matched += 1;
                let cost = item.to_string().len() + 1;
                if cost <= budget && next.is_none() {
                    budget -= cost;
                    index.push(item);
                } else {
                    next.get_or_insert(i);
                }
            }
            Ok(json!({
                "entries":index,
                "expanded_bytes":expanded,
                "members":archive.len(),
                "matched":matched,
                "omitted":matched-index.len(),
                "next_offset":next
            })
            .to_string())
        }
    }
}

fn read_or_find(mut input: impl Read, offset: u64, len: u64, args: &Value) -> Result<String> {
    let Some(query) = args.get("query") else {
        return text_page(input, offset, len);
    };
    let needle = query
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 512)
        .ok_or("Query must be 1–512 bytes")?
        .as_bytes();
    let finder = memchr::memmem::Finder::new(needle);
    let mut buffer = vec![0; 65536 + needle.len()];
    let mut position = offset;
    let mut carry = 0;
    let mut hits = vec![];
    while position < len {
        let n = input.read(&mut buffer[carry..])?;
        if n == 0 {
            return Err("Short document".into());
        }
        let end = n + carry;
        for i in finder.find_iter(&buffer[..end]) {
            let found = position - carry as u64 + i as u64;
            hits.push(found);
            if hits.len() == 64 {
                return Ok(
                    json!({"match_offsets":hits,"next_offset":found+needle.len() as u64})
                        .to_string(),
                );
            }
        }
        carry = (needle.len() - 1).min(end);
        buffer.copy_within(end - carry..end, 0);
        position += n as u64;
    }
    Ok(json!({"match_offsets":hits,"next_offset":null}).to_string())
}

fn text_page(input: impl Read, offset: u64, len: u64) -> Result<String> {
    let mut bytes = vec![];
    input.take(PAGE).read_to_end(&mut bytes)?;
    if bytes.is_empty() && offset < len {
        return Err("Unexpected end of document".into());
    }
    let text = match std::str::from_utf8(&bytes) {
        Ok(s) => s,
        Err(e) if e.error_len().is_none() && offset + (bytes.len() as u64) < len => {
            std::str::from_utf8(&bytes[..e.valid_up_to()])?
        }
        _ => return Err("Expected UTF-8 text at this byte offset.".into()),
    };
    if text.contains('\0') {
        return Err("Binary document".into());
    }
    let next = offset + text.len() as u64;
    Ok(format!(
        "bytes={len} next_offset={}\n{text}",
        if next < len {
            next.to_string()
        } else {
            "end".into()
        }
    ))
}

// Bound central directory allocation before the ZIP parser sees untrusted input.
fn bounded_zip<R: Read + Seek>(mut r: R) -> Result<ZipArchive<R>> {
    let end = r.seek(SeekFrom::End(0))?;
    let start = end.saturating_sub(65557);
    r.seek(SeekFrom::Start(start))?;
    let mut tail = vec![];
    r.by_ref().take(65557).read_to_end(&mut tail)?;
    let i = tail
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .ok_or("Missing ZIP directory")?;
    let e = tail.get(i..i + 22).ok_or("Incomplete ZIP")?;
    let count = u16::from_le_bytes([e[10], e[11]]);
    let bytes = u32::from_le_bytes(e[12..16].try_into()?);
    if count > 10000
        || bytes > 8 * 1024 * 1024
        || e[4..8] != [0; 4]
        || tail.get(i.saturating_sub(20)..i.saturating_sub(16)) == Some(b"PK\x06\x07")
    {
        return Err("ZIP directory too large or unsupported".into());
    }
    r.rewind()?;
    let archive = ZipArchive::new(r)?;
    if archive.len() > 10000 {
        return Err("Too many ZIP entries".into());
    }
    Ok(archive)
}
pub fn skills<R: Read + Seek>(r: R) -> Result<BTreeMap<String, String>> {
    let mut z = bounded_zip(r)?;
    let mut result = BTreeMap::new();
    let mut bytes = 0;
    for i in 0..z.len() {
        let mut f = z.by_index(i)?;
        let name = f.name()?;
        if name.rsplit('/').next() != Some("SKILL.md") {
            continue;
        }
        let path = f.enclosed_name().ok_or("Invalid skill path")?;
        if !f.is_file() || f.encrypted() || name.split('/').any(|s| s == "..") {
            return Err("Invalid skill entry".into());
        }
        let mut text = String::new();
        let max = crate::skill_import::MAX_SKILL_BYTES;
        f.by_ref().take(max as u64 + 1).read_to_string(&mut text)?;
        bytes += text.len();
        if text.trim().is_empty()
            || text.len() > max
            || bytes > 4 * 1024 * 1024
            || result.len() >= 128
        {
            return Err("Skill bundle exceeds limits or contains an empty skill".into());
        }
        let name = crate::skill_import::name_from_path(&path).ok_or("Invalid skill name")?;
        if let Some(previous) = result.insert(name, text.clone())
            && previous != text
        {
            return Err("Conflicting skill names".into());
        }
    }
    if result.is_empty() {
        return Err(
            "No SKILL.md found. A public repository may contain only documentation.".into(),
        );
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    fn bundle(path: &str, text: &str) -> Cursor<Vec<u8>> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file(path, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(text.as_bytes()).unwrap();
        writer.finish().unwrap()
    }
    #[test]
    fn zip_index_and_search() {
        let path = std::env::temp_dir().join(format!("qyroq-zip-{}", std::process::id()));
        let mut file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        std::fs::remove_file(path).unwrap();
        file.write_all(bundle("nested/a.txt", &format!("{}needle", "a".repeat(9000))).get_ref())
            .unwrap();
        let doc = Document::new(file.try_clone().unwrap(), true).unwrap();
        assert!(doc.page(&json!({})).unwrap().contains("nested/a.txt"));
        assert!(
            doc.page(&json!({"query":"needle"}))
                .unwrap()
                .contains("9000")
        );
        file.set_len(LIMIT).unwrap();
        assert!(Document::new(file.try_clone().unwrap(), true).is_ok());
        file.set_len(LIMIT + 1).unwrap();
        assert!(Document::new(file, true).is_err());
    }
    #[test]
    fn import_only_safe_markdown() {
        assert!(skills(bundle("docs/README.md", "readme")).is_err());
        assert!(skills(bundle("../wrong/SKILL.md", "wrong")).is_err());
        assert_eq!(
            skills(bundle("repo/skills/test/SKILL.md", "hello")).unwrap()["test"],
            "hello"
        );
    }
    #[test]
    fn search_across_pages() {
        let mut content = vec![b'x'; 65534];
        content.extend_from_slice(b"needle");
        let result = read_or_find(
            content.as_slice(),
            0,
            content.len() as u64,
            &json!({"query":"needle"}),
        )
        .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&result).unwrap()["match_offsets"],
            json!([65534])
        );
    }
    #[test]
    fn split_utf8() {
        let text = format!("{}🚢", "a".repeat(4095));
        assert!(
            text_page(text.as_bytes(), 0, text.len() as u64)
                .unwrap()
                .contains("next_offset=4095")
        );
    }
}
