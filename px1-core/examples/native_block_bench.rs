use px1_core::native_block::{decode, encode, LIMIT};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    time::{Duration, Instant},
};

#[cfg(windows)]
fn peak_working_set() -> Option<usize> {
    #[repr(C)]
    struct Counters {
        size: u32,
        faults: u32,
        sizes: [usize; 8],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(process: isize, counters: *mut Counters, size: u32) -> i32;
    }
    let size = std::mem::size_of::<Counters>() as u32;
    let mut counters = Counters {
        size,
        faults: 0,
        sizes: [0; 8],
    };
    // The API writes into this correctly sized, live process-counter buffer.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    (ok != 0).then_some(counters.sizes[0])
}

#[cfg(not(windows))]
fn peak_working_set() -> Option<usize> {
    None
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for (index, path) in std::env::args_os().skip(1).enumerate() {
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        let window = length.min(4 * LIMIT as u64);
        let mut raw = vec![0; LIMIT];
        let mut original = 0;
        let mut packed = 0;
        let mut raw_blocks = 0;
        let mut encoding = Duration::ZERO;
        let mut decoding = Duration::ZERO;
        for sample in 0..4 {
            file.seek(SeekFrom::Start((length - window) / 3 * sample))?;
            let mut remaining = window;
            while remaining != 0 {
                let count = remaining.min(LIMIT as u64) as usize;
                let raw = &mut raw[..count];
                file.read_exact(raw)?;
                let start = Instant::now();
                let coded = encode(raw);
                let use_raw = coded.len() >= count;
                encoding += start.elapsed();
                let start = Instant::now();
                let restored = if use_raw {
                    raw.to_vec()
                } else {
                    decode(&coded, count).map_err(io::Error::other)?
                };
                decoding += start.elapsed();
                assert_eq!(restored, raw);
                original += count;
                packed += if use_raw { count } else { coded.len() };
                raw_blocks += usize::from(use_raw);
                remaining -= count as u64;
            }
        }
        let peak = peak_working_set().map_or("unavailable".into(), |bytes| bytes.to_string());
        println!("sample={} bytes={} packed={} ratio={:.2}% encode_ms={:.1} decode_ms={:.1} peak_rss_bytes={} raw_blocks={}",
            index+1, original, packed, packed as f64 * 100.0 / original.max(1) as f64,
            encoding.as_secs_f64()*1000.0, decoding.as_secs_f64()*1000.0, peak, raw_blocks);
    }
    Ok(())
}
