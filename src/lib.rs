#![forbid(unsafe_code)]
//! SigmaOS-gnu-gettext — GNU MO (machine object) catalog parser.
//!
//! .mo layout: magic(0x950412de), revision, N, O-offset, T-offset,
//! S-offset, hash-size, hash-offset; then orig/msgid table,
//! translation table, hashes. Strings are NUL-separated in the
//! string tables.

/// Parsed MO catalog.
#[derive(Debug, Clone)]
pub struct MoCatalog {
    pub magic: u32,
    pub revision: u32,
    pub n_strings: u32,
    pub orig_table_off: u32,
    pub trans_table_off: u32,
    pub hash_size: u32,
    pub hash_off: u32,
    /// decoded (msgid, msgstr) pairs — plural forms joined by \x04 split handled by caller
    pub entries: Vec<(String, String)>,
}

fn ru32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes(s.try_into().unwrap()))
}

/// Decode a MO string (bytes until NUL).
fn mo_string(b: &[u8], off: u32, len: u32) -> Option<String> {
    let start = off as usize;
    let end = start.checked_add(len as usize)?;
    if end > b.len() {
        return None;
    }
    let raw = &b[start..end];
    // strip trailing NUL
    let raw = if raw.last() == Some(&0) {
        &raw[..raw.len() - 1]
    } else {
        raw
    };
    Some(String::from_utf8_lossy(raw).to_string())
}

/// Parse a .mo file image.
pub fn parse(bytes: &[u8]) -> Result<MoCatalog, String> {
    if bytes.len() < 28 {
        return Err("file too small for MO header".into());
    }
    let magic = ru32(bytes, 0).ok_or("bad header")?;
    // magic stored little-endian; also accept byte-swapped marker
    if magic != 0x950412de {
        // big-endian variant 0xde120495
        if magic == 0xde120495 {
            return Err("big-endian MO not supported".into());
        }
        return Err(format!("bad magic {magic:#x}"));
    }
    let revision = ru32(bytes, 4).unwrap_or(0);
    let n = ru32(bytes, 8).ok_or("missing N")?;
    let o_off = ru32(bytes, 12).ok_or("missing orig offset")?;
    let t_off = ru32(bytes, 16).ok_or("missing trans offset")?;
    let hash_off = ru32(bytes, 20).unwrap_or(0);
    let hash_size = ru32(bytes, 24).unwrap_or(0);

    let mut entries = Vec::new();
    for i in 0..n as usize {
        let ob = o_off as usize + i * 8;
        let tb = t_off as usize + i * 8;
        let (Some(olen), Some(olo), Some(tlen), Some(tlo)) = (
            ru32(bytes, ob),
            ru32(bytes, ob + 4),
            ru32(bytes, tb),
            ru32(bytes, tb + 4),
        ) else {
            break;
        };
        let orig = mo_string(bytes, olo, olen).unwrap_or_default();
        let trans = mo_string(bytes, tlo, tlen).unwrap_or_default();
        entries.push((orig, trans));
    }
    Ok(MoCatalog {
        magic,
        revision,
        n_strings: n,
        orig_table_off: o_off,
        trans_table_off: t_off,
        hash_size,
        hash_off,
        entries,
    })
}

/// Parse from path.
pub fn load(path: &str) -> Result<MoCatalog, String> {
    let b = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    parse(&b)
}

/// Lookup a msgid (exact match).
pub fn lookup<'a>(cat: &'a MoCatalog, msgid: &str) -> Option<&'a str> {
    cat.entries
        .iter()
        .find(|(k, _)| k == msgid)
        .map(|(_, v)| v.as_str())
}

/// Plural-aware lookup: msgid + msgid_plural → select by n.
/// MO stores plural msgstrs separated by \x04.
pub fn lookup_plural(cat: &MoCatalog, msgid: &str, plural: &str, n: u64) -> Option<String> {
    // Plural msgids are stored in the orig table as "singular\x00plural";
    // msgstrs hold \x04-separated plural forms.
    let plural_key = format!("{msgid}\u{0}{plural}");
    let entry = cat
        .entries
        .iter()
        .find(|(k, _)| k == msgid || *k == plural_key || k.starts_with(&format!("{msgid}\u{4}")));
    let forms: Vec<&str> = entry
        .map(|(_, v)| v.split('\u{4}').collect())
        .unwrap_or_default();
    if forms.is_empty() {
        return None;
    }
    // English-style rule; real CLDR plural rules vary by locale
    let idx = if forms.len() > 1 && n != 1 {
        1.min(forms.len() - 1)
    } else {
        0
    };
    Some(forms[idx].to_string())
}

/// Catalog coverage stats.
pub fn stats(cat: &MoCatalog) -> (usize, usize, usize) {
    let total = cat.entries.len();
    let translated = cat.entries.iter().filter(|(_, v)| !v.is_empty()).count();
    let with_plural = cat
        .entries
        .iter()
        .filter(|(_, v)| v.contains('\u{4}'))
        .count();
    (total, translated, with_plural)
}

/// Context-aware key: "ctx\x04msgid" entries.
pub fn lookup_ctx<'a>(cat: &'a MoCatalog, ctx: &str, msgid: &str) -> Option<&'a str> {
    let key = format!("{ctx}\u{4}{msgid}");
    cat.entries
        .iter()
        .find(|(k, _)| k == &key)
        .map(|(_, v)| v.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal .mo image: 2 entries, no hash table.
    fn make_mo() -> Vec<u8> {
        // header: magic, rev, N=2, O=28, T=?, S=?, hash=0
        // O table at 28: 2*(len,off) pairs → 16 bytes → T at 44
        // strings after T table: T table 16 bytes → S at 60
        let o1 = b"hello\0".to_vec();
        let t1 = "bonjour\0".as_bytes().to_vec();
        let o2 = b"world\0".to_vec();
        let t2 = "monde\0".as_bytes().to_vec();
        let s_start = 60usize;
        let o1_off = s_start;
        let o2_off = s_start + o1.len();
        let t1_off = o2_off + o2.len();
        let t2_off = t1_off + t1.len();
        let mut b = Vec::new();
        b.extend_from_slice(&0x950412deu32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes()); // revision
        b.extend_from_slice(&2u32.to_le_bytes()); // N
        b.extend_from_slice(&28u32.to_le_bytes()); // O off
        b.extend_from_slice(&44u32.to_le_bytes()); // T off
        b.extend_from_slice(&0u32.to_le_bytes()); // hash table offset (S)
        b.extend_from_slice(&0u32.to_le_bytes()); // hash table size (H)
                                                  // O table
        b.extend_from_slice(&(o1.len() as u32).to_le_bytes());
        b.extend_from_slice(&(o1_off as u32).to_le_bytes());
        b.extend_from_slice(&(o2.len() as u32).to_le_bytes());
        b.extend_from_slice(&(o2_off as u32).to_le_bytes());
        // T table
        b.extend_from_slice(&(t1.len() as u32).to_le_bytes());
        b.extend_from_slice(&(t1_off as u32).to_le_bytes());
        b.extend_from_slice(&(t2.len() as u32).to_le_bytes());
        b.extend_from_slice(&(t2_off as u32).to_le_bytes());
        // strings
        b.extend_from_slice(&o1);
        b.extend_from_slice(&o2);
        b.extend_from_slice(&t1);
        b.extend_from_slice(&t2);
        b
    }

    #[test]
    fn parse_fixture() {
        let mo = make_mo();
        let c = parse(&mo).unwrap();
        assert_eq!(c.n_strings, 2);
        assert_eq!(lookup(&c, "hello"), Some("bonjour"));
        assert_eq!(lookup(&c, "world"), Some("monde"));
        assert_eq!(lookup(&c, "missing"), None);
    }

    #[test]
    fn bad_magic() {
        assert!(parse(&[0u8; 100]).is_err());
    }
}
