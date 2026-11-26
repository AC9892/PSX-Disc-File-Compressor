use crate::two_rt::{self, Disc, FileRecord, Manifest, Metadata};
use ed25519_dalek::SigningKey;
use px1_core::{container, Progress};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const MAGIC: &[u8; 8] = b"PS1Z\x01\0\0\0";
type Result<T> = std::result::Result<T, String>;

fn io_error(error: io::Error) -> String {
    error.to_string()
}

fn cancelled(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Operation cancelled".into());
    }
    Ok(())
}

fn copy_bytes(source: &mut impl Read, output: &mut impl Write, cancel: &AtomicBool) -> Result<u64> {
    let mut buffer = vec![0; 1024 * 1024];
    let mut total = 0;
    loop {
        cancelled(cancel)?;
        let count = source.read(&mut buffer).map_err(io_error)?;
        if count == 0 {
            return Ok(total);
        }
        output.write_all(&buffer[..count]).map_err(io_error)?;
        total += count as u64;
    }
}

fn read_u64(file: &mut File) -> Result<u64> {
    let mut bytes = [0; 8];
    file.read_exact(&mut bytes).map_err(io_error)?;
    Ok(u64::from_le_bytes(bytes))
}

fn records(number: u16, manifest: &px1_core::Manifest) -> Vec<FileRecord> {
    [&manifest.cue, &manifest.bin]
        .into_iter()
        .map(|file| FileRecord {
            path: format!("Disc {number}/{}", file.name),
            bytes: file.size,
            sha256: file.sha256.clone(),
        })
        .collect()
}

struct Archive {
    file: File,
    manifest: Manifest,
    certificate: Vec<u8>,
    payloads: Vec<(u64, u64)>,
}

impl Archive {
    fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path).map_err(io_error)?;
        let size = file.metadata().map_err(io_error)?.len();
        let mut magic = [0; 8];
        file.read_exact(&mut magic).map_err(io_error)?;
        if &magic != MAGIC {
            return Err("Unsupported PS1Z header".into());
        }
        let count = read_u64(&mut file)?;
        let cert_size = read_u64(&mut file)?;
        if !(2..=128).contains(&count) || !(72..=two_rt::MAX_BYTES as u64).contains(&cert_size) {
            return Err("Invalid PS1Z disc count or certificate size".into());
        }
        let mut offset = 24 + count * 8;
        let mut payloads = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let bytes = read_u64(&mut file)?;
            if bytes == 0 {
                return Err("Empty PX1 payload".into());
            }
            payloads.push((offset, bytes));
            offset = offset
                .checked_add(bytes)
                .ok_or("Invalid PS1Z payload length")?;
        }
        if offset.checked_add(cert_size) != Some(size) {
            return Err("PS1Z sections do not match the file length".into());
        }
        let mut certificate = vec![0; cert_size as usize];
        file.seek(SeekFrom::Start(offset)).map_err(io_error)?;
        file.read_exact(&mut certificate).map_err(io_error)?;
        let manifest = two_rt::decode(&certificate)?;
        if manifest.metadata.platform != "PlayStation"
            || manifest.discs.len() != count as usize
            || manifest.signature == "invalid"
        {
            return Err("Invalid PS1Z collection manifest or signature".into());
        }
        Ok(Self {
            file,
            manifest,
            certificate,
            payloads,
        })
    }

    fn check(
        &mut self,
        destination: Option<&Path>,
        selected: Option<u16>,
        cancel: &AtomicBool,
        progress: &impl Fn(Progress),
    ) -> Result<()> {
        if selected.is_some_and(|number| !self.manifest.discs.iter().any(|d| d.number == number)) {
            return Err("The selected disc is absent".into());
        }
        let mut payload = tempfile::NamedTempFile::new().map_err(io_error)?;
        for (disc, &(offset, bytes)) in self.manifest.discs.iter().zip(&self.payloads) {
            if selected.is_some_and(|number| number != disc.number) {
                continue;
            }
            let label = format!("Disc {}", disc.number);
            payload.as_file_mut().set_len(0).map_err(io_error)?;
            payload.rewind().map_err(io_error)?;
            self.file.seek(SeekFrom::Start(offset)).map_err(io_error)?;
            if copy_bytes(&mut (&mut self.file).take(bytes), &mut payload, cancel)? != bytes {
                return Err(format!("{label}: truncated payload"));
            }
            let on_progress = |mut update: Progress| {
                update.stage = format!("{label} — {}", update.stage);
                progress(update);
            };
            let report = if let Some(root) = destination {
                let folder = root.join(&label);
                fs::create_dir(&folder).map_err(io_error)?;
                px1_core::extract(payload.path(), &folder, cancel, on_progress)?
            } else {
                px1_core::verify(payload.path(), cancel, on_progress)?
            };
            let expected = records(disc.number, &report.manifest);
            if disc.files.len() != expected.len()
                || disc
                    .files
                    .iter()
                    .zip(&expected)
                    .any(|(a, b)| a.path != b.path || a.bytes != b.bytes || a.sha256 != b.sha256)
            {
                return Err(format!(
                    "{label}: PX1 files do not match the .2rt certificate"
                ));
            }
        }
        Ok(())
    }
}

pub fn inspect(path: &Path) -> Result<Manifest> {
    Ok(Archive::open(path)?.manifest)
}

fn archive_disc_numbers(numbers: impl IntoIterator<Item = Option<u32>>) -> Vec<u16> {
    let detected: Vec<_> = numbers
        .into_iter()
        .map(|number| {
            number
                .and_then(|number| u16::try_from(number).ok())
                .filter(|number| *number != 0)
        })
        .collect();
    let confirmed: Vec<_> = detected
        .iter()
        .copied()
        .map(|value| {
            value.filter(|number| {
                detected
                    .iter()
                    .filter(|&&other| other == Some(*number))
                    .count()
                    == 1
            })
        })
        .collect();
    let reserved: HashSet<_> = confirmed.iter().copied().flatten().collect();
    let mut free = (1..=u16::MAX).filter(|number| !reserved.contains(number));
    confirmed
        .into_iter()
        .map(|number| number.unwrap_or_else(|| free.next().unwrap()))
        .collect()
}

fn read_signing_key(signing_key: Option<&Path>) -> Result<Option<SigningKey>> {
    signing_key
        .map(|path| {
            let mut text = String::new();
            File::open(path)
                .map_err(io_error)?
                .take(1024)
                .read_to_string(&mut text)
                .map_err(io_error)?;
            two_rt::unhex::<32>(text.trim()).map(|seed| SigningKey::from_bytes(&seed))
        })
        .transpose()
}

pub fn export_manifest(
    paths: &[PathBuf],
    output: &Path,
    title: String,
    signing_key: Option<&Path>,
    cancel: &AtomicBool,
    progress: impl Fn(Progress),
) -> Result<Manifest> {
    if !(2..=128).contains(&paths.len()) || title.trim().is_empty() {
        return Err("Enter a game title and select 2 to 128 PS1 discs".into());
    }
    if !output
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("2rt"))
    {
        return Err("Save the multi-disc manifest with a .2rt extension".into());
    }
    if output.exists() {
        return Err("The .2rt output already exists".into());
    }
    let root = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let root = root.canonicalize().map_err(io_error)?;
    let key = read_signing_key(signing_key)?;
    let mut discs = Vec::new();
    let mut seen = HashSet::new();
    let mut buffer = vec![0; 1024 * 1024];
    let mut detected = Vec::new();
    let start = std::time::Instant::now();
    for cue in paths {
        cancelled(cancel)?;
        let canonical = cue.canonicalize().map_err(io_error)?;
        if !seen.insert(canonical)
            || !cue
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("cue"))
        {
            return Err("Select distinct PS1 CUE files".into());
        }
        let layout = px1_core::cue::parse_layout(cue, None)?;
        let (data_file, start_sector) = layout.data_track;
        let metadata = px1_core::metadata::detect(&layout.files[data_file].1, start_sector);
        if metadata.platform.as_deref() == Some("PlayStation 2") {
            return Err("Select PS1 discs for this manifest".into());
        }
        let identity = crate::disc_database::identify(&layout, &metadata, cancel)?;
        detected.push(identity.disc_number);
        let mut files = vec![cue.to_path_buf()];
        files.extend(layout.files.into_iter().map(|(_, path)| path));
        let sbi = cue.with_extension("sbi");
        if sbi.is_file() {
            files.push(sbi);
        }
        let files = files
            .iter()
            .map(|path| {
                let canonical = path.canonicalize().map_err(io_error)?;
                let parent = path
                    .parent()
                    .filter(|part| !part.as_os_str().is_empty())
                    .unwrap_or(Path::new("."));
                let entry = parent
                    .canonicalize()
                    .map_err(io_error)?
                    .join(path.file_name().ok_or("Disc file has no filename")?);
                let relative = entry.strip_prefix(&root).map_err(|_| {
                    "Save the .2rt in a folder containing all of the selected disc files"
                })?;
                if !canonical.starts_with(&root) {
                    return Err("A source file resolves outside the manifest folder".into());
                }
                let relative = relative
                    .to_str()
                    .ok_or("Disc filenames must be UTF-8")?
                    .replace('\\', "/");
                two_rt::validate_path(&relative)?;
                let mut file = File::open(path).map_err(io_error)?;
                let expected = file.metadata().map_err(io_error)?.len();
                let mut digest = Sha256::new();
                let mut bytes = 0u64;
                loop {
                    cancelled(cancel)?;
                    let count = file.read(&mut buffer).map_err(io_error)?;
                    if count == 0 {
                        break;
                    }
                    digest.update(&buffer[..count]);
                    bytes += count as u64;
                }
                if bytes != expected {
                    return Err("A source file changed while hashing".into());
                }
                Ok(FileRecord {
                    path: relative,
                    bytes,
                    sha256: hex::encode(digest.finalize()),
                })
            })
            .collect::<Result<_>>()?;
        discs.push(Disc {
            number: 0,
            serial: identity.serial.unwrap_or_default(),
            files,
        });
        progress(Progress {
            stage: "Hashing manifest discs".into(),
            done: discs.len() as u64,
            total: paths.len() as u64,
            bytes_written: 0,
            elapsed_seconds: start.elapsed().as_secs(),
        });
    }
    for (disc, number) in discs.iter_mut().zip(archive_disc_numbers(detected)) {
        disc.number = number;
    }
    let contents = two_rt::encode(
        &Manifest {
            metadata: Metadata {
                title,
                platform: "PlayStation".into(),
                region: String::new(),
            },
            discs,
            signature: "unsigned",
            public_key: None,
            revision: String::new(),
            sections: Vec::new(),
        },
        key.as_ref(),
    )?;
    let manifest = two_rt::decode(&contents)?;
    cancelled(cancel)?;
    let mut temp = tempfile::NamedTempFile::new_in(root).map_err(io_error)?;
    temp.write_all(&contents).map_err(io_error)?;
    temp.as_file().sync_all().map_err(io_error)?;
    cancelled(cancel)?;
    temp.persist_noclobber(output)
        .map_err(|error| io_error(error.error))?;
    Ok(manifest)
}

pub fn compress(
    paths: &[PathBuf],
    output: &Path,
    title: String,
    signing_key: Option<&Path>,
    cancel: &AtomicBool,
    progress: impl Fn(Progress),
) -> Result<Manifest> {
    if !(2..=128).contains(&paths.len()) {
        return Err("Choose 2 to 128 PS1 CUE files in disc order".into());
    }
    if output.exists() {
        return Err("The PS1Z output already exists".into());
    }
    let key = read_signing_key(signing_key)?;
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut archive = tempfile::NamedTempFile::new_in(parent).map_err(io_error)?;
    let workspace = tempfile::tempdir_in(parent).map_err(io_error)?;
    let payload = workspace.path().join("disc.px1");
    let mut discs = Vec::with_capacity(paths.len());
    let mut sizes = Vec::with_capacity(paths.len());
    let mut seen = HashSet::new();
    archive.write_all(MAGIC).map_err(io_error)?;
    archive
        .write_all(&(paths.len() as u64).to_le_bytes())
        .map_err(io_error)?;
    archive
        .write_all(&vec![0; 8 + paths.len() * 8])
        .map_err(io_error)?;
    let identities = crate::disc_database::identify_discs(paths, cancel)?;
    let numbers = archive_disc_numbers(identities.iter().map(|disc| disc.disc_number));
    for (index, path) in paths.iter().enumerate() {
        cancelled(cancel)?;
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("cue"))
            || !seen.insert(path.canonicalize().map_err(io_error)?)
        {
            return Err("Choose distinct PS1 CUE files".into());
        }
        let number = numbers[index];
        let identity = &identities[index];
        let source = container::source_info(path)?;
        if source.disc.platform.as_deref() == Some("PlayStation 2") {
            return Err(format!("Disc {number} is a PlayStation 2 image"));
        }
        let report = px1_core::compress(
            path,
            &payload,
            6,
            identity.title.clone(),
            Some(number.into()),
            cancel,
            |mut update| {
                update.stage = format!("Disc {number} — {}", update.stage);
                progress(update);
            },
        )?;
        let mut input = File::open(&payload).map_err(io_error)?;
        sizes.push(copy_bytes(&mut input, &mut archive, cancel)?);
        drop(input);
        fs::remove_file(&payload).map_err(io_error)?;
        discs.push(Disc {
            number,
            serial: identity.serial.clone().unwrap_or_default(),
            files: records(number, &report.manifest),
        });
    }
    let certificate = two_rt::encode(
        &Manifest {
            metadata: Metadata {
                title,
                platform: "PlayStation".into(),
                region: String::new(),
            },
            discs,
            signature: "unsigned",
            public_key: None,
            revision: String::new(),
            sections: Vec::new(),
        },
        key.as_ref(),
    )?;
    archive.write_all(&certificate).map_err(io_error)?;
    archive.seek(SeekFrom::Start(16)).map_err(io_error)?;
    archive
        .write_all(&(certificate.len() as u64).to_le_bytes())
        .map_err(io_error)?;
    for bytes in sizes {
        archive.write_all(&bytes.to_le_bytes()).map_err(io_error)?;
    }
    archive.as_file().sync_all().map_err(io_error)?;
    let manifest = verify(archive.path(), cancel, progress)?;
    cancelled(cancel)?;
    archive
        .persist_noclobber(output)
        .map_err(|error| io_error(error.error))?;
    Ok(manifest)
}

pub fn verify(path: &Path, cancel: &AtomicBool, progress: impl Fn(Progress)) -> Result<Manifest> {
    let mut archive = Archive::open(path)?;
    archive.check(None, None, cancel, &progress)?;
    Ok(archive.manifest)
}

pub fn extract(
    path: &Path,
    parent: &Path,
    selected: Option<u16>,
    cancel: &AtomicBool,
    progress: impl Fn(Progress),
) -> Result<PathBuf> {
    let mut archive = Archive::open(path)?;
    let stem = path
        .file_stem()
        .ok_or("Archive has no filename")?
        .to_string_lossy();
    let suffix = selected.map_or_else(|| "discs".into(), |number| format!("Disc {number}"));
    let destination = parent.join(format!("{stem} - {suffix}"));
    if destination.exists() {
        return Err(format!(
            "Extraction folder already exists: {}",
            destination.display()
        ));
    }
    let workspace = tempfile::tempdir_in(parent).map_err(io_error)?;
    let staged = workspace.path().join("restored");
    fs::create_dir(&staged).map_err(io_error)?;
    archive.check(Some(&staged), selected, cancel, &progress)?;
    if selected.is_none() {
        fs::write(staged.join("Collection.2rt"), &archive.certificate).map_err(io_error)?;
    }
    cancelled(cancel)?;
    fs::rename(&staged, &destination).map_err(io_error)?;
    Ok(destination)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_a_signed_manifest_for_loose_discs_without_changing_them() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let mut paths = Vec::new();
        let cue_text = b"FILE data.bin BINARY\n TRACK 01 MODE2/2352\n INDEX 01 00:00:00\n";
        for n in 1..=2 {
            let folder = root.join(format!("Disc {n}"));
            fs::create_dir(&folder).unwrap();
            let cue = folder.join("game.cue");
            fs::write(&cue, cue_text).unwrap();
            fs::write(folder.join("data.bin"), vec![n; 2352]).unwrap();
            paths.push(cue);
        }
        fs::write(root.join("Disc 1/game.sbi"), b"SBI\0").unwrap();
        let seed = root.join("key");
        fs::write(&seed, "01".repeat(32)).unwrap();
        let output = root.join("Game.2rt");
        let cancel = AtomicBool::new(false);
        let manifest =
            export_manifest(&paths, &output, "Game".into(), Some(&seed), &cancel, |_| {}).unwrap();
        assert_eq!(manifest.signature, "untrusted");
        assert_eq!(manifest.discs[0].files[0].path, "Disc 1/game.cue");
        assert_eq!(manifest.discs[0].files[2].path, "Disc 1/game.sbi");
        assert_eq!(manifest.discs[1].files[1].path, "Disc 2/data.bin");
        for entry in manifest.discs.iter().flat_map(|disc| &disc.files) {
            let file = fs::read(root.join(&entry.path)).unwrap();
            assert_eq!(entry.bytes, file.len() as u64);
            assert_eq!(entry.sha256, hex::encode(Sha256::digest(file)));
        }
        assert_eq!(fs::read(&paths[0]).unwrap(), cue_text);
        assert!(export_manifest(&paths, &output, "Game".into(), None, &cancel, |_| {}).is_err());
        let outside = root.join("Disc 1/Wrong.2rt");
        assert!(export_manifest(&paths, &outside, "Game".into(), None, &cancel, |_| {}).is_err());
        assert!(!outside.exists());
    }

    #[test]
    fn keeps_confirmed_disc_four_when_the_other_disc_needs_manual_order() {
        assert_eq!(archive_disc_numbers([None, Some(4)]), [1, 4]);
        assert_eq!(archive_disc_numbers([Some(4), None, Some(3)]), [4, 1, 3]);
    }

    #[test]
    fn signed_collection_round_trips_and_rejects_tampering() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        let mut sources = Vec::new();
        let cue = b"FILE \"data.bin\" BINARY\r\nTRACK 01 MODE2/2352\r\nINDEX 01 00:00:00\r\n";
        for number in 1..=2 {
            let folder = root.join(format!("source {number}"));
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("data.bin"), vec![number; 2352 * 40]).unwrap();
            let path = folder.join("Game.cue");
            fs::write(&path, cue).unwrap();
            sources.push(path);
        }
        let key = root.join("signing.txt");
        fs::write(&key, "01".repeat(32)).unwrap();
        let archive = root.join("Game.ps1z");
        let cancel = AtomicBool::new(false);
        let manifest = compress(
            &sources,
            &archive,
            "Game".into(),
            Some(&key),
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(manifest.signature, "untrusted");
        assert_eq!(
            verify(&archive, &cancel, |_| {}).unwrap().revision,
            manifest.revision
        );
        let selected = extract(&archive, root, Some(2), &cancel, |_| {}).unwrap();
        assert!(!selected.join("Disc 1").exists());
        assert_eq!(
            fs::read(selected.join("Disc 2/data.bin")).unwrap(),
            vec![2; 2352 * 40]
        );
        let restored = extract(&archive, root, None, &cancel, |_| {}).unwrap();
        assert_eq!(fs::read(restored.join("Disc 1/Game.cue")).unwrap(), cue);
        assert_eq!(
            fs::read(restored.join("Disc 1/data.bin")).unwrap(),
            vec![1; 2352 * 40]
        );
        let certificate = fs::read(restored.join("Collection.2rt")).unwrap();
        assert_eq!(
            two_rt::decode(&certificate).unwrap().revision,
            manifest.revision
        );
        assert!(extract(&archive, root, None, &cancel, |_| {}).is_err());
        let mut bytes = fs::read(&archive).unwrap();
        bytes[40] ^= 1;
        fs::write(&archive, &bytes).unwrap();
        assert!(verify(&archive, &cancel, |_| {}).is_err());
        let last = bytes.last_mut().unwrap();
        *last ^= 1;
        fs::write(&archive, bytes).unwrap();
        assert!(inspect(&archive).is_err());
    }
}
