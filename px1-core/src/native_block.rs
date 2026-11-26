use std::io::{self, Read};

pub const LIMIT: usize = 1024 * 1024;

pub fn integer(out: &mut Vec<u8>, mut value: u64) {
    while value >= 128 {
        out.push(value as u8 | 128);
        value >>= 7;
    }
    out.push(value as u8);
}

pub fn read_integer(input: &mut &[u8]) -> io::Result<u64> {
    let mut value = 0;
    for shift in (0..=63).step_by(7) {
        let mut byte = [0];
        input.read_exact(&mut byte)?;
        let part = byte[0] & 127;
        if shift == 63 && part > 1 || shift > 0 && byte[0] == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid variable integer",
            ));
        }
        value |= u64::from(part) << shift;
        if byte[0] < 128 {
            return Ok(value);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "Variable integer overflow",
    ))
}

fn token(out: &mut Vec<u8>, opcode: u8, len: usize) {
    out.push(opcode);
    integer(out, len as u64);
}

pub fn encode(raw: &[u8]) -> Vec<u8> {
    let mut out = vec![1];
    let mut table = vec![usize::MAX; 65536];
    let mut literal = 0;
    let mut at = 0;
    while at + 4 <= raw.len() {
        let word = u32::from_le_bytes(raw[at..at + 4].try_into().unwrap());
        let bucket = (word.wrapping_mul(0x9e3779b1) >> 16) as usize;
        let previous = std::mem::replace(&mut table[bucket], at);
        let run = if raw[at..at + 4].iter().all(|&byte| byte == raw[at]) {
            raw[at..]
                .iter()
                .take_while(|&&byte| byte == raw[at])
                .count()
        } else {
            0
        };
        let matched = if previous != usize::MAX && raw[previous..previous + 4] == raw[at..at + 4] {
            raw[previous..]
                .iter()
                .zip(&raw[at..])
                .take_while(|(a, b)| a == b)
                .count()
        } else {
            0
        };
        if run < 5 && matched < 8 {
            at += 1;
            continue;
        }
        if literal < at {
            token(&mut out, 0, at - literal);
            out.extend_from_slice(&raw[literal..at]);
        }
        if run >= 5 && run >= matched {
            token(&mut out, if raw[at] == 0 { 2 } else { 1 }, run);
            if raw[at] != 0 {
                out.push(raw[at]);
            }
            at += run;
        } else {
            token(&mut out, 3, matched);
            integer(&mut out, (at - previous) as u64);
            at += matched;
        }
        literal = at;
    }
    if literal < raw.len() {
        token(&mut out, 0, raw.len() - literal);
        out.extend_from_slice(&raw[literal..]);
    }
    out
}

pub fn decode(mut input: &[u8], size: usize) -> Result<Vec<u8>, String> {
    if size > LIMIT || input.first() != Some(&1) {
        return Err("Unsupported native block version or size".into());
    }
    input = &input[1..];
    let mut out = Vec::with_capacity(size);
    while out.len() < size {
        let (&opcode, rest) = input.split_first().ok_or("Missing block token")?;
        input = rest;
        let len = read_integer(&mut input).map_err(|e| e.to_string())?;
        if len == 0 || len > (size - out.len()) as u64 {
            return Err("Block token length exceeds output".into());
        }
        let len = len as usize;
        match opcode {
            0 => {
                let data = input.get(..len).ok_or("Truncated literal")?;
                out.extend_from_slice(data);
                input = &input[len..];
            }
            1 | 2 => {
                let byte = if opcode == 1 {
                    let (&byte, rest) = input.split_first().ok_or("Missing run byte")?;
                    input = rest;
                    byte
                } else {
                    0
                };
                out.resize(out.len() + len, byte);
            }
            3 => {
                let distance = read_integer(&mut input).map_err(|e| e.to_string())?;
                if distance == 0 || distance > out.len() as u64 {
                    return Err("Invalid backward distance".into());
                }
                for _ in 0..len {
                    out.push(out[out.len() - distance as usize]);
                }
            }
            _ => return Err("Unknown native block opcode".into()),
        }
    }
    if !input.is_empty() {
        return Err("Trailing bytes in native block".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_literals_runs_patterns_and_empty() {
        let mut seed = 17u32;
        let random: Vec<u8> = (0..LIMIT)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as u8
            })
            .collect();
        for bytes in [
            vec![],
            vec![0; LIMIT],
            vec![7; LIMIT],
            b"abcd".repeat(20000),
            random,
        ] {
            let coded = encode(&bytes);
            assert_eq!(decode(&coded, bytes.len()).unwrap(), bytes);
            let mut trailing = coded;
            trailing.push(0);
            assert!(decode(&trailing, bytes.len()).is_err());
        }
        assert!(decode(&[1, 3, 8, 1], 8).is_err());
        assert!(decode(&[1, 0, 0x81, 0, 7], 1).is_err());
    }
}
