use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

const MAGIC: &[u8; 16] = b"RHYLO-SETUP-0001";
const TRAILER: u64 = 40;
const BLOCK: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Payload {
    pub program: u64,
    pub packed: u64,
    pub unpacked: u64,
}

impl Payload {
    pub fn total(&self) -> u64 {
        self.program + self.unpacked
    }
}

pub fn find(file: &mut (impl Read + Seek)) -> io::Result<Option<Payload>> {
    let size = file.seek(SeekFrom::End(0))?;
    if size < TRAILER {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(size - TRAILER))?;
    let mut tail = [0u8; TRAILER as usize];
    file.read_exact(&mut tail)?;
    if &tail[24..] != MAGIC {
        return Ok(None);
    }
    let number = |i: usize| u64::from_le_bytes(tail[i..i + 8].try_into().unwrap_or_default());
    let payload = Payload {
        program: number(0),
        packed: number(8),
        unpacked: number(16),
    };
    let whole = payload.program.checked_add(payload.packed).and_then(|n| n.checked_add(TRAILER));
    Ok((whole == Some(size)).then_some(payload))
}

pub fn unpack(path: &Path, payload: Payload, program: &str, dir: &Path, mut progress: impl FnMut(u64)) -> io::Result<Vec<PathBuf>> {
    let mut file = File::open(path)?;
    let mut out = vec![PathBuf::from(program)];
    let mut done = 0;
    let mut advance = |n: u64| {
        done += n;
        progress(done);
    };
    copy(&mut (&mut file).take(payload.program), &dir.join(program), payload.program, &mut advance)?;
    file.seek(SeekFrom::Start(payload.program))?;
    let packed = io::BufReader::with_capacity(1 << 16, file.take(payload.packed));
    let mut stream = ruzstd::decoding::StreamingDecoder::new(packed).map_err(io::Error::other)?;
    entries(&mut stream, dir, &mut out, &mut advance)?;
    Ok(out)
}

fn copy(from: &mut impl Read, to: &Path, size: u64, advance: &mut impl FnMut(u64)) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = File::create(to)?;
    let mut buf = vec![0u8; 1 << 18];
    let mut left = size;
    while left > 0 {
        let want = buf.len().min(left as usize);
        let n = from.read(&mut buf[..want])?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the installer is incomplete"));
        }
        file.write_all(&buf[..n])?;
        left -= n as u64;
        advance(n as u64);
    }
    file.flush()
}

fn entries(from: &mut impl Read, dir: &Path, out: &mut Vec<PathBuf>, advance: &mut impl FnMut(u64)) -> io::Result<()> {
    let mut header = [0u8; BLOCK];
    loop {
        match from.read_exact(&mut header) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            other => other?,
        }
        if header.iter().all(|b| *b == 0) {
            return Ok(());
        }
        let name = text(&header[..100]);
        let size = u64::from_str_radix(&text(&header[124..136]), 8).map_err(|_| broken())?;
        match header[156] {
            b'0' | 0 => {
                let relative = safe(&name).ok_or_else(broken)?;
                copy(from, &dir.join(&relative), size, advance)?;
                out.push(relative);
            }
            b'5' => {}
            _ => return Err(broken()),
        }
        let padding = (BLOCK as u64 - size % BLOCK as u64) % BLOCK as u64;
        if header[156] != b'5' {
            io::copy(&mut from.take(padding), &mut io::sink())?;
        }
    }
}

fn text(field: &[u8]) -> String {
    let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).trim().to_string()
}

fn broken() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the installer is damaged, download it again")
}

fn safe(name: &str) -> Option<PathBuf> {
    let path: PathBuf = Path::new(name).components().filter(|c| *c != Component::CurDir).collect();
    let plain = path.components().all(|c| matches!(c, Component::Normal(_)));
    (plain && !name.contains(['\\', ':']) && path.file_name().is_some()).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, kind: u8, data: &[u8]) -> Vec<u8> {
        let mut h = vec![0u8; BLOCK];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
        h[156] = kind;
        h.extend_from_slice(data);
        h.resize(h.len().div_ceil(BLOCK) * BLOCK, 0);
        h
    }

    fn sealed(program: &[u8], tar: &[u8]) -> Vec<u8> {
        let packed = ruzstd::encoding::compress_to_vec(tar, ruzstd::encoding::CompressionLevel::Fastest);
        let mut out = [program, packed.as_slice()].concat();
        for n in [program.len(), packed.len(), tar.len()] {
            out.extend_from_slice(&(n as u64).to_le_bytes());
        }
        out.extend_from_slice(MAGIC);
        out
    }

    #[test]
    fn unpacks_what_was_sealed() {
        let dll: Vec<u8> = (0..700_000u32).map(|n| (n % 251) as u8).collect();
        let tar = [entry("ffmpeg/", b'5', b""), entry("./ffmpeg/avcodec.dll", b'0', &dll), entry("LICENSE.txt", b'0', b"MIT"), vec![0; 1024]].concat();
        let dir = std::env::temp_dir().join(format!("rhylo-payload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let setup = dir.join("setup.exe");
        std::fs::write(&setup, sealed(b"the program", &tar)).unwrap();
        let payload = find(&mut File::open(&setup).unwrap()).unwrap().unwrap();
        assert_eq!(payload.program, 11);
        let mut seen = 0;
        let files = unpack(&setup, payload, "rhylo.exe", &dir.join("out"), |n| seen = n).unwrap();
        assert_eq!(files, ["rhylo.exe", "ffmpeg/avcodec.dll", "LICENSE.txt"].map(PathBuf::from));
        assert_eq!(std::fs::read(dir.join("out/rhylo.exe")).unwrap(), b"the program");
        assert_eq!(std::fs::read(dir.join("out/ffmpeg/avcodec.dll")).unwrap(), dll);
        assert_eq!(seen, 11 + 700_000 + 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn plain_programs_carry_no_payload() {
        let read = |bytes: &[u8]| find(&mut io::Cursor::new(bytes.to_vec())).unwrap();
        assert_eq!(read(b"MZ"), None);
        assert_eq!(read(&[7; 4096]), None);
        let mut cut = sealed(b"program", &[0; 1024]);
        cut.remove(0);
        assert_eq!(read(&cut), None);
    }

    #[test]
    fn refuses_names_that_leave_the_folder() {
        assert!(safe("ffmpeg/ffmpeg.exe").is_some());
        for bad in ["../evil.exe", "/etc/passwd", "a/../../b", "C:evil", r"..\evil", ""] {
            assert!(safe(bad).is_none(), "{bad}");
        }
    }
}
