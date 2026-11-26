use serde::Deserialize;
use sha1::{Digest, Sha1};
use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Deserialize)]
struct Entry {
    name: String,
    console: String,
}

fn database_file(name: &str) -> Option<PathBuf> {
    std::env::current_exe()
        .ok()?
        .ancestors()
        .skip(1)
        .map(|path| path.join("Database").join(name))
        .find(|path| path.is_file())
}

pub fn title_by_id(platform: &str, id: &str) -> Option<String> {
    type GameIds = HashMap<String, HashMap<String, String>>;
    static INDEX: std::sync::OnceLock<Option<GameIds>> = std::sync::OnceLock::new();
    let index = INDEX
        .get_or_init(|| {
            let file = File::open(database_file("game-ids.json")?).ok()?;
            serde_json::from_reader(std::io::BufReader::new(file)).ok()
        })
        .as_ref()?;
    let id = id.trim().to_ascii_uppercase();
    let key = if id.contains('_') {
        id
    } else {
        id.replace('-', "")
    };
    index.get(platform)?.get(&key).cloned()
}

pub fn ps2_title(serial: &str) -> Option<String> {
    if let Some(title) = title_by_id("PlayStation 2", serial) {
        return Some(title);
    }
    let file = File::open(database_file("ps2-serial-titles.json")?).ok()?;
    let titles: HashMap<String, String> =
        serde_json::from_reader(std::io::BufReader::new(file)).ok()?;
    titles.get(serial).cloned()
}

const FFVIII_US: [&str; 4] = ["SLUS-00892", "SLUS-00908", "SLUS-00909", "SLUS-00910"];

#[derive(serde::Serialize)]
pub struct Identification {
    pub title: Option<String>,
    pub serial: Option<String>,
    pub disc_number: Option<u32>,
    pub source: &'static str,
}

fn number(title: &str) -> Option<u32> {
    title
        .split_once("(Disc ")?
        .1
        .split_once(')')?
        .0
        .parse()
        .ok()
}

pub fn serial_title(serial: &str) -> (Option<String>, Option<u32>) {
    if let Some(index) = FFVIII_US.iter().position(|id| *id == serial) {
        return (
            Some(format!("Final Fantasy VIII (USA) (Disc {})", index + 1)),
            Some(index as u32 + 1),
        );
    }
    let title = title_by_id("PlayStation", serial);
    let disc = title.as_deref().and_then(number);
    (title, disc)
}

fn resolve(exact: Option<&str>, boot: Option<&str>) -> Identification {
    let exact_number = exact.and_then(number);
    let hash_serial = exact
        .filter(|name| name.starts_with("Final Fantasy VIII (USA) (Disc "))
        .and(exact_number)
        .and_then(|i| FFVIII_US.get(i.checked_sub(1)? as usize).copied());
    let serial = hash_serial.or(boot);
    let (title, disc) = serial.map(serial_title).unwrap_or_default();
    Identification {
        title: exact.map(str::to_owned).or(title),
        serial: serial.map(str::to_owned),
        disc_number: exact_number.or(disc),
        source: if exact.is_some() {
            "Exact database hash"
        } else if boot.is_some() {
            "SYSTEM.CNF boot serial"
        } else {
            "Manual identification"
        },
    }
}

fn exact_title(
    layout: &px1_core::cue::DiscLayout,
    cancel: &AtomicBool,
) -> Result<Option<&'static str>, String> {
    static INDEX: std::sync::OnceLock<Option<HashMap<String, Entry>>> = std::sync::OnceLock::new();
    let Some(index) = INDEX
        .get_or_init(|| {
            let file = File::open(database_file("game-titles.json")?).ok()?;
            serde_json::from_reader(std::io::BufReader::new(file)).ok()
        })
        .as_ref()
    else {
        return Ok(None);
    };
    let mut files = Vec::new();
    for (_, path) in &layout.files {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        files.push((size, file));
    }
    let mut sizes: Vec<_> = files.iter().map(|(size, _)| *size).collect();
    sizes.sort_unstable();
    if !index.iter().any(|(key, entry)| {
        if entry.console != "PlayStation" {
            return false;
        }
        let mut candidate: Vec<_> = key
            .split('|')
            .filter_map(|part| part.split_once(':')?.0.parse::<u64>().ok())
            .collect();
        candidate.sort_unstable();
        candidate == sizes
    }) {
        return Ok(None);
    }
    let mut bytes = vec![0; 1024 * 1024];
    let mut signatures = Vec::new();
    for (size, mut file) in files {
        let mut hash = Sha1::new();
        let mut read = 0;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Operation cancelled".into());
            }
            let count = file.read(&mut bytes).map_err(|e| e.to_string())?;
            if count == 0 {
                break;
            }
            hash.update(&bytes[..count]);
            read += count as u64;
        }
        if read != size {
            return Err("BIN size changed during identification".into());
        }
        signatures.push(format!("{size}:{}", hex::encode(hash.finalize())));
    }
    signatures.sort_unstable();
    Ok(index
        .get(&signatures.join("|"))
        .filter(|entry| entry.console == "PlayStation")
        .map(|entry| entry.name.as_str()))
}

pub fn identify(
    layout: &px1_core::cue::DiscLayout,
    metadata: &px1_core::metadata::DiscMetadata,
    cancel: &AtomicBool,
) -> Result<Identification, String> {
    Ok(resolve(
        exact_title(layout, cancel)?,
        metadata.serial.as_deref(),
    ))
}

pub fn identify_disc(
    path: &Path,
    bin: Option<&Path>,
    cancel: &AtomicBool,
) -> Result<Identification, String> {
    let layout = px1_core::cue::parse_layout(path, bin)?;
    let (index, start) = layout.data_track;
    identify(
        &layout,
        &px1_core::metadata::detect(&layout.files[index].1, start),
        cancel,
    )
}

pub fn identify_discs(
    paths: &[PathBuf],
    cancel: &AtomicBool,
) -> Result<Vec<Identification>, String> {
    paths
        .iter()
        .map(|path| identify_disc(path, None, cancel))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffviii_disc_four_keeps_its_number_in_ps1z_and_pclz() {
        let workspace = tempfile::tempdir().unwrap();
        let mut cues = Vec::new();
        for (i, boot) in ["UNKNOWN.EXE", "SLUS_009.10"].into_iter().enumerate() {
            let folder = workspace.path().join(i.to_string());
            std::fs::create_dir(&folder).unwrap();
            let cue = folder.join("game.cue");
            std::fs::write(
                &cue,
                b"FILE game.bin BINARY\n TRACK 01 MODE1/2352\n INDEX 01 00:00:00\n",
            )
            .unwrap();
            let mut image = vec![0; 24 * 2352];
            for sector in image.chunks_exact_mut(2352) {
                sector[1..11].fill(0xff);
                sector[15] = 1;
            }
            let mut write = |lba: usize, contents: &[u8]| {
                let start = lba * 2352 + 16;
                image[start..start + contents.len()].copy_from_slice(contents);
            };
            write(0, b"SLUS_008.92 SLUS_009.08 SLUS_009.09 SLUS_009.10");
            let mut descriptor = [0u8; 2048];
            descriptor[..7].copy_from_slice(b"\x01CD001\x01");
            descriptor[156] = 34;
            descriptor[158..162].copy_from_slice(&20u32.to_le_bytes());
            descriptor[166..170].copy_from_slice(&2048u32.to_le_bytes());
            write(16, &descriptor);
            let cnf = format!("BOOT = cdrom:\\{boot};1\r\n");
            let mut entry = [0u8; 46];
            entry[0] = 46;
            entry[2..6].copy_from_slice(&21u32.to_le_bytes());
            entry[10..14].copy_from_slice(&(cnf.len() as u32).to_le_bytes());
            entry[32] = 12;
            entry[33..45].copy_from_slice(b"SYSTEM.CNF;1");
            write(20, &entry);
            write(21, cnf.as_bytes());
            std::fs::write(folder.join("game.bin"), image).unwrap();
            cues.push(cue);
        }
        let cancel = AtomicBool::new(false);
        let identities = identify_discs(&cues, &cancel).unwrap();
        assert_eq!(identities[0].serial, None);
        assert_eq!(identities[1].serial.as_deref(), Some("SLUS-00910"));
        let ps1z = workspace.path().join("game.ps1z");
        let manifest = crate::ps1z::compress(
            &cues,
            &ps1z,
            "Final Fantasy VIII".into(),
            None,
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(
            (manifest.discs[1].number, manifest.discs[1].serial.as_str()),
            (4, "SLUS-00910")
        );
        let input = crate::pclz::GameInput {
            title: "Final Fantasy VIII".into(),
            platform: crate::pclz::Platform::PS1,
            discs: cues.into_iter().map(Into::into).collect(),
        };
        let output = workspace.path().join("game.pclz");
        let collection =
            crate::pclz::compress("Library".into(), vec![input], &output, &cancel, |_| {}).unwrap();
        let disc = &collection.games[0].discs[1];
        assert_eq!(
            (disc.disc_number, disc.serial.as_deref()),
            (Some(4), Some("SLUS-00910"))
        );
    }

    #[test]
    fn ffviii_exact_hash_wins_over_inconsistent_boot_and_all_boot_serials_map() {
        for (i, serial) in FFVIII_US.iter().enumerate() {
            let boot = resolve(None, Some(serial));
            assert_eq!(boot.disc_number, Some(i as u32 + 1));
            assert_eq!(boot.source, "SYSTEM.CNF boot serial");
            let exact = resolve(Some("Final Fantasy VIII (USA) (Disc 4)"), Some(serial));
            assert_eq!(exact.serial.as_deref(), Some("SLUS-00910"));
            assert_eq!(exact.disc_number, Some(4));
            assert_eq!(exact.source, "Exact database hash");
        }
        assert_eq!(resolve(None, None).source, "Manual identification");
    }
}
