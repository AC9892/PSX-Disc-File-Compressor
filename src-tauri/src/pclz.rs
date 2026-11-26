use px1_core::{native_block, Progress};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

const MAGIC: &[u8; 8] = b"PCLZ\x01\0\0\0";
const HEADER: u64 = 56;
const MAX_DIRECTORY: u64 = 64 * 1024 * 1024;
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Platform {
    PS1,
    PS2,
    PS3,
}
impl Platform {
    fn folder(self) -> &'static str {
        match self {
            Self::PS1 => "PlayStation",
            Self::PS2 => "PlayStation 2",
            Self::PS3 => "PlayStation 3",
        }
    }
}

#[derive(Deserialize)]
pub struct GameInput {
    pub title: String,
    pub platform: Platform,
    pub discs: Vec<DiscInput>,
}
#[derive(Deserialize)]
pub struct DiscInput {
    pub path: PathBuf,
    pub bin: Option<PathBuf>,
}

impl From<PathBuf> for DiscInput {
    fn from(path: PathBuf) -> Self {
        Self { path, bin: None }
    }
}

struct InputFile {
    path: PathBuf,
    restore_name: String,
}

impl InputFile {
    fn original(path: PathBuf) -> Result<Self> {
        Ok(Self {
            restore_name: filename(&path)?,
            path,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Original {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    pub bytes: u64,
    pub sha256: String,
    pub blocks: Vec<u32>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Disc {
    pub format: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc_number: Option<u32>,
    pub files: Vec<Original>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Game {
    pub title: String,
    pub platform: Platform,
    pub discs: Vec<Disc>,
}
#[derive(Debug, Serialize, Deserialize)]
struct Block {
    offset: u64,
    encoded: u32,
    raw: u32,
    codec: u8,
    sha256: String,
}
#[derive(Debug, Serialize, Deserialize)]
struct Directory {
    name: String,
    platforms: Vec<Platform>,
    games: Vec<Game>,
    blocks: Vec<Block>,
}
#[derive(Serialize)]
pub struct Info {
    pub name: String,
    pub id: String,
    pub games: Vec<Game>,
    pub original_bytes: u64,
    pub archive_bytes: u64,
    pub deduplicated_bytes: u64,
    pub codecs: Vec<u8>,
}
#[derive(Default, Deserialize)]
pub struct Selection {
    pub platform: Option<Platform>,
    pub game: Option<usize>,
    pub disc: Option<usize>,
    pub file: Option<usize>,
}
#[derive(Serialize)]
pub struct Restored {
    pub files: usize,
    pub folder: Option<PathBuf>,
}
struct Archive {
    file: File,
    directory: Directory,
    id: String,
    size: u64,
}

fn error(e: std::io::Error) -> String {
    e.to_string()
}
fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
fn valid_sha(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn cancel_check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err("Operation cancelled".into())
    } else {
        Ok(())
    }
}
fn safe_name(name: &str) -> Result<()> {
    crate::two_rt::validate_path(name)?;
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|tail| {
            matches!(tail, "¹" | "²" | "³")
                || tail.len() == 1 && tail.as_bytes()[0].is_ascii_digit()
        })
    });
    if name.contains('/')
        || name.len() > 255
        || device
        || matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
    {
        return Err("Unsafe original filename".into());
    }
    Ok(())
}
fn valid_title(title: &str) -> bool {
    !title.trim().is_empty() && title.len() <= 500 && !title.chars().any(char::is_control)
}

fn inputs(
    path: &Path,
    platform: Platform,
    bin: Option<&Path>,
) -> Result<(&'static str, Vec<InputFile>)> {
    let ext = path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if bin.is_some() && (ext != "cue" || platform == Platform::PS3) {
        return Err("A replacement BIN requires a PS1 or PS2 CUE".into());
    }
    if matches!(platform, Platform::PS2 | Platform::PS3) && bin.is_none() {
        let iso = match ext.as_str() {
            "cue" if platform == Platform::PS3 => crate::ps3::cue_iso_reference(path)?,
            "cue" => crate::ps3::cue_iso_reference(path).ok().flatten(),
            "iso" => Some(path.to_path_buf()),
            _ => None,
        };
        if let Some(iso) = iso {
            if platform == Platform::PS3 {
                crate::ps3::inspect(&iso)?;
            } else if crate::ps2::inspect(&iso, None)?.platform != "PlayStation 2" {
                return Err("ISO belongs to a different platform".into());
            }
            let mut files = Vec::new();
            if ext == "cue" {
                files.push(InputFile::original(path.to_path_buf())?);
            }
            files.push(InputFile::original(iso)?);
            return Ok((if ext == "cue" { "ISO/CUE" } else { "ISO" }, files));
        }
        if platform == Platform::PS3 {
            return Err("PS3 requires ISO or ISO-backed CUE".into());
        }
    }
    if ext == "cue" {
        let layout = px1_core::cue::parse_layout(path, bin)?;
        let (data_file, start) = layout.data_track;
        let detected = px1_core::metadata::detect(&layout.files[data_file].1, start);
        if detected
            .platform
            .is_some_and(|name| name != platform.folder())
        {
            return Err("CUE belongs to a different platform".into());
        }
        let mut files = vec![InputFile::original(path.to_path_buf())?];
        for (restore_name, path) in layout.files {
            let bytes = fs::metadata(&path).map_err(error)?.len();
            if bytes == 0 || bytes % 2352 != 0 {
                return Err("BIN is not whole 2352-byte sectors".into());
            }
            safe_name(&restore_name)?;
            files.push(InputFile { path, restore_name });
        }
        return Ok(("BIN/CUE", files));
    }
    Err("Unsupported input for the selected platform".into())
}

fn extension(path: &Path) -> &str {
    path.extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
}

fn companion_cue(image: &Path) -> Result<Option<PathBuf>> {
    let iso = extension(image).eq_ignore_ascii_case("iso");
    let target = image.canonicalize().map_err(error)?;
    let folder = image
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut matches = Vec::new();
    for entry in fs::read_dir(folder).map_err(error)? {
        let path = entry.map_err(error)?.path();
        if !extension(&path).eq_ignore_ascii_case("cue") || !path.is_file() {
            continue;
        }
        let referenced = if iso {
            crate::ps3::cue_iso_reference(&path).ok().flatten()
        } else {
            px1_core::cue::parse_layout(&path, None)
                .ok()
                .and_then(|layout| {
                    layout.files.into_iter().find_map(|(_, path)| {
                        (path.canonicalize().ok().as_ref() == Some(&target)).then_some(path)
                    })
                })
        };
        if referenced
            .and_then(|path| path.canonicalize().ok())
            .as_ref()
            == Some(&target)
        {
            matches.push(path);
        }
    }
    match matches.len() {
        0 => Ok(None),
        1 => Ok(matches.pop()),
        _ => {
            Err("Multiple CUE files reference this image. Select the intended CUE manually.".into())
        }
    }
}

#[derive(Serialize)]
pub struct InputInfo {
    path: PathBuf,
    media_path: PathBuf,
    identity: PathBuf,
    platform: Platform,
    format: String,
    title: Option<String>,
    serial: Option<String>,
    disc_number: Option<u32>,
    files: Vec<(String, u64)>,
}
pub fn inspect_input(path: &Path, bin: Option<&Path>) -> Result<InputInfo> {
    let is_bin = extension(path).eq_ignore_ascii_case("bin");
    let is_iso = extension(path).eq_ignore_ascii_case("iso");
    let companion = if bin.is_none() && (is_iso || is_bin) {
        companion_cue(path)?
    } else {
        None
    };
    if is_bin && companion.is_none() {
        return Err("No matching CUE in the same folder. Select a CUE manually.".into());
    }
    let path = companion.as_deref().unwrap_or(path);
    let iso = if extension(path).eq_ignore_ascii_case("cue") && bin.is_none() {
        crate::ps3::cue_iso_reference(path).ok().flatten()
    } else {
        None
    };
    let source = iso.as_deref().unwrap_or(path);
    let (platform, title, serial, disc_number) =
        if extension(source).eq_ignore_ascii_case("iso") && crate::ps3::is_ps3_iso(source)? {
            let info = crate::ps3::inspect(source)?;
            (Platform::PS3, info.title, info.title_id, None)
        } else if extension(source).eq_ignore_ascii_case("cue") {
            let layout = px1_core::cue::parse_layout(source, bin)?;
            let (index, start) = layout.data_track;
            let metadata = px1_core::metadata::detect(&layout.files[index].1, start);
            if metadata.platform.as_deref() == Some("PlayStation 2") {
                let title = metadata
                    .serial
                    .as_deref()
                    .and_then(crate::disc_database::ps2_title);
                (Platform::PS2, title, metadata.serial, None)
            } else {
                let identification =
                    crate::disc_database::identify(&layout, &metadata, &AtomicBool::new(false))?;
                (
                    Platform::PS1,
                    identification.title,
                    identification.serial,
                    identification.disc_number,
                )
            }
        } else {
            let info = crate::ps2::inspect(source, bin)?;
            if info.platform != "PlayStation 2" {
                return Err("Select a supported PlayStation CUE or identified PS2/PS3 ISO".into());
            }
            (Platform::PS2, info.title, info.serial, None)
        };
    let (format, paths) = inputs(path, platform, bin)?;
    let files = paths
        .iter()
        .map(|file| {
            Ok((
                file.restore_name.clone(),
                fs::metadata(&file.path).map_err(error)?.len(),
            ))
        })
        .collect::<Result<_>>()?;
    let media = &paths.last().ok_or("Disc has no media files")?.path;
    Ok(InputInfo {
        path: path.to_path_buf(),
        media_path: media.clone(),
        identity: media.canonicalize().map_err(error)?,
        platform,
        format: format.into(),
        title,
        serial,
        disc_number,
        files,
    })
}

fn filename(path: &Path) -> Result<String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Invalid source filename")?;
    safe_name(name)?;
    Ok(name.into())
}

fn read_block(file: &mut File, block: &Block) -> Result<Vec<u8>> {
    file.seek(SeekFrom::Start(block.offset)).map_err(error)?;
    let mut bytes = vec![0; block.encoded as usize];
    file.read_exact(&mut bytes).map_err(error)?;
    let raw = match block.codec {
        0 => bytes,
        1 => native_block::decode(&bytes, block.raw as usize)?,
        2 => zstd::bulk::decompress(&bytes, block.raw as usize).map_err(error)?,
        _ => return Err("Unsupported block codec".into()),
    };
    if raw.len() != block.raw as usize || sha(&raw) != block.sha256 {
        return Err("Block SHA-256 mismatch".into());
    }
    Ok(raw)
}

fn measure(stage: &str, done: u64, total: u64, start: Instant, progress: &impl Fn(Progress)) {
    progress(Progress {
        stage: stage.into(),
        done,
        total,
        bytes_written: 0,
        elapsed_seconds: start.elapsed().as_secs(),
    });
}

pub fn compress(
    name: String,
    games: Vec<GameInput>,
    output: &Path,
    cancel: &AtomicBool,
    progress: impl Fn(Progress),
) -> Result<Info> {
    if !valid_title(&name) || games.is_empty() || games.len() > 4096 {
        return Err("Enter a collection name and select 1 to 4096 games".into());
    }
    if output.exists() {
        return Err("Output already exists".into());
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(error)?;
    let file = temp.as_file_mut();
    file.write_all(&[0; HEADER as usize]).map_err(error)?;
    let mut directory = Directory {
        name,
        platforms: [Platform::PS1, Platform::PS2, Platform::PS3]
            .into_iter()
            .filter(|platform| games.iter().any(|game| game.platform == *platform))
            .collect(),
        games: Vec::new(),
        blocks: Vec::new(),
    };
    let mut candidates: HashMap<[u8; 32], Vec<u32>> = HashMap::new();
    let mut end = HEADER;
    let mut raw = vec![0; native_block::LIMIT];
    let start = Instant::now();
    let mut completed = 0;
    let total = games.iter().map(|game| game.discs.len() as u64).sum();
    if total > 16384 {
        return Err("Too many discs".into());
    }
    for game in games {
        if !valid_title(&game.title) || game.discs.is_empty() {
            return Err("Every game needs a title and at least one disc".into());
        }
        let mut entry = Game {
            title: game.title,
            platform: game.platform,
            discs: Vec::new(),
        };
        for input in game.discs {
            cancel_check(cancel)?;
            let (format, paths) = inputs(&input.path, game.platform, input.bin.as_deref())?;
            let identification = (game.platform == Platform::PS1)
                .then(|| {
                    crate::disc_database::identify_disc(&input.path, input.bin.as_deref(), cancel)
                })
                .transpose()?;
            let mut disc = Disc {
                format: format.into(),
                serial: identification
                    .as_ref()
                    .and_then(|identity| identity.serial.clone()),
                disc_number: identification.and_then(|identity| identity.disc_number),
                files: Vec::new(),
            };
            for input in paths {
                let mut source = File::open(&input.path).map_err(error)?;
                let source_name = filename(&input.path)?;
                let mut original = Original {
                    source_name: (source_name != input.restore_name).then_some(source_name),
                    name: input.restore_name,
                    bytes: source.metadata().map_err(error)?.len(),
                    sha256: String::new(),
                    blocks: Vec::new(),
                };
                let mut remaining = original.bytes;
                let mut digest = Sha256::new();
                let mut last = Instant::now();
                while remaining != 0 {
                    cancel_check(cancel)?;
                    let count = remaining.min(raw.len() as u64) as usize;
                    let data = &mut raw[..count];
                    source.read_exact(data).map_err(error)?;
                    digest.update(&*data);
                    let key: [u8; 32] = Sha256::digest(&*data).into();
                    let mut found = None;
                    if let Some(ids) = candidates.get(&key) {
                        for &id in ids {
                            if read_block(file, &directory.blocks[id as usize])? == data {
                                found = Some(id);
                                break;
                            }
                        }
                    }
                    let id = if let Some(id) = found {
                        id
                    } else {
                        if directory.blocks.len() >= 500_000 {
                            return Err("Collection block-index limit reached".into());
                        }
                        let native = native_block::encode(data);
                        let zstd = zstd::bulk::compress(data, 6).map_err(error)?;
                        let (codec, bytes) =
                            if native.len() < data.len() && native.len() <= zstd.len() {
                                (1, native.as_slice())
                            } else if zstd.len() < data.len() {
                                (2, zstd.as_slice())
                            } else {
                                (0, &*data)
                            };
                        let id = directory.blocks.len() as u32;
                        file.seek(SeekFrom::Start(end)).map_err(error)?;
                        file.write_all(bytes).map_err(error)?;
                        directory.blocks.push(Block {
                            offset: end,
                            encoded: bytes.len() as u32,
                            raw: count as u32,
                            codec,
                            sha256: hex::encode(key),
                        });
                        end += bytes.len() as u64;
                        candidates.entry(key).or_default().push(id);
                        id
                    };
                    original.blocks.push(id);
                    remaining -= count as u64;
                    if last.elapsed().as_millis() >= 150 {
                        measure(
                            "Compressing collection file",
                            original.bytes - remaining,
                            original.bytes,
                            start,
                            &progress,
                        );
                        last = Instant::now();
                    }
                }
                if source.read(&mut [0]).map_err(error)? != 0 {
                    return Err("Source grew during compression".into());
                }
                let original_hash = digest.finalize();
                source.rewind().map_err(error)?;
                let mut confirmed = Sha256::new();
                let mut confirmed_bytes = 0;
                loop {
                    cancel_check(cancel)?;
                    let count = source.read(&mut raw).map_err(error)?;
                    if count == 0 {
                        break;
                    }
                    confirmed_bytes += count as u64;
                    confirmed.update(&raw[..count]);
                }
                if confirmed_bytes != original.bytes || confirmed.finalize() != original_hash {
                    return Err(format!(
                        "Source changed during compression: {}",
                        original.name
                    ));
                }
                original.sha256 = hex::encode(original_hash);
                disc.files.push(original);
            }
            entry.discs.push(disc);
            completed += 1;
            measure(
                "Compressing collection discs",
                completed,
                total,
                start,
                &progress,
            );
        }
        directory.games.push(entry);
    }
    validate(&directory, end)?;
    let data = serde_json::to_vec(&directory).map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX_DIRECTORY {
        return Err("Collection directory exceeds 64 MiB".into());
    }
    file.seek(SeekFrom::Start(end)).map_err(error)?;
    file.write_all(&data).map_err(error)?;
    file.rewind().map_err(error)?;
    file.write_all(MAGIC).map_err(error)?;
    file.write_all(&end.to_le_bytes()).map_err(error)?;
    file.write_all(&(data.len() as u64).to_le_bytes())
        .map_err(error)?;
    file.write_all(&Sha256::digest(&data)).map_err(error)?;
    file.sync_all().map_err(error)?;
    let info = inspect(temp.path())?;
    process(temp.path(), Selection::default(), None, cancel, progress)?;
    cancel_check(cancel)?;
    temp.persist_noclobber(output).map_err(|e| error(e.error))?;
    Ok(info)
}

fn validate(directory: &Directory, end: u64) -> Result<()> {
    if !valid_title(&directory.name)
        || !(1..=4096).contains(&directory.games.len())
        || directory.blocks.len() > 500_000
    {
        return Err("Invalid directory counts or name".into());
    }
    let expected = [Platform::PS1, Platform::PS2, Platform::PS3]
        .into_iter()
        .filter(|platform| {
            directory
                .games
                .iter()
                .any(|game| game.platform == *platform)
        })
        .collect::<Vec<_>>();
    if directory.platforms != expected {
        return Err("Platform table does not match the game records".into());
    }
    let mut cursor = HEADER;
    for block in &directory.blocks {
        if cursor != block.offset
            || block.raw == 0
            || block.raw as usize > native_block::LIMIT
            || block.encoded == 0
            || block.encoded > block.raw
            || block.codec > 2
            || (block.codec == 0 && block.encoded != block.raw)
            || !valid_sha(&block.sha256)
        {
            return Err("Invalid compression block index".into());
        }
        cursor = cursor
            .checked_add(u64::from(block.encoded))
            .ok_or("Block offset overflow")?;
    }
    if cursor != end {
        return Err("Block index does not cover payload".into());
    }
    let mut used = vec![false; directory.blocks.len()];
    let mut discs = 0usize;
    let mut original_size = 0u64;
    for game in &directory.games {
        discs += game.discs.len();
        if !valid_title(&game.title) || game.discs.is_empty() || discs > 16384 {
            return Err("Invalid game or disc count".into());
        }
        for disc in &game.discs {
            let extensions: &[&str] = match (game.platform, disc.format.as_str()) {
                (Platform::PS1 | Platform::PS2, "BIN/CUE") => &["cue", ""],
                (Platform::PS2 | Platform::PS3, "ISO") => &["iso"],
                (Platform::PS2 | Platform::PS3, "ISO/CUE") => &["cue", "iso"],
                _ => return Err("Invalid disc format".into()),
            };
            if (disc.format == "BIN/CUE" && !(2..=100).contains(&disc.files.len()))
                || (disc.format != "BIN/CUE" && disc.files.len() != extensions.len())
            {
                return Err("Invalid original file table".into());
            }
            let mut names = HashSet::new();
            for (index, original) in disc.files.iter().enumerate() {
                let ext = extensions.get(index).unwrap_or(&"");
                safe_name(&original.name)?;
                if let Some(source_name) = &original.source_name {
                    safe_name(source_name)?;
                }
                if !names.insert(original.name.to_lowercase())
                    || !valid_sha(&original.sha256)
                    || (!ext.is_empty()
                        && !Path::new(&original.name)
                            .extension()
                            .is_some_and(|x| x.eq_ignore_ascii_case(ext)))
                {
                    return Err("Invalid original file record".into());
                }
                let mut size = 0u64;
                for (i, &id) in original.blocks.iter().enumerate() {
                    let id = id as usize;
                    let block = directory
                        .blocks
                        .get(id)
                        .ok_or("Invalid shared block reference")?;
                    if i + 1 != original.blocks.len() && block.raw as usize != native_block::LIMIT {
                        return Err("Short block before end of file".into());
                    }
                    size += u64::from(block.raw);
                    used[id] = true;
                }
                if size != original.bytes {
                    return Err("Original size does not match block references".into());
                }
                original_size = original_size
                    .checked_add(size)
                    .ok_or("Collection size overflow")?;
            }
        }
    }
    if used.contains(&false) {
        return Err("Unreferenced block in collection".into());
    }
    Ok(())
}

impl Archive {
    fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path).map_err(error)?;
        let size = file.metadata().map_err(error)?.len();
        let mut header = [0; HEADER as usize];
        file.read_exact(&mut header).map_err(error)?;
        if &header[..8] != MAGIC {
            return Err("Invalid PCLZ magic or unsupported version".into());
        }
        let offset = u64::from_le_bytes(header[8..16].try_into().unwrap());
        let length = u64::from_le_bytes(header[16..24].try_into().unwrap());
        if offset < HEADER || length > MAX_DIRECTORY || offset.checked_add(length) != Some(size) {
            return Err("Invalid PCLZ directory bounds".into());
        }
        file.seek(SeekFrom::Start(offset)).map_err(error)?;
        let mut data = vec![0; length as usize];
        file.read_exact(&mut data).map_err(error)?;
        if Sha256::digest(&data)[..] != header[24..] {
            return Err("PCLZ directory SHA-256 mismatch".into());
        }
        let directory = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
        validate(&directory, offset)?;
        Ok(Self {
            file,
            directory,
            id: hex::encode(&header[24..]),
            size,
        })
    }
}

pub fn inspect(path: &Path) -> Result<Info> {
    let archive = Archive::open(path)?;
    let directory = archive.directory;
    let original_bytes = directory
        .games
        .iter()
        .flat_map(|g| &g.discs)
        .flat_map(|d| &d.files)
        .map(|f| f.bytes)
        .sum::<u64>();
    let unique = directory
        .blocks
        .iter()
        .map(|b| u64::from(b.raw))
        .sum::<u64>();
    let codecs = (0..=2)
        .filter(|id| directory.blocks.iter().any(|b| b.codec == *id))
        .collect();
    Ok(Info {
        name: directory.name,
        id: archive.id,
        games: directory.games,
        original_bytes,
        archive_bytes: archive.size,
        deduplicated_bytes: original_bytes - unique,
        codecs,
    })
}

pub fn process(
    path: &Path,
    selected: Selection,
    parent: Option<&Path>,
    cancel: &AtomicBool,
    progress: impl Fn(Progress),
) -> Result<Restored> {
    let mut archive = Archive::open(path)?;
    if selected.disc.is_some() && selected.game.is_none()
        || selected.file.is_some() && selected.disc.is_none()
    {
        return Err("Select the parent game and disc first".into());
    }
    let mut files = Vec::new();
    for (g, game) in archive.directory.games.iter().enumerate() {
        if selected.platform.is_some_and(|p| p != game.platform)
            || selected.game.is_some_and(|id| id != g)
        {
            continue;
        }
        for (d, disc) in game.discs.iter().enumerate() {
            if selected.disc.is_some_and(|id| id != d) {
                continue;
            }
            for (f, original) in disc.files.iter().enumerate() {
                if selected.file.is_some_and(|id| id != f) {
                    continue;
                }
                files.push((game.platform, g, d, original));
            }
        }
    }
    if files.is_empty() {
        return Err("Selection does not exist".into());
    }
    let workspace = parent
        .map(tempfile::tempdir_in)
        .transpose()
        .map_err(error)?;
    let staged = workspace.as_ref().map(|w| w.path().join("restored"));
    let start = Instant::now();
    for (index, &(platform, g, d, original)) in files.iter().enumerate() {
        cancel_check(cancel)?;
        let mut output = if let Some(root) = &staged {
            let folder = root
                .join(platform.folder())
                .join(format!("Game {}", g + 1))
                .join(format!("Disc {}", d + 1));
            fs::create_dir_all(&folder).map_err(error)?;
            Some(
                File::options()
                    .write(true)
                    .create_new(true)
                    .open(folder.join(&original.name))
                    .map_err(error)?,
            )
        } else {
            None
        };
        let mut digest = Sha256::new();
        let mut last = Instant::now();
        let mut verified = 0;
        for &id in &original.blocks {
            cancel_check(cancel)?;
            let bytes = read_block(&mut archive.file, &archive.directory.blocks[id as usize])
                .map_err(|e| {
                    format!(
                        "Game {}, disc {}, {}, block {id}: {e}",
                        g + 1,
                        d + 1,
                        original.name
                    )
                })?;
            digest.update(&bytes);
            verified += bytes.len() as u64;
            if last.elapsed().as_millis() >= 150 {
                measure(
                    "Checking collection file",
                    verified,
                    original.bytes,
                    start,
                    &progress,
                );
                last = Instant::now();
            }
            if let Some(file) = &mut output {
                file.write_all(&bytes).map_err(error)?;
            }
        }
        if hex::encode(digest.finalize()) != original.sha256 {
            return Err(format!(
                "Game {}, disc {}, {}: original SHA-256 mismatch",
                g + 1,
                d + 1,
                original.name
            ));
        }
        if let Some(file) = output {
            file.sync_all().map_err(error)?;
        }
        measure(
            "Verifying collection files",
            index as u64 + 1,
            files.len() as u64,
            start,
            &progress,
        );
    }
    cancel_check(cancel)?;
    let folder = if let (Some(root), Some(staged)) = (parent, staged) {
        let stem = path
            .file_stem()
            .and_then(|v| v.to_str())
            .ok_or("Invalid archive filename")?;
        let mut suffix = String::from("restored");
        if let Some(platform) = selected.platform {
            suffix.push_str(&format!(" - {}", platform.folder()));
        }
        if let Some(game) = selected.game {
            suffix.push_str(&format!(" - Game {}", game + 1));
        }
        if let Some(disc) = selected.disc {
            suffix.push_str(&format!(" - Disc {}", disc + 1));
        }
        if let Some(file) = selected.file {
            suffix.push_str(&format!(" - File {}", file + 1));
        }
        let name = format!("{stem} - {suffix}");
        safe_name(&name)?;
        let destination = root.join(name);
        if destination.exists() {
            return Err("Extraction folder already exists".into());
        }
        fs::rename(staged, &destination).map_err(error)?;
        Some(destination)
    } else {
        None
    };
    Ok(Restored {
        files: files.len(),
        folder,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(root: &Path, number: usize, data: &[u8]) -> PathBuf {
        let folder = root.join(format!("source-{number}"));
        fs::create_dir(&folder).unwrap();
        let mut bytes = data.to_vec();
        bytes.resize(bytes.len().div_ceil(2352) * 2352, 0);
        fs::write(folder.join("disc.bin"), bytes).unwrap();
        let path = folder.join("disc.cue");
        fs::write(
            &path,
            b"FILE \"disc.bin\" BINARY\r\n  TRACK 01 MODE2/2352\r\n    INDEX 01 00:00:00\r\n",
        )
        .unwrap();
        path
    }

    #[test]
    fn mix_platforms_and_restore_games_discs_and_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut source = vec![0; 2 * native_block::LIMIT];
        source[2048..2060].copy_from_slice(b"PlayStation3");
        source[16 * 2048..16 * 2048 + 6].copy_from_slice(b"\x01CD001");
        let ps3 = root.join("ps3.iso");
        fs::write(&ps3, &source).unwrap();
        let first = cue(root, 1, &source);
        let second = cue(root, 2, &source);
        let out = root.join("mixed.pclz");
        let cancel = AtomicBool::new(false);
        let info = compress(
            "Mixed library".into(),
            vec![
                GameInput {
                    title: "Two discs".into(),
                    platform: Platform::PS1,
                    discs: vec![first.clone().into(), second.clone().into()],
                },
                GameInput {
                    title: "Another game".into(),
                    platform: Platform::PS3,
                    discs: vec![ps3.clone().into()],
                },
            ],
            &out,
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(info.games[0].discs.len(), 2);
        assert_eq!(
            info.games[0].discs[0].files[1].blocks[..2],
            info.games[1].discs[0].files[0].blocks[..]
        );
        assert!(info.deduplicated_bytes >= 4 * native_block::LIMIT as u64);
        for (scope, count) in [
            (Selection::default(), 5),
            (
                Selection {
                    platform: Some(Platform::PS3),
                    ..Selection::default()
                },
                1,
            ),
            (
                Selection {
                    game: Some(0),
                    ..Selection::default()
                },
                4,
            ),
            (
                Selection {
                    game: Some(0),
                    disc: Some(1),
                    ..Selection::default()
                },
                2,
            ),
            (
                Selection {
                    game: Some(0),
                    disc: Some(1),
                    file: Some(0),
                    ..Selection::default()
                },
                1,
            ),
        ] {
            let result = process(&out, scope, Some(root), &cancel, |_| {}).unwrap();
            assert_eq!(result.files, count);
            let folder = result.folder.unwrap();
            let paths = [
                (first.clone(), "PlayStation/Game 1/Disc 1/disc.cue"),
                (
                    first.with_file_name("disc.bin"),
                    "PlayStation/Game 1/Disc 1/disc.bin",
                ),
                (second.clone(), "PlayStation/Game 1/Disc 2/disc.cue"),
                (
                    second.with_file_name("disc.bin"),
                    "PlayStation/Game 1/Disc 2/disc.bin",
                ),
                (ps3.clone(), "PlayStation 3/Game 2/Disc 1/ps3.iso"),
            ];
            assert_eq!(
                paths
                    .iter()
                    .filter(|(_, name)| folder.join(name).is_file())
                    .count(),
                count
            );
            for (original, relative) in paths {
                let restored = folder.join(relative);
                if restored.is_file() {
                    assert_eq!(fs::read(restored).unwrap(), fs::read(original).unwrap());
                }
            }
        }
        assert!(process(&out, Selection::default(), Some(root), &cancel, |_| {}).is_err());
        let cert = root.join("mixed.2rt.pclz");
        crate::pclz_certificate::write(&out, &cert, 1, None, &cancel, |_| {}).unwrap();
        crate::pclz_certificate::verify(&cert, &out, None, &cancel).unwrap();
        let mut bytes = fs::read(&out).unwrap();
        bytes[HEADER as usize] ^= 1;
        fs::write(&out, &bytes).unwrap();
        assert!(process(&out, Selection::default(), None, &cancel, |_| {}).is_err());
        assert!(crate::pclz_certificate::verify(&cert, &out, None, &cancel).is_err());
        bytes[4] = 99;
        fs::write(&out, &bytes).unwrap();
        assert!(inspect(&out).is_err());
        fs::write(&out, &bytes[..12]).unwrap();
        assert!(inspect(&out).is_err());
    }

    #[test]
    fn multi_bin_collection_and_all_certificate_formats_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let cue = root.join("mix.cue");
        let structure = b"FILE data.bin BINARY\n TRACK 01 MODE2/2352\n INDEX 01 00:00:00\nFILE audio.bin BINARY\n TRACK 02 AUDIO\n INDEX 01 00:00:00\n";
        fs::write(&cue, structure).unwrap();
        fs::write(root.join("data.bin"), vec![3; 2352]).unwrap();
        fs::write(root.join("audio.bin"), vec![17; 2352]).unwrap();
        let cancel = AtomicBool::new(false);
        let output = root.join("mix.pclz");
        compress(
            "Library".into(),
            vec![GameInput {
                title: "Multi-track game".into(),
                platform: Platform::PS1,
                discs: vec![cue.into()],
            }],
            &output,
            &cancel,
            |_| {},
        )
        .unwrap();
        let result = process(&output, Selection::default(), Some(root), &cancel, |_| {}).unwrap();
        assert_eq!(result.files, 3);
        let folder = result.folder.unwrap().join("PlayStation/Game 1/Disc 1");
        assert_eq!(fs::read(folder.join("mix.cue")).unwrap(), structure);
        assert_eq!(fs::read(folder.join("data.bin")).unwrap(), vec![3; 2352]);
        assert_eq!(fs::read(folder.join("audio.bin")).unwrap(), vec![17; 2352]);
        let selected = Selection {
            game: Some(0),
            disc: Some(0),
            file: Some(2),
            ..Selection::default()
        };
        let single = process(&output, selected, Some(root), &cancel, |_| {}).unwrap();
        assert_eq!(single.files, 1);
        let single_folder = single.folder.unwrap().join("PlayStation/Game 1/Disc 1");
        assert_eq!(
            fs::read(single_folder.join("audio.bin")).unwrap(),
            vec![17; 2352]
        );
        assert!(!single_folder.join("mix.cue").exists());
        for (mode, password) in [(0, None), (1, None), (2, Some("local test password"))] {
            let certificate = root.join(format!("mode-{mode}.2rt.pclz"));
            crate::pclz_certificate::write(&output, &certificate, mode, password, &cancel, |_| {})
                .unwrap();
            crate::pclz_certificate::verify(&certificate, &output, password, &cancel).unwrap();
            assert!(!crate::pclz_certificate::view(&certificate, password)
                .unwrap()
                .is_empty());
            if mode == 2 {
                assert!(crate::pclz_certificate::view(&certificate, None).is_err());
                let converted = root.join("converted.2rt.pclz");
                crate::pclz_certificate::convert(&certificate, &converted, true, password, &cancel)
                    .unwrap();
                crate::pclz_certificate::verify(&converted, &output, None, &cancel).unwrap();
            }
        }
    }

    #[test]
    fn rejects_invalid_references_unsafe_names_and_interrupted_jobs() {
        for name in [
            "../evil.bin",
            "x/y",
            "C:\\evil.bin",
            "CON.bin",
            "NUL .bin",
            "bad.",
        ] {
            assert!(safe_name(name).is_err(), "{name}");
        }
        let temp = tempfile::tempdir().unwrap();
        let input = cue(temp.path(), 1, &[0; 2352]);
        let archive = temp.path().join("cancel.pclz");
        let cancel = AtomicBool::new(false);
        let games = || {
            vec![GameInput {
                title: "Game".into(),
                platform: Platform::PS1,
                discs: vec![input.clone().into()],
            }]
        };
        assert!(
            compress("Game".into(), games(), &archive, &cancel, |_| cancel
                .store(true, Ordering::Relaxed))
            .is_err()
        );
        assert!(!archive.exists());
        cancel.store(false, Ordering::Relaxed);
        compress("Game".into(), games(), &archive, &cancel, |_| {}).unwrap();
        let mut index = Archive::open(&archive).unwrap().directory;
        let end =
            index.blocks.last().unwrap().offset + u64::from(index.blocks.last().unwrap().encoded);
        index.games[0].discs[0].files[0].blocks[0] = u32::MAX;
        assert!(validate(&index, end).is_err());
    }

    #[test]
    #[ignore = "requires PCLZ_TEST_PS1/PS2/PS3 and space for a full archive and extraction"]
    fn full_size_mixed_collection_round_trip() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        let archive = root.join("Mixed.pclz");
        let certificate = root.join("Mixed.2rt.pclz");
        let cancel = AtomicBool::new(false);
        let mut originals = Vec::new();
        let mut games = Vec::new();
        for (platform, variable) in [
            (Platform::PS1, "PCLZ_TEST_PS1"),
            (Platform::PS2, "PCLZ_TEST_PS2"),
            (Platform::PS3, "PCLZ_TEST_PS3"),
        ] {
            let path = PathBuf::from(std::env::var_os(variable).expect(variable));
            let bin = (platform == Platform::PS1)
                .then(|| std::env::var_os("PCLZ_TEST_PS1_BIN"))
                .flatten()
                .map(PathBuf::from);
            originals.push((platform, inputs(&path, platform, bin.as_deref()).unwrap().1));
            games.push(GameInput {
                title: format!("{} test dump", platform.folder()),
                platform,
                discs: vec![DiscInput { path, bin }],
            });
        }
        let start = Instant::now();
        let info = compress("Mixed archive".into(), games, &archive, &cancel, |_| {}).unwrap();
        let compression = start.elapsed();
        assert!(info.original_bytes > u32::MAX as u64);
        assert!(info.archive_bytes > u32::MAX as u64);
        let start = Instant::now();
        let restored =
            process(&archive, Selection::default(), Some(root), &cancel, |_| {}).unwrap();
        let extraction = start.elapsed();
        let folder = restored.folder.unwrap();
        let mut a = vec![0; native_block::LIMIT];
        let mut b = vec![0; native_block::LIMIT];
        for (index, (platform, paths)) in originals.into_iter().enumerate() {
            for path in paths {
                let mut expected = File::open(&path.path).unwrap();
                let mut actual = File::open(
                    folder
                        .join(platform.folder())
                        .join(format!("Game {}", index + 1))
                        .join("Disc 1")
                        .join(&path.restore_name),
                )
                .unwrap();
                let mut remaining = expected.metadata().unwrap().len();
                assert_eq!(actual.metadata().unwrap().len(), remaining);
                while remaining > 0 {
                    let count = remaining.min(a.len() as u64) as usize;
                    expected.read_exact(&mut a[..count]).unwrap();
                    actual.read_exact(&mut b[..count]).unwrap();
                    assert!(
                        a[..count] == b[..count],
                        "Restored data differs for {}",
                        path.path.display()
                    );
                    remaining -= count as u64;
                }
            }
        }
        crate::pclz_certificate::write(&archive, &certificate, 1, None, &cancel, |_| {}).unwrap();
        crate::pclz_certificate::verify(&certificate, &archive, None, &cancel).unwrap();
        println!("PCLZ full-size: {} restored files, {} source bytes, {} archive bytes, {} shared bytes, compression + verification {:.2}s, extraction {:.2}s",
            restored.files, info.original_bytes, info.archive_bytes, info.deduplicated_bytes,
            compression.as_secs_f64(), extraction.as_secs_f64());
    }

    #[test]
    fn finds_same_folder_structure_by_reference_and_restores_iso_once() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        let iso = root.join("disc.iso");
        let mut bytes = vec![0; 64 * 2048];
        bytes[2048..2060].copy_from_slice(b"PlayStation3");
        bytes[16 * 2048..16 * 2048 + 6].copy_from_slice(b"\x01CD001");
        fs::write(&iso, &bytes).unwrap();
        let unrelated = root.join("disc.cue");
        fs::write(&unrelated, b"FILE \"other.iso\" BINARY\n").unwrap();
        let sub = root.join("sub");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("nested.cue"), b"FILE \"disc.iso\" BINARY\n").unwrap();
        assert_eq!(inspect_input(&iso, None).unwrap().format, "ISO");
        let structure = root.join("different-name.cue");
        let cue = b"FILE \"disc.iso\" BINARY\n";
        fs::write(&structure, cue).unwrap();
        let from_iso = inspect_input(&iso, None).unwrap();
        let from_cue = inspect_input(&structure, None).unwrap();
        assert_eq!(from_iso.path, structure);
        assert_eq!(from_iso.format, "ISO/CUE");
        assert_eq!(from_iso.identity, from_cue.identity);
        assert_eq!(from_iso.files.len(), 2);
        let output = root.join("collection.pclz");
        let cancel = AtomicBool::new(false);
        let info = compress(
            "Paired".into(),
            vec![GameInput {
                title: "Disc".into(),
                platform: Platform::PS3,
                discs: vec![from_iso.path.into()],
            }],
            &output,
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(info.original_bytes, bytes.len() as u64 + cue.len() as u64);
        let restored = process(&output, Selection::default(), Some(root), &cancel, |_| {})
            .unwrap()
            .folder
            .unwrap()
            .join("PlayStation 3/Game 1/Disc 1");
        assert_eq!(fs::read(restored.join("different-name.cue")).unwrap(), cue);
        assert_eq!(fs::read(restored.join("disc.iso")).unwrap(), bytes);
        fs::write(root.join("alternate.cue"), cue).unwrap();
        assert!(inspect_input(&iso, None)
            .err()
            .unwrap()
            .contains("Multiple CUE"));
        assert!(inspect_input(&structure, None).is_ok());
    }

    #[test]
    fn validates_offsets_beyond_four_gibibytes() {
        let count = 4097u32;
        let len = native_block::LIMIT as u64;
        let digest = "a".repeat(64);
        let index = Directory {
            name: "Large".into(),
            platforms: vec![Platform::PS3],
            games: vec![Game {
                title: "Large game".into(),
                platform: Platform::PS3,
                discs: vec![Disc {
                    format: "ISO".into(),
                    serial: None,
                    disc_number: None,
                    files: vec![Original {
                        name: "large.iso".into(),
                        source_name: None,
                        bytes: len * u64::from(count),
                        sha256: digest.clone(),
                        blocks: (0..count).collect(),
                    }],
                }],
            }],
            blocks: (0..count)
                .map(|id| Block {
                    offset: HEADER + len * u64::from(id),
                    encoded: len as u32,
                    raw: len as u32,
                    codec: 0,
                    sha256: digest.clone(),
                })
                .collect(),
        };
        let end = HEADER + len * u64::from(count);
        assert!(end > u32::MAX as u64);
        validate(&index, end).unwrap();
    }
}
