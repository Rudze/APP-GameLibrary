//! Which game a Switch file holds, to tell games from updates and DLC like Eglantine does.
//!
//! Only the small header of each content file (NCA) is read, with the header key already set up in
//! Eglantine (`keys/prod.keys`): title id, kind of content, and whether it is an update.

use aes::cipher::{generic_array::GenericArray, BlockDecrypt, BlockEncrypt, KeyInit};
use aes::Aes128;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const SECTOR: usize = 0x200;

pub struct HeaderKey {
    data: Aes128,
    tweak: Aes128,
}

impl HeaderKey {
    /// `header_key = <64 hex digits>` in Eglantine's keys file.
    pub fn load(data_dir: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(data_dir.join("keys/prod.keys")).ok()?;
        let hex = text.lines().find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == "header_key").then(|| v.trim().to_string())
        })?;
        let bytes: Vec<u8> = (0..32).map(|i| hex.get(i * 2..i * 2 + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect::<Option<_>>()?;
        Some(Self::new(&bytes))
    }

    fn new(key: &[u8]) -> Self {
        Self { data: Aes128::new(GenericArray::from_slice(&key[..16])), tweak: Aes128::new(GenericArray::from_slice(&key[16..32])) }
    }

    /// AES-XTS on one header sector, with Nintendo's big-endian sector number.
    fn sector(&self, buf: &mut [u8], number: u8, block_op: impl Fn(&Aes128, &mut [u8])) {
        let mut tweak = [0u8; 16];
        tweak[15] = number;
        self.tweak.encrypt_block(GenericArray::from_mut_slice(&mut tweak));
        for block in buf.chunks_exact_mut(16) {
            block.iter_mut().zip(tweak).for_each(|(b, t)| *b ^= t);
            block_op(&self.data, block);
            block.iter_mut().zip(tweak).for_each(|(b, t)| *b ^= t);
            let t = u128::from_le_bytes(tweak);
            tweak = ((t << 1) ^ if t >> 127 == 1 { 0x87 } else { 0 }).to_le_bytes();
        }
    }
}

/// Title ids of the games in a file (updates and DLC left out).
/// `None` if the file can't be read this way (homebrew, unknown format).
pub fn games(path: &Path, key: &HeaderKey) -> Option<Vec<u64>> {
    let mut f = File::open(path).ok()?;
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    let offsets = match ext.as_str() {
        "nca" => vec![0],
        "nsp" | "nsz" => nca_offsets(&mut f, 0)?,
        "xci" | "xcz" => {
            let root = u64::from_le_bytes(read(&mut f, 0x130, 8)?.try_into().ok()?);
            let secure = entries(&mut f, root)?.into_iter().find(|(n, _)| n == "secure")?.1;
            nca_offsets(&mut f, secure)?
        }
        _ => return None,
    };
    let mut ids = Vec::new();
    for o in offsets {
        // A header that can't be read makes the whole answer unsure.
        if let Some(id) = game_id(&mut f, o, key)? {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    Some(ids)
}

/// Outer `None`: not a readable NCA. Inner `None`: not a game (update, DLC, icon, manual…).
fn game_id(f: &mut File, offset: u64, key: &HeaderKey) -> Option<Option<u64>> {
    let mut h = read(f, offset, SECTOR * 6)?;
    for n in 1..6 {
        key.sector(&mut h[n * SECTOR..(n + 1) * SECTOR], n as u8, |k, b| k.decrypt_block(GenericArray::from_mut_slice(b)));
    }
    if &h[0x200..0x204] != b"NCA3" {
        return None;
    }
    let program = h[0x205] == 0;
    // Updates patch their base game: one of their sections is encrypted in "BKTR" mode (4).
    let update = (0..4).any(|i| h[0x400 + i * SECTOR + 4] == 4);
    let id = u64::from_le_bytes(h[0x210..0x218].try_into().ok()?);
    Some((program && !update && id & 0xFFF == 0).then_some(id))
}

fn nca_offsets(f: &mut File, base: u64) -> Option<Vec<u64>> {
    let is_nca = |n: &str| (n.ends_with(".nca") && !n.ends_with(".cnmt.nca")) || n.ends_with(".ncz");
    Some(entries(f, base)?.into_iter().filter(|(n, _)| is_nca(n)).map(|(_, o)| o).collect())
}

/// Names and absolute offsets of the files in a PFS0 (nsp) or HFS0 (xci) archive.
fn entries(f: &mut File, base: u64) -> Option<Vec<(String, u64)>> {
    let head = read(f, base, 16)?;
    let entry = match &head[..4] {
        b"PFS0" => 0x18,
        b"HFS0" => 0x40,
        _ => return None,
    };
    let u32_at = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize;
    let (count, names_len) = (u32_at(&head, 4), u32_at(&head, 8));
    if count > 0x10000 || names_len > 0x100_0000 {
        return None;
    }
    let table = read(f, base + 16, count * entry + names_len)?;
    let names = &table[count * entry..];
    let files = base + 16 + table.len() as u64;
    (0..count)
        .map(|i| {
            let e = &table[i * entry..(i + 1) * entry];
            let name = names.get(u32_at(e, 16)..)?.split(|b| *b == 0).next()?;
            Some((String::from_utf8_lossy(name).to_lowercase(), files.checked_add(u64::from_le_bytes(e[..8].try_into().ok()?))?))
        })
        .collect()
}

fn read(f: &mut File, offset: u64, len: usize) -> Option<Vec<u8>> {
    let mut buf = vec![0; len];
    f.seek(SeekFrom::Start(offset)).ok()?;
    f.read_exact(&mut buf).ok()?;
    Some(buf)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const KEY_HEX: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

    pub fn key() -> HeaderKey {
        HeaderKey::new(&(0..32).collect::<Vec<u8>>())
    }

    /// Fake NCA, encrypted with the test key.
    pub fn nca(id: u64, content: u8, update: bool) -> Vec<u8> {
        let mut h = vec![0u8; SECTOR * 6];
        h[0x200..0x204].copy_from_slice(b"NCA3");
        h[0x205] = content;
        h[0x210..0x218].copy_from_slice(&id.to_le_bytes());
        h[0x400 + SECTOR + 4] = if update { 4 } else { 3 };
        for n in 1..6 {
            key().sector(&mut h[n * SECTOR..(n + 1) * SECTOR], n as u8, |k, b| k.encrypt_block(GenericArray::from_mut_slice(b)));
        }
        h
    }

    pub fn archive(magic: &[u8; 4], files: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let entry = if magic == b"PFS0" { 0x18 } else { 0x40 };
        let (mut table, mut names, mut data) = (Vec::new(), Vec::new(), Vec::<u8>::new());
        for (name, content) in files {
            let mut e = vec![0u8; entry];
            e[..8].copy_from_slice(&(data.len() as u64).to_le_bytes());
            e[8..16].copy_from_slice(&(content.len() as u64).to_le_bytes());
            e[16..20].copy_from_slice(&(names.len() as u32).to_le_bytes());
            table.extend(e);
            names.extend(name.bytes().chain([0]));
            data.extend(content);
        }
        let mut out = magic.to_vec();
        out.extend((files.len() as u32).to_le_bytes());
        out.extend((names.len() as u32).to_le_bytes());
        out.extend([0; 4]);
        out.extend(table);
        out.extend(names);
        out.extend(data);
        out
    }

    #[test]
    fn games_updates_and_dlc() {
        let dir = std::env::temp_dir().join("gamelib-test-nca");
        std::fs::create_dir_all(&dir).unwrap();
        let check = |name: &str, bytes: Vec<u8>| {
            let p = dir.join(name);
            std::fs::write(&p, bytes).unwrap();
            games(&p, &key())
        };
        let id = 0x0100_0000_0001_2000;
        let game = || vec![("a.nca", nca(id, 0, false)), ("b.nca", nca(id, 2, false)), ("c.cnmt.nca", vec![0; 16])];
        assert_eq!(check("game.nsp", archive(b"PFS0", &game())), Some(vec![id]));
        assert_eq!(check("update.nsp", archive(b"PFS0", &[("a.nca", nca(id, 0, true))])), Some(vec![]));
        assert_eq!(check("dlc.nsp", archive(b"PFS0", &[("a.nca", nca(id + 0x1001, 5, false))])), Some(vec![]));
        assert_eq!(check("installed.nca", nca(id, 0, false)), Some(vec![id]));
        assert_eq!(check("broken.nsp", vec![0; 64]), None);
        // Game card: header, then the root archive holding the "secure" one.
        let mut card = vec![0u8; 0x200];
        card[0x130..0x138].copy_from_slice(&0x200u64.to_le_bytes());
        card.extend(archive(b"HFS0", &[("update", vec![0; 8]), ("secure", archive(b"HFS0", &game()))]));
        assert_eq!(check("card.xci", card), Some(vec![id]));
    }
}
