use crate::pclz::{self, Info, Platform};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use px1_core::{
    native_block::{integer, read_integer},
    Progress,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"2RTPCLZ\x01";
const MAX: usize = 64 * 1024 * 1024;
const MAX_RECORDS: usize = 2_000_000;
type Result<T> = std::result::Result<T, String>;
const SYMBOLS: &[(u8, &str, &str)] = &[
    (0xa0, "^^", "boundary"),
    (0xa1, "::", "section"),
    (0xa7, ">>", "assign"),
    (0xa2, "^", "game"),
    (0xa3, "+", "media"),
    (0xa4, "<", "type"),
    (0xad, ">", "type"),
    (0xa5, "~", "metadata"),
    (0xa6, "@", "integrity"),
    (0xa8, "&", "reference"),
    (0xa9, "!", "required"),
    (0xaa, "?", "optional"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Symbol(u8),
    Word(String),
    String(String),
    Integer(u64),
    Bool(bool),
    Null,
    Hash([u8; 32]),
    Platform(u8),
}
type Record = Vec<Token>;
type Certificate = Vec<Record>;

#[derive(Serialize)]
pub struct Highlight {
    text: String,
    class: &'static str,
}
type Lexed = (Certificate, Vec<Highlight>);

fn highlight(output: &mut Vec<Highlight>, text: &str, class: &'static str) {
    if let Some(previous) = output.last_mut().filter(|previous| previous.class == class) {
        previous.text.push_str(text);
        return;
    }
    output.push(Highlight {
        text: text.into(),
        class,
    });
}

fn lex(source: &str) -> Result<Lexed> {
    let mut rows = Vec::new();
    let mut highlights = Vec::new();
    for (line_no, line) in source.lines().enumerate() {
        if line.len() > 4096 || rows.len() >= MAX_RECORDS {
            return Err(format!(
                "Line {}, column 1: Certificate record limit exceeded",
                line_no + 1
            ));
        }
        let mut tokens = Vec::new();
        let mut at = 0;
        while at < line.len() {
            let start = at;
            let rest = &line[at..];
            let bad = |message: &str| {
                format!(
                    "Line {}, column {}: {message}",
                    line_no + 1,
                    line[..start].chars().count() + 1
                )
            };
            if let Some((code, spelling, class)) =
                SYMBOLS.iter().find(|(_, text, _)| rest.starts_with(text))
            {
                tokens.push(Token::Symbol(*code));
                at += spelling.len();
                highlight(&mut highlights, spelling, class);
            } else if let Some(string) = rest.strip_prefix('"') {
                highlight(&mut highlights, "\"", "string");
                let mut chars = string.char_indices();
                let mut value = String::new();
                let mut end = None;
                while let Some((offset, ch)) = chars.next() {
                    match ch {
                        '"' => {
                            end = Some(offset);
                            break;
                        }
                        '\\' => {
                            let (_, escape) = chars
                                .next()
                                .ok_or_else(|| bad("Incomplete string escape"))?;
                            value.push(match escape {
                                'n' => '\n',
                                'r' => '\r',
                                't' => '\t',
                                '"' => '"',
                                '\\' => '\\',
                                _ => return Err(bad("Unknown string escape")),
                            });
                            highlight(
                                &mut highlights,
                                &string[offset..offset + 1 + escape.len_utf8()],
                                "escape",
                            );
                        }
                        ch if !ch.is_control() => {
                            value.push(ch);
                            highlight(
                                &mut highlights,
                                &string[offset..offset + ch.len_utf8()],
                                "string",
                            );
                        }
                        _ => return Err(bad("Control character in string")),
                    }
                }
                at += 2 + end.ok_or_else(|| bad("Unterminated string"))?;
                highlight(&mut highlights, "\"", "string");
                tokens.push(Token::String(value));
            } else if rest.starts_with([' ', '\t']) {
                at += rest
                    .bytes()
                    .take_while(|&b| b == b' ' || b == b'\t')
                    .count();
                highlight(&mut highlights, &line[start..at], "");
            } else {
                let count = rest
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || b"./_-".contains(b))
                    .count();
                if count == 0 {
                    return Err(bad("Unexpected character"));
                }
                let word = &rest[..count];
                let (token, class) = match word {
                    "TRUE" | "FALSE" => (Token::Bool(word == "TRUE"), "boolean"),
                    "NONE" => (Token::Null, "null"),
                    "PS1" | "PS2" | "PS3" => (Token::Platform(word.as_bytes()[2] - b'0'), "type"),
                    _ if word.len() == 64 && word.bytes().all(|b| b.is_ascii_hexdigit()) => (
                        Token::Hash(hex::decode(word).unwrap().try_into().unwrap()),
                        "hash",
                    ),
                    _ if word.bytes().all(|b| b.is_ascii_digit()) => (
                        Token::Integer(word.parse().map_err(|_| bad("Invalid unsigned integer"))?),
                        "integer",
                    ),
                    _ => (Token::Word(word.into()), ""),
                };
                tokens.push(token);
                highlight(&mut highlights, word, class);
                at += count;
            }
        }
        if !tokens.is_empty() {
            rows.push(tokens);
        }
        highlight(&mut highlights, "\n", "");
    }
    Ok((rows, highlights))
}

fn word(value: &str) -> Token {
    Token::Word(value.into())
}
fn sym(value: u8) -> Token {
    Token::Symbol(value)
}
fn fail(row: usize, detail: &str) -> String {
    format!("Record {} (column 1): {detail}", row + 1)
}

fn parse(source: &str) -> Result<Certificate> {
    let (rows, _) = lex(source)?;
    check(&rows).map_err(|message| {
        if let Some((record, detail)) = message
            .strip_prefix("Record ")
            .and_then(|tail| tail.split_once(" (column 1): "))
        {
            if let Ok(record) = record.parse::<usize>() {
                let line = source
                    .lines()
                    .enumerate()
                    .filter(|(_, text)| !text.trim().is_empty())
                    .nth(record.saturating_sub(1))
                    .map_or(source.lines().count(), |(line, _)| line + 1);
                return format!("Line {line}, column 1: {detail}");
            }
        }
        message
    })?;
    Ok(rows)
}

fn check(rows: &Certificate) -> Result<()> {
    let mut at = 0;
    let mut next = || {
        let index = at;
        at += 1;
        rows.get(index)
            .map(Vec::as_slice)
            .ok_or_else(|| fail(index, "Unexpected end of certificate"))
    };
    let boundary = [sym(0xa0), word("2RT.PCLZ"), sym(0xa5), Token::Integer(1)];
    if next()? != boundary || next()? != [sym(0xa1), word("COLLECTION")] {
        return Err(fail(
            0,
            "Invalid certificate header or unsupported language version",
        ));
    }
    let mut count = 0;
    for key in [
        "NAME",
        "ARCHIVE",
        "CREATED",
        "COUNT",
        "ORIGINAL",
        "ARCHIVESIZE",
        "LOCK",
        "ID",
        "SHA256",
    ] {
        let row = next()?;
        let valid = match (key, row) {
            ("LOCK", [Token::Symbol(0xaa), Token::Symbol(0xa5), k, Token::Symbol(0xa7), value]) => {
                k == &word(key) && (*value == Token::Null || *value == word("PASSWORD"))
            }
            ("ID" | "SHA256", [Token::Symbol(0xa6), k, Token::Symbol(0xa7), Token::Hash(_)]) => {
                k == &word(key)
            }
            (
                "NAME" | "ARCHIVE",
                [Token::Symbol(0xa9), Token::Symbol(0xa5), k, Token::Symbol(0xa7), Token::String(value)],
            ) => {
                k == &word(key) && !value.trim().is_empty() && !value.chars().any(char::is_control)
            }
            (
                "CREATED" | "COUNT" | "ORIGINAL" | "ARCHIVESIZE",
                [Token::Symbol(0xa9), Token::Symbol(0xa5), k, Token::Symbol(0xa7), Token::Integer(value)],
            ) => {
                if key == "COUNT" {
                    count = *value;
                }
                k == &word(key)
            }
            _ => false,
        };
        if !valid {
            return Err(format!("Missing or invalid collection property {key}"));
        }
    }
    if !(1..=4096).contains(&count) || next()? != [sym(0xa1), word("MEDIA")] {
        return Err("Invalid game count or missing MEDIA section".into());
    }
    // A record's statement prefix identifies its level; consecutive IDs delimit children.
    let mut at = 12;
    let mut total_discs = 0;
    for game in 1..=count {
        let Some(
            [Token::Symbol(0xa2), Token::Integer(id), Token::Symbol(0xa4), Token::Platform(platform), Token::Symbol(0xad), Token::String(title)],
        ) = rows.get(at).map(Vec::as_slice)
        else {
            return Err(fail(at, "Expected game declaration"));
        };
        if *id != game
            || !(1..=3).contains(platform)
            || title.trim().is_empty()
            || title.chars().any(char::is_control)
        {
            return Err(fail(at, "Invalid game ID, platform or title"));
        }
        at += 1;
        let mut disc = 0;
        while let Some(
            [Token::Symbol(0xa3), Token::Integer(id), Token::Symbol(0xa4), Token::Word(format), Token::Symbol(0xad)],
        ) = rows.get(at).map(Vec::as_slice)
        {
            disc += 1;
            total_discs += 1;
            let files = match (*platform, format.as_str()) {
                (1 | 2, "BIN/CUE") | (2 | 3, "ISO/CUE") => 2,
                (2 | 3, "ISO") => 1,
                _ => return Err(fail(at, "Invalid platform or disc format")),
            };
            if *id != disc || total_discs > 16384 {
                return Err(fail(at, "Invalid disc ID"));
            }
            at += 1;
            let mut file = 1;
            while file <= files
                || (format == "BIN/CUE"
                    && matches!(rows.get(at).map(Vec::as_slice),
                Some([Token::Symbol(0xa3), Token::Integer(_), Token::Symbol(0xa4), tag, Token::Symbol(0xad), Token::String(_)]) if tag == &word("FILE")))
            {
                if file > 100 {
                    return Err(fail(at, "Too many files in disc"));
                }
                let expected = [
                    sym(0xa3),
                    Token::Integer(file),
                    sym(0xa4),
                    word("FILE"),
                    sym(0xad),
                ];
                let row = rows
                    .get(at)
                    .ok_or_else(|| fail(at, "Missing file declaration"))?;
                if !row.starts_with(&expected)
                    || !matches!(&row[5..], [Token::String(name)] if valid_file(name))
                {
                    return Err(fail(at, "Invalid file declaration"));
                }
                if !matches!(rows.get(at+1).map(Vec::as_slice), Some([Token::Symbol(0xa5), key, Token::Symbol(0xa7), Token::Integer(_)]) if key == &word("SIZE"))
                    || !matches!(rows.get(at+2).map(Vec::as_slice), Some([Token::Symbol(0xa6), key, Token::Symbol(0xa7), Token::Hash(_)]) if key == &word("SHA256"))
                {
                    return Err(fail(at + 1, "Expected file size and SHA-256"));
                }
                at += 3;
                if let Some(
                    [Token::Symbol(0xaa), Token::Symbol(0xa5), key, Token::Symbol(0xa7), Token::String(name)],
                ) = rows.get(at).map(Vec::as_slice)
                {
                    if key != &word("SOURCE") || !valid_file(name) {
                        return Err(fail(at, "Invalid original source filename"));
                    }
                    at += 1;
                }
                while let Some([Token::Symbol(0xa8), Token::Integer(reference)]) =
                    rows.get(at).map(Vec::as_slice)
                {
                    if *reference >= 500_000 {
                        return Err(fail(at, "Invalid block reference"));
                    }
                    at += 1;
                }
                file += 1;
            }
        }
        if disc == 0 {
            return Err(fail(at, "Game has no discs"));
        }
    }
    if rows.get(at).map(Vec::as_slice) != Some(&[sym(0xa1), word("VERIFY")])
        || rows.get(at + 1).map(Vec::as_slice)
            != Some(&[sym(0xa6), word("ALGORITHM"), sym(0xa7), word("SHA256")])
        || rows.get(at + 2).map(Vec::as_slice)
            != Some(&[sym(0xa6), word("VALID"), sym(0xa7), Token::Bool(true)])
    {
        return Err(fail(at, "Invalid verification section"));
    }
    let codecs = rows
        .get(at + 3)
        .ok_or_else(|| fail(at + 3, "Missing codecs"))?;
    if !codecs.starts_with(&[sym(0xa5), word("CODECS"), sym(0xa7)])
        || codecs[3..]
            .iter()
            .any(|t| !matches!(t, Token::Integer(0..=2)))
        || codecs[3..]
            .windows(2)
            .any(|w| matches!(w, [Token::Integer(a),Token::Integer(b)] if a >= b))
        || rows.get(at + 4).map(Vec::as_slice) != Some(&[sym(0xa0), sym(0xa5)])
        || rows.len() != at + 5
    {
        return Err(fail(at + 3, "Invalid codecs or end boundary"));
    }
    Ok(())
}

fn valid_file(name: &str) -> bool {
    !name.contains('/') && crate::two_rt::validate_path(name).is_ok()
}

fn quote(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn text(rows: &Certificate) -> String {
    let mut result = String::new();
    let mut in_media = false;
    for (index, row) in rows.iter().enumerate() {
        if index == 0 {
            result.push_str("^^2RT.PCLZ~01\n");
            continue;
        }
        if row.first() == Some(&sym(0xa1)) {
            in_media = row.get(1) == Some(&word("MEDIA"));
        }
        let indent = if !in_media {
            0
        } else {
            match row.first() {
                Some(Token::Symbol(0xa3)) if row.len() == 5 => 2,
                Some(Token::Symbol(0xa3)) => 4,
                Some(Token::Symbol(0xa5 | 0xa6 | 0xa8)) => 6,
                _ => 0,
            }
        };
        result.push_str(&" ".repeat(indent));
        for (position, token) in row.iter().enumerate() {
            let value = match token {
                Token::Symbol(code) => SYMBOLS.iter().find(|(c, _, _)| c == code).unwrap().1.into(),
                Token::Word(value) => value.to_owned(),
                Token::String(value) => quote(value),
                Token::Integer(value) => value.to_string(),
                Token::Bool(value) => if *value { "TRUE" } else { "FALSE" }.into(),
                Token::Null => "NONE".into(),
                Token::Hash(value) => hex::encode(value),
                Token::Platform(value) => format!("PS{value}"),
            };
            let previous = position.checked_sub(1).and_then(|p| row.get(p));
            let joined = position == 0
                || matches!(token, Token::Symbol(0xa4 | 0xad))
                || matches!(previous, Some(Token::Symbol(0xa0..=0xa6 | 0xa8..=0xaa)));
            if !joined {
                result.push(' ');
            }
            result.push_str(&value);
        }
        result.push('\n');
    }
    result
}

fn binary(rows: &Certificate) -> Vec<u8> {
    let mut result = vec![1];
    integer(&mut result, rows.len() as u64);
    for row in rows {
        let mut data = Vec::new();
        for token in row {
            match token {
                Token::Symbol(tag) => data.push(*tag),
                Token::Word(value) | Token::String(value) => {
                    data.push(if matches!(token, Token::Word(_)) {
                        0xac
                    } else {
                        0xab
                    });
                    integer(&mut data, value.len() as u64);
                    data.extend(value.as_bytes());
                }
                Token::Integer(value) => {
                    data.push(0xb0);
                    integer(&mut data, *value);
                }
                Token::Bool(value) => data.push(if *value { 0xb2 } else { 0xb1 }),
                Token::Null => data.push(0xb3),
                Token::Hash(value) => {
                    data.push(0xb4);
                    data.extend(value);
                }
                Token::Platform(value) => data.extend([0xb5, *value]),
            }
        }
        integer(&mut result, data.len() as u64);
        result.extend(data);
    }
    result
}
fn take<'a>(input: &mut &'a [u8], len: u64) -> Result<&'a [u8]> {
    if len > input.len() as u64 {
        return Err("Truncated certificate record".into());
    }
    let (bytes, rest) = input.split_at(len as usize);
    *input = rest;
    Ok(bytes)
}
fn number(input: &mut &[u8]) -> Result<u64> {
    read_integer(input).map_err(|e| e.to_string())
}
fn from_binary(mut input: &[u8]) -> Result<Certificate> {
    if take(&mut input, 1)? != [1] {
        return Err("Unsupported certificate binary version".into());
    }
    let count = number(&mut input)?;
    if count > (input.len() / 2).min(MAX_RECORDS) as u64 {
        return Err("Invalid certificate record count".into());
    }
    let mut rows = Vec::new();
    for _ in 0..count {
        let len = number(&mut input)?;
        if len > 4096 {
            return Err("Binary certificate record exceeds 4096 bytes".into());
        }
        let mut data = take(&mut input, len)?;
        let mut row = Vec::new();
        while !data.is_empty() {
            let tag = take(&mut data, 1)?[0];
            row.push(match tag {
                tag if SYMBOLS.iter().any(|(code, _, _)| *code == tag) => Token::Symbol(tag),
                0xab | 0xac => {
                    let len = number(&mut data)?;
                    let value = std::str::from_utf8(take(&mut data, len)?)
                        .map_err(|e| e.to_string())?
                        .to_owned();
                    if tag == 0xab {
                        Token::String(value)
                    } else {
                        Token::Word(value)
                    }
                }
                0xb0 => Token::Integer(number(&mut data)?),
                0xb1 | 0xb2 => Token::Bool(tag == 0xb2),
                0xb3 => Token::Null,
                0xb4 => Token::Hash(take(&mut data, 32)?.try_into().unwrap()),
                0xb5 => Token::Platform(take(&mut data, 1)?[0]),
                _ => return Err("Invalid certificate binary token".into()),
            });
        }
        rows.push(row);
    }
    if !input.is_empty() {
        return Err("Trailing certificate bytes".into());
    }
    check(&rows)?;
    Ok(rows)
}

fn records(
    info: &Info,
    filename: &str,
    hash: &str,
    timestamp: u64,
    lock: &str,
) -> Result<Certificate> {
    let mut source = format!(
        "^^2RT.PCLZ~01\n::COLLECTION\n!~NAME >> {}\n!~ARCHIVE >> {}\n!~CREATED >> {timestamp}\n!~COUNT >> {}\n!~ORIGINAL >> {}\n!~ARCHIVESIZE >> {}\n?~LOCK >> {lock}\n@ID >> {}\n@SHA256 >> {hash}\n::MEDIA\n",
        quote(&info.name), quote(filename), info.games.len(), info.original_bytes, info.archive_bytes, info.id);
    for (game_index, game) in info.games.iter().enumerate() {
        let platform = match game.platform {
            Platform::PS1 => "PS1",
            Platform::PS2 => "PS2",
            Platform::PS3 => "PS3",
        };
        source.push_str(&format!(
            "^{}<{platform}> {}\n",
            game_index + 1,
            quote(&game.title)
        ));
        for (disc_index, disc) in game.discs.iter().enumerate() {
            source.push_str(&format!("  +{}<{}>\n", disc_index + 1, disc.format));
            for (file_index, file) in disc.files.iter().enumerate() {
                source.push_str(&format!(
                    "    +{}<FILE> {}\n      ~SIZE >> {}\n      @SHA256 >> {}\n",
                    file_index + 1,
                    quote(&file.name),
                    file.bytes,
                    file.sha256
                ));
                if let Some(name) = &file.source_name {
                    source.push_str(&format!("      ?~SOURCE >> {}\n", quote(name)));
                }
                for id in &file.blocks {
                    source.push_str(&format!("      &{id}\n"));
                }
            }
        }
    }
    source.push_str("::VERIFY\n@ALGORITHM >> SHA256\n@VALID >> TRUE\n~CODECS >>");
    for codec in &info.codecs {
        source.push_str(&format!(" {codec}"));
    }
    source.push_str("\n^^~\n");
    if source.len() > MAX {
        return Err("Certificate exceeds 64 MiB".into());
    }
    parse(&source)
}

fn archive_hash(path: &Path, cancel: &AtomicBool) -> Result<String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut buffer = vec![0; 1024 * 1024];
    let mut hash = Sha256::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Operation cancelled".into());
        }
        let n = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(hex::encode(hash.finalize()));
        }
        hash.update(&buffer[..n]);
    }
}

fn load(path: &Path, password: Option<&str>) -> Result<Certificate> {
    let mut data = Vec::new();
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(MAX as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() > MAX {
        return Err("Certificate exceeds 64 MiB".into());
    }
    if let Some(payload) = data.strip_prefix(MAGIC) {
        let (&mode, payload) = payload
            .split_first()
            .ok_or("Missing certificate storage mode")?;
        let rows = match mode {
            1 => from_binary(payload)?,
            2 => decrypt_certificate(&data[..9], payload, password)?,
            _ => return Err("Unsupported certificate storage mode".into()),
        };
        let protected = rows[8].last() == Some(&word("PASSWORD"));
        if protected != (mode == 2) {
            return Err("Certificate protection marker does not match storage".into());
        }
        return Ok(rows);
    }
    let rows =
        parse(std::str::from_utf8(&data).map_err(|_| "Invalid certificate magic or UTF-8")?)?;
    if rows[8].last() != Some(&Token::Null) {
        return Err("Plain certificate declares incompatible protection".into());
    }
    Ok(rows)
}

fn cipher(password: Option<&str>, salt: &[u8]) -> Result<XChaCha20Poly1305> {
    let password = password
        .filter(|value| !value.is_empty() && value.len() <= 1024)
        .ok_or("Enter a certificate password of 1 to 1024 UTF-8 bytes")?;
    let params = Params::new(65_536, 3, 1, Some(32)).map_err(|e| e.to_string())?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|e| e.to_string())?;
    Ok(XChaCha20Poly1305::new((&*key).into()))
}

fn decrypt_certificate(
    prefix: &[u8],
    payload: &[u8],
    password: Option<&str>,
) -> Result<Certificate> {
    if payload.len() < 57 {
        return Err("Truncated encrypted certificate".into());
    }
    if payload[0] != 1 {
        return Err("Unsupported certificate encryption version".into());
    }
    let (header, ciphertext) = payload.split_at(41);
    let mut aad = prefix.to_vec();
    aad.extend(header);
    let decrypted = Zeroizing::new(cipher(password, &header[1..17])?.decrypt(
        XNonce::from_slice(&header[17..41]), Payload { msg: ciphertext, aad: &aad }
    ).map_err(|_| "Certificate authentication failed. The password is incorrect or the file was altered.")?);
    from_binary(&decrypted)
}

fn encrypt_certificate(data: &[u8], password: Option<&str>) -> Result<Vec<u8>> {
    let mut salts = [0u8; 40];
    getrandom::fill(&mut salts).map_err(|e| e.to_string())?;
    let mut out = MAGIC.to_vec();
    out.extend([2, 1]);
    out.extend(salts);
    let encrypted = cipher(password, &salts[..16])?
        .encrypt(
            XNonce::from_slice(&salts[16..]),
            Payload {
                msg: data,
                aad: &out,
            },
        )
        .map_err(|_| "Unable to encrypt certificate")?;
    out.extend(encrypted);
    Ok(out)
}

pub fn view(path: &Path, password: Option<&str>) -> Result<Vec<Highlight>> {
    let rows = load(path, password)?;
    Ok(lex(&text(&rows))?.1)
}

pub fn write(
    path: &Path,
    output: &Path,
    mode: u8,
    password: Option<&str>,
    cancel: &AtomicBool,
    progress: impl Fn(Progress),
) -> Result<()> {
    if mode > 2 {
        return Err("Unsupported certificate storage mode".into());
    }
    let info = pclz::inspect(path)?;
    let hash = archive_hash(path, cancel)?;
    pclz::process(path, pclz::Selection::default(), None, cancel, progress)?;
    if hash != archive_hash(path, cancel)? {
        return Err("Archive changed during verification".into());
    }
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let filename = path
        .file_name()
        .and_then(|x| x.to_str())
        .ok_or("Invalid archive filename")?;
    let rows = records(
        &info,
        filename,
        &hash,
        timestamp,
        if mode == 2 { "PASSWORD" } else { "NONE" },
    )?;
    let data = match mode {
        0 => text(&rows).into_bytes(),
        1 => {
            let mut data = MAGIC.to_vec();
            data.push(1);
            data.extend(binary(&rows));
            data
        }
        2 => encrypt_certificate(&binary(&rows), password)?,
        _ => unreachable!(),
    };
    publish(output, data, cancel)
}

pub fn convert(
    input: &Path,
    output: &Path,
    plain: bool,
    password: Option<&str>,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut rows = load(input, password)?;
    if let Some(lock) = rows[8].last_mut() {
        *lock = Token::Null;
    }
    let data = if plain {
        text(&rows).into_bytes()
    } else {
        let mut bytes = MAGIC.to_vec();
        bytes.push(1);
        bytes.extend(binary(&rows));
        bytes
    };
    publish(output, data, cancel)
}

fn publish(output: &Path, data: Vec<u8>, cancel: &AtomicBool) -> Result<()> {
    if data.len() > MAX {
        return Err("Certificate exceeds 64 MiB".into());
    }
    let mut staging = tempfile::NamedTempFile::new_in(
        output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )
    .map_err(|e| e.to_string())?;
    staging.write_all(&data).map_err(|e| e.to_string())?;
    staging.as_file().sync_all().map_err(|e| e.to_string())?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Operation cancelled".into());
    }
    staging
        .persist_noclobber(output)
        .map_err(|e| e.error.to_string())?;
    Ok(())
}

pub fn verify(cert: &Path, path: &Path, password: Option<&str>, cancel: &AtomicBool) -> Result<()> {
    let actual = load(cert, password)?;
    let info = pclz::inspect(path)?;
    let filename = match actual[3].last() {
        Some(Token::String(value)) => value,
        _ => unreachable!(),
    };
    let timestamp = match actual[4].last() {
        Some(Token::Integer(value)) => *value,
        _ => unreachable!(),
    };
    let lock = if actual[8].last() == Some(&word("PASSWORD")) {
        "PASSWORD"
    } else {
        "NONE"
    };
    if records(
        &info,
        filename,
        &archive_hash(path, cancel)?,
        timestamp,
        lock,
    )? != actual
    {
        return Err("Certificate does not match this PCLZ archive".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pclz::{Disc, Game, Original};

    fn sample(protected: bool) -> Certificate {
        records(
            &Info {
                name: "Library \"one\"".into(),
                id: "a".repeat(64),
                codecs: vec![1, 2],
                games: vec![Game {
                    title: "Game \\ one".into(),
                    platform: Platform::PS2,
                    discs: vec![Disc {
                        format: "ISO".into(),
                        serial: None,
                        disc_number: None,
                        files: vec![Original {
                            name: "dump.iso".into(),
                            source_name: None,
                            bytes: 0,
                            sha256: "b".repeat(64),
                            blocks: vec![],
                        }],
                    }],
                }],
                original_bytes: 0,
                archive_bytes: 200,
                deduplicated_bytes: 0,
            },
            "Library.pclz",
            &"c".repeat(64),
            1700000000,
            if protected { "PASSWORD" } else { "NONE" },
        )
        .unwrap()
    }

    #[test]
    fn plain_and_native_binary_are_semantically_identical() {
        let sample = sample(false);
        let readable = text(&sample);
        assert!(readable.starts_with("^^2RT.PCLZ~01"));
        assert_eq!(parse(&readable).unwrap(), sample);
        let mut coded = binary(&sample);
        assert_eq!(from_binary(&coded).unwrap(), sample);
        coded.push(0);
        assert!(from_binary(&coded).is_err());
        let invalid = readable.replace("^1<PS2>", "^2<PS2>");
        assert!(parse(&invalid).unwrap_err().starts_with("Line "));
        assert!(parse(&readable.replace("^^2RT.PCLZ~01", "^^2RT.PCLZ~02")).is_err());
        assert!(lex(&readable)
            .unwrap()
            .1
            .iter()
            .any(|token| token.class == "escape"));
    }

    #[test]
    fn authenticated_encryption_rejects_wrong_password_and_corruption() {
        let rows = sample(true);
        let encrypted = encrypt_certificate(&binary(&rows), Some("correct horse")).unwrap();
        assert_eq!(
            decrypt_certificate(&encrypted[..9], &encrypted[9..], Some("correct horse")).unwrap(),
            rows
        );
        assert!(decrypt_certificate(&encrypted[..9], &encrypted[9..], Some("wrong")).is_err());
        let mut corrupted = encrypted;
        *corrupted.last_mut().unwrap() ^= 1;
        assert!(
            decrypt_certificate(&corrupted[..9], &corrupted[9..], Some("correct horse")).is_err()
        );
        corrupted[9] = 2;
        assert!(
            decrypt_certificate(&corrupted[..9], &corrupted[9..], Some("correct horse"))
                .unwrap_err()
                .contains("version")
        );
    }
}
