use std::{
    fs::File,
    io::{BufRead, BufReader, Seek, SeekFrom},
    path::Path,
};

const MAGIC_V27: u32 = 0x0756_4427;
const MAGIC_V28: u32 = 0x0756_4428;
const MAGIC_V29: u32 = 0x0756_4429;

const HEADER_SIZE_V27: u64 = 40;
const HEADER_SIZE_V28: u64 = 60;

const MAX_APP_ENTRIES: usize = 500_000;
const MAX_ENTRY_BYTES: u32 = 32 * 1024 * 1024;
const MAX_STRING_TABLE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_STRING_COUNT: usize = 2_000_000;
const MAX_STRING_BYTES: usize = 64 * 1024;
const MAX_KV_DEPTH: usize = 32;
const READER_CAPACITY: usize = 64 * 1024;

const KV_TABLE: u8 = 0x00;
const KV_STRING: u8 = 0x01;
const KV_INT32: u8 = 0x02;
const KV_FLOAT32: u8 = 0x03;
const KV_POINTER: u8 = 0x04;
const KV_WSTRING: u8 = 0x05;
const KV_COLOR: u8 = 0x06;
const KV_UINT64: u8 = 0x07;
const KV_END: u8 = 0x08;
const KV_INT64: u8 = 0x0A;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AppKind {
    Allowed,
    Excluded,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AppRecord {
    pub(super) id: u32,
    pub(super) kind: AppKind,
    pub(super) name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyRole {
    Other,
    AppInfo,
    Common,
    Name,
    Type,
}

enum KeyMode {
    Inline,
    Table(Vec<KeyRole>),
    Unavailable,
}

pub(super) fn classify_type(raw: &str) -> AppKind {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        AppKind::Unknown
    } else if trimmed.eq_ignore_ascii_case("game")
        || trimmed.eq_ignore_ascii_case("demo")
        || trimmed.eq_ignore_ascii_case("application")
        || trimmed.eq_ignore_ascii_case("beta")
    {
        AppKind::Allowed
    } else {
        AppKind::Excluded
    }
}

fn classify_key(prefix: &[u8], total: usize) -> KeyRole {
    if total != prefix.len() {
        return KeyRole::Other;
    }
    if prefix.eq_ignore_ascii_case(b"appinfo") {
        KeyRole::AppInfo
    } else if prefix.eq_ignore_ascii_case(b"common") {
        KeyRole::Common
    } else if prefix.eq_ignore_ascii_case(b"name") {
        KeyRole::Name
    } else if prefix.eq_ignore_ascii_case(b"type") {
        KeyRole::Type
    } else {
        KeyRole::Other
    }
}

struct BoundedReader<'a, R> {
    inner: &'a mut R,
    remaining: u64,
}

impl<'a, R: BufRead> BoundedReader<'a, R> {
    fn new(inner: &'a mut R, remaining: u64) -> Self {
        Self { inner, remaining }
    }

    fn remaining(&self) -> u64 {
        self.remaining
    }

    fn consume(&mut self, amount: usize) {
        self.inner.consume(amount);
        self.remaining -= amount as u64;
    }

    fn read_byte(&mut self) -> Option<u8> {
        if self.remaining == 0 {
            return None;
        }
        let buf = self.inner.fill_buf().ok()?;
        let byte = *buf.first()?;
        self.consume(1);
        Some(byte)
    }

    fn read_u32(&mut self) -> Option<u32> {
        if self.remaining < 4 {
            return None;
        }
        let mut bytes = [0u8; 4];
        let mut filled = 0;
        while filled < 4 {
            let buf = self.inner.fill_buf().ok()?;
            if buf.is_empty() {
                return None;
            }
            let take = (4 - filled).min(buf.len());
            bytes[filled..filled + take].copy_from_slice(&buf[..take]);
            self.consume(take);
            filled += take;
        }
        Some(u32::from_le_bytes(bytes))
    }

    fn skip(&mut self, mut count: u64) -> Option<()> {
        if self.remaining < count {
            return None;
        }
        while count > 0 {
            let buf = self.inner.fill_buf().ok()?;
            if buf.is_empty() {
                return None;
            }
            let take = (buf.len() as u64).min(count) as usize;
            self.consume(take);
            count -= take as u64;
        }
        Some(())
    }

    fn read_inline_key_role(&mut self) -> Option<KeyRole> {
        let mut prefix = [0u8; 8];
        let mut total = 0usize;
        loop {
            if self.remaining == 0 {
                return None;
            }
            let buf = self.inner.fill_buf().ok()?;
            if buf.is_empty() {
                return None;
            }
            let limit = (buf.len() as u64).min(self.remaining) as usize;
            let window = &buf[..limit];
            if let Some(pos) = window.iter().position(|&b| b == 0) {
                if total < prefix.len() {
                    let take = (prefix.len() - total).min(pos);
                    prefix[total..total + take].copy_from_slice(&window[..take]);
                }
                total = total.checked_add(pos)?;
                if total > MAX_STRING_BYTES {
                    return None;
                }
                self.consume(pos + 1);
                return Some(classify_key(&prefix[..total.min(prefix.len())], total));
            }
            if total < prefix.len() {
                let take = (prefix.len() - total).min(limit);
                prefix[total..total + take].copy_from_slice(&window[..take]);
            }
            total = total.checked_add(limit)?;
            if total > MAX_STRING_BYTES {
                return None;
            }
            self.consume(limit);
        }
    }

    fn read_key_role(&mut self, mode: &KeyMode) -> Option<KeyRole> {
        match mode {
            KeyMode::Inline => self.read_inline_key_role(),
            KeyMode::Table(roles) => {
                let idx = self.read_u32()? as usize;
                roles.get(idx).copied()
            }
            KeyMode::Unavailable => None,
        }
    }

    fn read_cstr(&mut self) -> Option<String> {
        let mut bytes = Vec::new();
        loop {
            if self.remaining == 0 {
                return None;
            }
            let buf = self.inner.fill_buf().ok()?;
            if buf.is_empty() {
                return None;
            }
            let limit = (buf.len() as u64).min(self.remaining) as usize;
            let window = &buf[..limit];
            if let Some(pos) = window.iter().position(|&b| b == 0) {
                if bytes.len().checked_add(pos)? > MAX_STRING_BYTES {
                    return None;
                }
                let text = if bytes.is_empty() {
                    String::from_utf8_lossy(&window[..pos]).into_owned()
                } else {
                    bytes.extend_from_slice(&window[..pos]);
                    String::from_utf8_lossy(&bytes).into_owned()
                };
                self.consume(pos + 1);
                return Some(text);
            }
            if bytes.len().checked_add(limit)? > MAX_STRING_BYTES {
                return None;
            }
            bytes.extend_from_slice(window);
            self.consume(limit);
        }
    }

    fn skip_cstr(&mut self) -> Option<()> {
        let mut total = 0usize;
        loop {
            if self.remaining == 0 {
                return None;
            }
            let buf = self.inner.fill_buf().ok()?;
            if buf.is_empty() {
                return None;
            }
            let limit = (buf.len() as u64).min(self.remaining) as usize;
            let window = &buf[..limit];
            if let Some(pos) = window.iter().position(|&b| b == 0) {
                if total.checked_add(pos)? > MAX_STRING_BYTES {
                    return None;
                }
                self.consume(pos + 1);
                return Some(());
            }
            total = total.checked_add(limit)?;
            if total > MAX_STRING_BYTES {
                return None;
            }
            self.consume(limit);
        }
    }

    fn skip_wstr(&mut self) -> Option<()> {
        let mut total = 0usize;
        loop {
            let lo = self.read_byte()?;
            let hi = self.read_byte()?;
            if lo == 0 && hi == 0 {
                return Some(());
            }
            total = total.checked_add(2)?;
            if total > MAX_STRING_BYTES {
                return None;
            }
        }
    }
}

fn read_u32_raw(reader: &mut impl BufRead) -> Option<u32> {
    let mut bytes = [0u8; 4];
    reader.read_exact(&mut bytes).ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn read_u64_raw(reader: &mut impl BufRead) -> Option<u64> {
    let mut bytes = [0u8; 8];
    reader.read_exact(&mut bytes).ok()?;
    Some(u64::from_le_bytes(bytes))
}

fn read_string_table(reader: &mut impl BufRead, table_bytes: u64) -> Option<Vec<KeyRole>> {
    if !(4..=MAX_STRING_TABLE_BYTES).contains(&table_bytes) {
        return None;
    }
    let mut bounded = BoundedReader::new(reader, table_bytes);
    let count = bounded.read_u32()? as usize;
    if count > MAX_STRING_COUNT {
        return None;
    }
    let mut roles = Vec::with_capacity(count.min(16_384));
    for _ in 0..count {
        roles.push(bounded.read_inline_key_role()?);
    }
    Some(roles)
}

fn skip_value<R: BufRead>(
    reader: &mut BoundedReader<'_, R>,
    tag: u8,
    mode: &KeyMode,
    depth: usize,
) -> Option<()> {
    match tag {
        KV_TABLE => skip_table(reader, mode, depth + 1),
        KV_STRING => reader.skip_cstr(),
        KV_INT32 | KV_FLOAT32 | KV_POINTER | KV_COLOR => reader.skip(4),
        KV_WSTRING => reader.skip_wstr(),
        KV_UINT64 | KV_INT64 => reader.skip(8),
        _ => None,
    }
}

fn skip_table<R: BufRead>(
    reader: &mut BoundedReader<'_, R>,
    mode: &KeyMode,
    depth: usize,
) -> Option<()> {
    if depth > MAX_KV_DEPTH {
        return None;
    }
    loop {
        let tag = reader.read_byte()?;
        if tag == KV_END {
            return Some(());
        }
        let _ = reader.read_key_role(mode)?;
        skip_value(reader, tag, mode, depth)?;
    }
}

fn parse_common_section<R: BufRead>(
    reader: &mut BoundedReader<'_, R>,
    mode: &KeyMode,
    depth: usize,
) -> Option<(AppKind, Option<String>)> {
    if depth > MAX_KV_DEPTH {
        return None;
    }
    let mut kind = AppKind::Unknown;
    let mut name = None;
    loop {
        let tag = reader.read_byte()?;
        if tag == KV_END {
            return Some((kind, name));
        }
        let key = reader.read_key_role(mode)?;
        match (tag, key) {
            (KV_STRING, KeyRole::Name) => {
                let value = reader.read_cstr()?;
                if !value.trim().is_empty() {
                    name = Some(value);
                }
            }
            (KV_STRING, KeyRole::Type) => {
                let value = reader.read_cstr()?;
                kind = classify_type(&value);
            }
            _ => skip_value(reader, tag, mode, depth)?,
        }
    }
}

fn parse_appinfo_section<R: BufRead>(
    reader: &mut BoundedReader<'_, R>,
    mode: &KeyMode,
    depth: usize,
) -> Option<(AppKind, Option<String>)> {
    if depth > MAX_KV_DEPTH {
        return None;
    }
    loop {
        let tag = reader.read_byte()?;
        if tag == KV_END {
            return Some((AppKind::Unknown, None));
        }
        let key = reader.read_key_role(mode)?;
        if tag == KV_TABLE && key == KeyRole::Common {
            return parse_common_section(reader, mode, depth + 1);
        }
        skip_value(reader, tag, mode, depth)?;
    }
}

fn parse_entry_common<R: BufRead>(
    reader: &mut BoundedReader<'_, R>,
    mode: &KeyMode,
) -> (AppKind, Option<String>) {
    fn inner<R: BufRead>(
        reader: &mut BoundedReader<'_, R>,
        mode: &KeyMode,
    ) -> Option<(AppKind, Option<String>)> {
        loop {
            let tag = reader.read_byte()?;
            if tag == KV_END {
                return Some((AppKind::Unknown, None));
            }
            let key = reader.read_key_role(mode)?;
            if tag == KV_TABLE && key == KeyRole::AppInfo {
                return parse_appinfo_section(reader, mode, 1);
            }
            skip_value(reader, tag, mode, 0)?;
        }
    }
    inner(reader, mode).unwrap_or((AppKind::Unknown, None))
}

pub(super) fn parse(reader: &mut (impl BufRead + Seek)) -> Option<Vec<AppRecord>> {
    let file_len = reader.seek(SeekFrom::End(0)).ok()?;
    if file_len < 12 {
        return None;
    }
    reader.seek(SeekFrom::Start(0)).ok()?;
    let magic = read_u32_raw(reader)?;
    let _universe = read_u32_raw(reader)?;
    let (entries_start, entries_end, record_header_len, key_mode) = match magic {
        MAGIC_V29 => {
            if file_len < 16 {
                return None;
            }
            let table_offset = read_u64_raw(reader)?;
            if table_offset < 16 || table_offset > file_len {
                return None;
            }
            let key_mode = if reader.seek(SeekFrom::Start(table_offset)).is_ok() {
                match read_string_table(reader, file_len - table_offset) {
                    Some(roles) => KeyMode::Table(roles),
                    None => KeyMode::Unavailable,
                }
            } else {
                KeyMode::Unavailable
            };
            reader.seek(SeekFrom::Start(16)).ok()?;
            (16u64, table_offset, HEADER_SIZE_V28, key_mode)
        }
        MAGIC_V28 => (8u64, file_len, HEADER_SIZE_V28, KeyMode::Inline),
        MAGIC_V27 => (8u64, file_len, HEADER_SIZE_V27, KeyMode::Inline),
        _ => return None,
    };

    let mut pos = entries_start;
    let mut records = Vec::new();
    while pos.checked_add(4)? <= entries_end {
        let app_id = read_u32_raw(reader)?;
        pos += 4;
        if app_id == 0 {
            return Some(records);
        }
        if records.len() >= MAX_APP_ENTRIES {
            return None;
        }
        if pos.checked_add(4)? > entries_end {
            return None;
        }
        let size = read_u32_raw(reader)?;
        pos += 4;
        let entry_end = pos.checked_add(u64::from(size))?;
        if size == 0 || size > MAX_ENTRY_BYTES || entry_end > entries_end {
            return None;
        }
        let (kind, name) =
            if u64::from(size) <= record_header_len || matches!(key_mode, KeyMode::Unavailable) {
                reader.seek_relative(i64::from(size)).ok()?;
                (AppKind::Unknown, None)
            } else {
                reader.seek_relative(record_header_len as i64).ok()?;
                let payload_len = u64::from(size) - record_header_len;
                let mut entry = BoundedReader::new(&mut *reader, payload_len);
                let parsed = parse_entry_common(&mut entry, &key_mode);
                let leftover = entry.remaining();
                if leftover > 0 {
                    reader.seek_relative(i64::try_from(leftover).ok()?).ok()?;
                }
                parsed
            };
        pos = entry_end;
        records.push(AppRecord {
            id: app_id,
            kind,
            name,
        });
    }
    None
}

pub(super) fn load(root: &Path) -> Option<Vec<AppRecord>> {
    let file = File::open(root.join("appcache/appinfo.vdf")).ok()?;
    let mut reader = BufReader::with_capacity(READER_CAPACITY, file);
    parse(&mut reader)
}

#[cfg(test)]
pub(crate) mod fixture {
    use super::*;

    pub(crate) fn kv_inline_entry(
        kind: Option<&str>,
        name: Option<&str>,
        extra_before: bool,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.push(KV_TABLE);
        out.extend_from_slice(b"appinfo\0");
        if extra_before {
            out.push(KV_TABLE);
            out.extend_from_slice(b"extended\0");
            out.push(KV_INT32);
            out.extend_from_slice(b"flag\0");
            out.extend_from_slice(&1i32.to_le_bytes());
            out.push(KV_WSTRING);
            out.extend_from_slice(b"wide\0");
            out.extend_from_slice(&[b'A', 0, 0, 0]);
            out.push(KV_UINT64);
            out.extend_from_slice(b"big\0");
            out.extend_from_slice(&42u64.to_le_bytes());
            out.push(KV_END);
        }
        out.push(KV_TABLE);
        out.extend_from_slice(b"common\0");
        if let Some(kind) = kind {
            out.push(KV_STRING);
            out.extend_from_slice(b"type\0");
            out.extend_from_slice(kind.as_bytes());
            out.push(0);
        }
        if let Some(name) = name {
            out.push(KV_STRING);
            out.extend_from_slice(b"name\0");
            out.extend_from_slice(name.as_bytes());
            out.push(0);
        }
        out.push(KV_END);
        out.push(KV_TABLE);
        out.extend_from_slice(b"depots\0");
        out.push(KV_INT32);
        out.extend_from_slice(b"size\0");
        out.extend_from_slice(&999i32.to_le_bytes());
        out.push(KV_END);
        out.push(KV_END);
        out.push(KV_END);
        out
    }

    pub(crate) fn build_v29(entries: &[(u32, Option<&str>, Option<&str>)]) -> Vec<u8> {
        let strings = ["appinfo", "common", "type", "name", "depots", "size"];
        let mut body = Vec::new();
        for &(id, kind, name) in entries {
            let mut payload = vec![0u8; HEADER_SIZE_V28 as usize];
            payload.push(KV_TABLE);
            payload.extend_from_slice(&0u32.to_le_bytes());
            payload.push(KV_TABLE);
            payload.extend_from_slice(&1u32.to_le_bytes());
            if let Some(kind) = kind {
                payload.push(KV_STRING);
                payload.extend_from_slice(&2u32.to_le_bytes());
                payload.extend_from_slice(kind.as_bytes());
                payload.push(0);
            }
            if let Some(name) = name {
                payload.push(KV_STRING);
                payload.extend_from_slice(&3u32.to_le_bytes());
                payload.extend_from_slice(name.as_bytes());
                payload.push(0);
            }
            payload.push(KV_END);
            payload.push(KV_TABLE);
            payload.extend_from_slice(&4u32.to_le_bytes());
            payload.push(KV_INT32);
            payload.extend_from_slice(&5u32.to_le_bytes());
            payload.extend_from_slice(&123i32.to_le_bytes());
            payload.push(KV_END);
            payload.push(KV_END);
            payload.push(KV_END);

            body.extend_from_slice(&id.to_le_bytes());
            body.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            body.extend_from_slice(&payload);
        }
        body.extend_from_slice(&0u32.to_le_bytes());

        let str_offset = 16u64 + body.len() as u64;
        let mut out = Vec::new();
        out.extend_from_slice(&MAGIC_V29.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&str_offset.to_le_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(&(strings.len() as u32).to_le_bytes());
        for s in strings {
            out.extend_from_slice(s.as_bytes());
            out.push(0);
        }
        out
    }

    pub(crate) fn build_inline(
        magic: u32,
        header_len: usize,
        entries: &[(u32, Vec<u8>)],
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&magic.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        for (id, kv) in entries {
            let size = header_len + kv.len();
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&(size as u32).to_le_bytes());
            out.resize(out.len() + header_len, 0);
            out.extend_from_slice(kv);
        }
        out.extend_from_slice(&0u32.to_le_bytes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{fixture::*, *};
    use std::io::Cursor;

    #[test]
    fn parses_v29_common_types_and_names() {
        let cache = build_v29(&[
            (10, Some("Game"), Some("Alpha")),
            (20, Some("Demo"), Some("Alpha Demo")),
            (30, Some("Application"), Some("Aseprite")),
            (40, Some("Beta"), Some("Playtest")),
            (50, Some("Tool"), Some("Steamworks")),
            (60, Some("DLC"), Some("Pack")),
            (70, None, None),
        ]);
        let records = parse(&mut Cursor::new(&cache)).unwrap();
        assert_eq!(
            records,
            vec![
                AppRecord {
                    id: 10,
                    kind: AppKind::Allowed,
                    name: Some("Alpha".into()),
                },
                AppRecord {
                    id: 20,
                    kind: AppKind::Allowed,
                    name: Some("Alpha Demo".into()),
                },
                AppRecord {
                    id: 30,
                    kind: AppKind::Allowed,
                    name: Some("Aseprite".into()),
                },
                AppRecord {
                    id: 40,
                    kind: AppKind::Allowed,
                    name: Some("Playtest".into()),
                },
                AppRecord {
                    id: 50,
                    kind: AppKind::Excluded,
                    name: Some("Steamworks".into()),
                },
                AppRecord {
                    id: 60,
                    kind: AppKind::Excluded,
                    name: Some("Pack".into()),
                },
                AppRecord {
                    id: 70,
                    kind: AppKind::Unknown,
                    name: None,
                },
            ]
        );
    }

    #[test]
    fn parses_v27_and_v28_inline_keys_with_sections_before_common() {
        let kv = kv_inline_entry(Some("game"), Some("Legacy Title"), true);
        let v27 = build_inline(MAGIC_V27, HEADER_SIZE_V27 as usize, &[(101, kv.clone())]);
        let v28 = build_inline(MAGIC_V28, HEADER_SIZE_V28 as usize, &[(202, kv)]);
        assert_eq!(
            parse(&mut Cursor::new(&v27)),
            Some(vec![AppRecord {
                id: 101,
                kind: AppKind::Allowed,
                name: Some("Legacy Title".into()),
            }])
        );
        assert_eq!(
            parse(&mut Cursor::new(&v28)),
            Some(vec![AppRecord {
                id: 202,
                kind: AppKind::Allowed,
                name: Some("Legacy Title".into()),
            }])
        );
    }

    #[test]
    fn falls_back_to_unknown_records_when_v29_string_table_is_corrupt() {
        let mut cache = build_v29(&[
            (123, Some("Game"), Some("One")),
            (456, Some("Tool"), Some("Two")),
        ]);
        let str_off = u64::from_le_bytes(cache[8..16].try_into().unwrap()) as usize;
        cache.truncate(str_off + 2);
        assert_eq!(
            parse(&mut Cursor::new(&cache)),
            Some(vec![
                AppRecord {
                    id: 123,
                    kind: AppKind::Unknown,
                    name: None,
                },
                AppRecord {
                    id: 456,
                    kind: AppKind::Unknown,
                    name: None,
                },
            ])
        );
    }

    #[test]
    fn isolates_malformed_entry_kv_and_excessive_nesting() {
        let mut deep = Vec::new();
        for _ in 0..=MAX_KV_DEPTH + 4 {
            deep.push(KV_TABLE);
            deep.extend_from_slice(b"appinfo\0");
        }
        let unknown_tag = vec![KV_TABLE, b'a', b'p', b'p', b'i', b'n', b'f', b'o', 0, 0x7F];
        let good = kv_inline_entry(Some("Game"), Some("Healthy"), false);
        let cache = build_inline(
            MAGIC_V28,
            HEADER_SIZE_V28 as usize,
            &[(1, deep), (2, unknown_tag), (3, good)],
        );
        assert_eq!(
            parse(&mut Cursor::new(&cache)),
            Some(vec![
                AppRecord {
                    id: 1,
                    kind: AppKind::Unknown,
                    name: None,
                },
                AppRecord {
                    id: 2,
                    kind: AppKind::Unknown,
                    name: None,
                },
                AppRecord {
                    id: 3,
                    kind: AppKind::Allowed,
                    name: Some("Healthy".into()),
                },
            ])
        );
    }

    #[test]
    fn streams_identically_across_tiny_buffer_boundaries_and_ignores_blank_names() {
        let v29 = build_v29(&[
            (10, Some("Game"), Some("   ")),
            (20, Some("Beta"), Some("Boundary Split Title")),
            (30, Some("Application"), Some("Tooling App")),
        ]);
        let mut tiny = BufReader::with_capacity(7, Cursor::new(&v29));
        assert_eq!(
            parse(&mut tiny),
            Some(vec![
                AppRecord {
                    id: 10,
                    kind: AppKind::Allowed,
                    name: None,
                },
                AppRecord {
                    id: 20,
                    kind: AppKind::Allowed,
                    name: Some("Boundary Split Title".into()),
                },
                AppRecord {
                    id: 30,
                    kind: AppKind::Allowed,
                    name: Some("Tooling App".into()),
                },
            ])
        );

        let kv = kv_inline_entry(Some("demo"), Some("Split Inline Title"), true);
        let v28 = build_inline(MAGIC_V28, HEADER_SIZE_V28 as usize, &[(42, kv)]);
        let mut tiny_inline = BufReader::with_capacity(5, Cursor::new(&v28));
        assert_eq!(
            parse(&mut tiny_inline),
            Some(vec![AppRecord {
                id: 42,
                kind: AppKind::Allowed,
                name: Some("Split Inline Title".into()),
            }])
        );
    }

    #[test]
    fn rejects_unknown_magic_and_truncated_or_overflowing_records() {
        let mut unknown = build_v29(&[(1, Some("Game"), Some("A"))]);
        unknown[0..4].copy_from_slice(&0x0756_442Au32.to_le_bytes());
        assert_eq!(parse(&mut Cursor::new(&unknown)), None);

        let mut cache = Vec::new();
        for field in [MAGIC_V29, 1, 44, 0, 123, 4, 888, 456, 4, 999, 0] {
            cache.extend(field.to_le_bytes());
        }
        cache.extend(b"string table");
        assert_eq!(
            parse(&mut Cursor::new(&cache)),
            Some(vec![
                AppRecord {
                    id: 123,
                    kind: AppKind::Unknown,
                    name: None,
                },
                AppRecord {
                    id: 456,
                    kind: AppKind::Unknown,
                    name: None,
                },
            ])
        );
        assert_eq!(parse(&mut Cursor::new(&cache[..40])), None);
        cache[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(parse(&mut Cursor::new(&cache)), None);
    }
}
