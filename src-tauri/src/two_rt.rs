use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

const HEADER: usize = 40;
pub(super) const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_DISCS: usize = 128;
const MAX_FILES: usize = 4096;
const DOMAIN: &[u8] = b"CPF .2rt manifest signature v1\0";
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Deserialize, Serialize)]
pub struct Metadata {
    pub title: String,
    pub platform: String,
    pub region: String,
}

#[derive(Clone, Serialize)]
pub struct FileRecord {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Serialize)]
pub struct Disc {
    pub number: u16,
    pub serial: String,
    pub files: Vec<FileRecord>,
}

#[derive(Clone, Serialize)]
pub struct Manifest {
    pub metadata: Metadata,
    pub discs: Vec<Disc>,
    pub signature: &'static str,
    pub public_key: Option<String>,
    pub revision: String,
    #[serde(skip)]
    pub(super) sections: Vec<u8>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn unhex<const N: usize>(value: &str) -> Result<[u8; N]> {
    let bad = || format!("Expected {} hex digits.", N * 2);
    if value.len() != N * 2 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let mut result = [0; N];
    for (index, byte) in result.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).map_err(|_| bad())?;
    }
    Ok(result)
}

pub(super) fn validate_path(path: &str) -> Result<()> {
    if path.is_empty()
        || path.split('/').any(|part| {
            let device = part.split('.').next().unwrap_or("").to_ascii_uppercase();
            part.is_empty()
                || part == "."
                || part == ".."
                || part.ends_with(['.', ' '])
                || part
                    .chars()
                    .any(|ch| ch.is_control() || "\\:<>\"|?*".contains(ch))
                || matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                || (device.len() == 4
                    && matches!(
                        device.as_bytes()[..3],
                        [b'C', b'O', b'M'] | [b'L', b'P', b'T']
                    )
                    && device.as_bytes()[3].is_ascii_digit())
        })
    {
        return Err(format!("Unsafe or nonportable collection path: {path}"));
    }
    Ok(())
}

fn validate(manifest: &Manifest) -> Result<()> {
    if manifest.metadata.title.trim().is_empty() || manifest.metadata.platform.trim().is_empty() {
        return Err("Enter a game title and platform.".into());
    }
    if manifest.discs.is_empty() || manifest.discs.len() > MAX_DISCS {
        return Err("A collection must contain 1 to 128 discs or cartridges.".into());
    }
    let mut numbers = HashSet::new();
    let mut primary = HashSet::new();
    let mut count = 0;
    for disc in &manifest.discs {
        if disc.number == 0 || !numbers.insert(disc.number) {
            return Err(format!(
                "Disc number {} is zero or duplicated.",
                disc.number
            ));
        }
        let first = disc.files.first().ok_or("A disc has no files.")?;
        if !primary.insert(first.path.to_lowercase()) {
            return Err(format!("Duplicate disc: {}", first.path));
        }
        let mut seen = HashSet::new();
        for file in &disc.files {
            validate_path(&file.path)?;
            if !seen.insert(file.path.to_lowercase()) {
                return Err(format!(
                    "Duplicate file on disc {}: {}",
                    disc.number, file.path
                ));
            }
            count += 1;
            if count > MAX_FILES {
                return Err("A collection may contain at most 4096 file references.".into());
            }
        }
    }
    Ok(())
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, size: usize) -> Result<&'a [u8]> {
        if size > self.0.len() {
            return Err("Truncated .2rt section.".into());
        }
        let (value, remaining) = self.0.split_at(size);
        self.0 = remaining;
        Ok(value)
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn string(&mut self) -> Result<String> {
        let size = self.u16()? as usize;
        let value = std::str::from_utf8(self.take(size)?).map_err(|_| "Invalid UTF-8 in .2rt.")?;
        if value.chars().any(char::is_control) {
            return Err("Control characters are not supported in .2rt text.".into());
        }
        Ok(value.to_owned())
    }
    fn finish(self) -> Result<()> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err("Unexpected bytes in .2rt section.".into())
        }
    }
}

fn put_string(out: &mut Vec<u8>, value: &str) -> Result<()> {
    let length = u16::try_from(value.len()).map_err(|_| "Collection text is too long.")?;
    if value.chars().any(char::is_control) {
        return Err("Control characters are not supported in .2rt text.".into());
    }
    out.extend(length.to_le_bytes());
    out.extend(value.as_bytes());
    Ok(())
}

fn signed_message(digest: &[u8]) -> Vec<u8> {
    [DOMAIN, digest].concat()
}

pub(super) fn encode(manifest: &Manifest, key: Option<&SigningKey>) -> Result<Vec<u8>> {
    validate(manifest)?;
    let mut out = vec![0; HEADER];
    put_string(&mut out, &manifest.metadata.title)?;
    put_string(&mut out, &manifest.metadata.platform)?;
    put_string(&mut out, &manifest.metadata.region)?;
    let records = out.len();
    for disc in &manifest.discs {
        let start = out.len();
        out.extend([0; 4]);
        out.extend(disc.number.to_le_bytes());
        out.extend((disc.files.len() as u16).to_le_bytes());
        put_string(&mut out, &disc.serial)?;
        for file in &disc.files {
            put_string(&mut out, &file.path)?;
            out.extend(file.bytes.to_le_bytes());
            out.extend(unhex::<32>(&file.sha256)?);
            if out.len() > MAX_BYTES {
                return Err("The .2rt manifest is too large.".into());
            }
        }
        let size = (out.len() - start - 4) as u32;
        out[start..start + 4].copy_from_slice(&size.to_le_bytes());
    }
    let sections = out.len();
    out.extend(&manifest.sections);
    let checksum = out.len();
    let total = checksum + 32 + if key.is_some() { 96 } else { 0 };
    if total > MAX_BYTES {
        return Err("The .2rt manifest is too large.".into());
    }
    out[..4].copy_from_slice(b"2RT\0");
    out[4..6].copy_from_slice(&1u16.to_le_bytes());
    out[6..8].copy_from_slice(&(HEADER as u16).to_le_bytes());
    for (offset, value) in [
        (8, key.is_some() as usize),
        (12, manifest.discs.len()),
        (16, HEADER),
        (20, records),
        (24, sections),
        (28, checksum),
        (32, total),
    ] {
        out[offset..offset + 4].copy_from_slice(&(value as u32).to_le_bytes());
    }
    let digest = Sha256::digest(&out);
    out.extend(digest);
    if let Some(key) = key {
        out.extend(key.verifying_key().to_bytes());
        out.extend(key.sign(&signed_message(&digest)).to_bytes());
    }
    Ok(out)
}

pub(super) fn decode(bytes: &[u8]) -> Result<Manifest> {
    if bytes.len() > MAX_BYTES || bytes.len() < HEADER || &bytes[..4] != b"2RT\0" {
        return Err("Invalid .2rt signature or size.".into());
    }
    let mut header = Reader(&bytes[4..HEADER]);
    if header.u16()? != 1 || header.u16()? as usize != HEADER {
        return Err("Unsupported .2rt version or header size.".into());
    }
    let flags = header.u32()?;
    let count = header.u32()? as usize;
    let meta = header.u32()? as usize;
    let records = header.u32()? as usize;
    let sections = header.u32()? as usize;
    let checksum = header.u32()? as usize;
    let total = header.u32()? as usize;
    if header.u32()? != 0
        || flags > 1
        || !(1..=MAX_DISCS).contains(&count)
        || meta != HEADER
        || records < meta
        || sections < records
        || checksum < sections
        || checksum.checked_add(if flags == 1 { 128 } else { 32 }) != Some(total)
        || total != bytes.len()
    {
        return Err("Invalid .2rt header fields or section offsets.".into());
    }
    let digest = Sha256::digest(&bytes[..checksum]);
    if digest[..] != bytes[checksum..checksum + 32] {
        return Err("The .2rt manifest checksum does not match.".into());
    }
    let (signature, public_key) = if flags == 1 {
        let public: [u8; 32] = bytes[checksum + 32..checksum + 64].try_into().unwrap();
        let sig = Signature::from_bytes(bytes[checksum + 64..].try_into().unwrap());
        let valid = VerifyingKey::from_bytes(&public)
            .is_ok_and(|key| key.verify_strict(&signed_message(&digest), &sig).is_ok());
        (
            if valid { "untrusted" } else { "invalid" },
            Some(hex(&public)),
        )
    } else {
        ("unsigned", None)
    };
    let mut reader = Reader(&bytes[meta..records]);
    let metadata = Metadata {
        title: reader.string()?,
        platform: reader.string()?,
        region: reader.string()?,
    };
    reader.finish()?;
    let mut reader = Reader(&bytes[records..sections]);
    let mut discs = Vec::with_capacity(count);
    let mut file_count = 0;
    for _ in 0..count {
        let size = reader.u32()? as usize;
        let mut record = Reader(reader.take(size)?);
        let number = record.u16()?;
        let count = record.u16()? as usize;
        file_count += count;
        if count == 0 || file_count > MAX_FILES {
            return Err("Invalid number of .2rt file references.".into());
        }
        let serial = record.string()?;
        let mut files = Vec::with_capacity(count);
        for _ in 0..count {
            files.push(FileRecord {
                path: record.string()?,
                bytes: record.u64()?,
                sha256: hex(record.take(32)?),
            });
        }
        record.finish()?;
        discs.push(Disc {
            number,
            serial,
            files,
        });
    }
    reader.finish()?;
    let mut optional = Reader(&bytes[sections..checksum]);
    while !optional.0.is_empty() {
        let _kind = optional.u16()?;
        if optional.u16()? == 0 {
            return Err("Invalid optional section version.".into());
        }
        let size = optional.u32()? as usize;
        optional.take(size)?;
    }
    let manifest = Manifest {
        metadata,
        discs,
        signature,
        public_key,
        revision: hex(&Sha256::digest(bytes)),
        sections: bytes[sections..checksum].to_vec(),
    };
    validate(&manifest)?;
    Ok(manifest)
}
