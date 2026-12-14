use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};

use crc32fast::Hasher;
use uuid::Uuid;

pub const SECTOR: u64 = 512;
pub const PART_START: u64 = 2048; // sectors

pub struct SliceDisk {
    file: File,
    start: u64,
    len: u64,
    pos: u64,
}

impl SliceDisk {
    #[allow(dead_code)]
    pub fn open(path: &str, start: u64, len: u64) -> Result<Self, String> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|e| format!("Не открыть раздел {path}: {e}"))?;
        Ok(Self {
            file,
            start,
            len,
            pos: 0,
        })
    }

    pub fn from_file(file: File, start: u64, len: u64) -> Self {
        Self {
            file,
            start,
            len,
            pos: 0,
        }
    }
}

impl Read for SliceDisk {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let max = (self.len.saturating_sub(self.pos)) as usize;
        if max == 0 {
            return Ok(0);
        }
        let n = buf.len().min(max);
        self.file.seek(SeekFrom::Start(self.start + self.pos))?;
        let got = self.file.read(&mut buf[..n])?;
        self.pos += got as u64;
        Ok(got)
    }
}

impl Write for SliceDisk {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let max = (self.len.saturating_sub(self.pos)) as usize;
        if max == 0 {
            return Ok(0);
        }
        let n = buf.len().min(max);
        self.file.seek(SeekFrom::Start(self.start + self.pos))?;
        let got = self.file.write(&buf[..n])?;
        self.pos += got as u64;
        Ok(got)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

impl Seek for SliceDisk {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let next = match pos {
            SeekFrom::Start(x) => x,
            SeekFrom::End(x) => (self.len as i64 + x) as u64,
            SeekFrom::Current(x) => (self.pos as i64 + x) as u64,
        };
        if next > self.len {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "seek past partition",
            ));
        }
        self.pos = next;
        Ok(self.pos)
    }
}

pub fn disk_sectors(file: &mut File) -> Result<u64, String> {
    let len = file.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(0)).ok();
    if len < 64 * 1024 * 1024 {
        return Err("Флешка меньше 64 МБ — не похоже на рабочий USB.".into());
    }
    Ok(len / SECTOR)
}

pub fn write_mbr(file: &mut File, total_sectors: u64) -> Result<(u64, u64), String> {
    let start = PART_START;
    let size = total_sectors.saturating_sub(start);
    let mut mbr = vec![0u8; 512];
    mbr[446] = 0x80;
    mbr[446 + 4] = 0x0C;
    mbr[446 + 5] = 0xFE;
    mbr[446 + 6] = 0xFF;
    mbr[446 + 7] = 0xFF;
    mbr[446 + 8..446 + 12].copy_from_slice(&(start as u32).to_le_bytes());
    let size_u32 = size.min(u32::MAX as u64) as u32;
    mbr[446 + 12..446 + 16].copy_from_slice(&size_u32.to_le_bytes());
    mbr[510] = 0x55;
    mbr[511] = 0xAA;
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    file.write_all(&mbr).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())?;
    Ok((start * SECTOR, size * SECTOR))
}

pub fn write_gpt(file: &mut File, total_sectors: u64, efi: bool) -> Result<(u64, u64), String> {
    let last = total_sectors.saturating_sub(1);
    let first_usable = 34u64;
    let last_usable = last.saturating_sub(33);
    let part_lba = PART_START.max(first_usable);
    if part_lba >= last_usable {
        return Err("Диск слишком маленький для GPT.".into());
    }
    let part_last = last_usable;
    let part_bytes = (part_last - part_lba + 1) * SECTOR;

    let disk_guid = gpt_guid(Uuid::new_v4());
    let part_guid = gpt_guid(Uuid::new_v4());
    let type_guid = if efi {
        // C12A7328-F81F-11D2-BA4B-00A0C93EC93B
        [
            0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E,
            0xC9, 0x3B,
        ]
    } else {
        // EBD0A0A2-B9E5-4433-87C0-68B6B72699C7
        [
            0xA2, 0xA0, 0xD0, 0xEB, 0xE5, 0xB9, 0x33, 0x44, 0x87, 0xC0, 0x68, 0xB6, 0xB7, 0x26,
            0x99, 0xC7,
        ]
    };

    let mut entries = vec![0u8; 128 * 128];
    let e = &mut entries[..128];
    e[0..16].copy_from_slice(&type_guid);
    e[16..32].copy_from_slice(&part_guid);
    e[32..40].copy_from_slice(&part_lba.to_le_bytes());
    e[40..48].copy_from_slice(&part_last.to_le_bytes());
    let name = "TRAIFULKA";
    for (i, c) in name.encode_utf16().enumerate() {
        let o = 56 + i * 2;
        e[o..o + 2].copy_from_slice(&c.to_le_bytes());
    }
    let entries_crc = crc32(&entries);

    let mut header = vec![0u8; 512];
    header[0..8].copy_from_slice(b"EFI PART");
    header[8..12].copy_from_slice(&0x00010000u32.to_le_bytes());
    header[12..16].copy_from_slice(&92u32.to_le_bytes());
    header[24..32].copy_from_slice(&1u64.to_le_bytes());
    header[32..40].copy_from_slice(&last.to_le_bytes());
    header[40..48].copy_from_slice(&first_usable.to_le_bytes());
    header[48..56].copy_from_slice(&last_usable.to_le_bytes());
    header[56..72].copy_from_slice(&disk_guid);
    header[72..80].copy_from_slice(&2u64.to_le_bytes());
    header[80..84].copy_from_slice(&128u32.to_le_bytes());
    header[84..88].copy_from_slice(&128u32.to_le_bytes());
    header[88..92].copy_from_slice(&entries_crc.to_le_bytes());
    let header_crc = crc32(&header[..92]);
    header[16..20].copy_from_slice(&header_crc.to_le_bytes());

    let mut backup = header.clone();
    backup[16..20].copy_from_slice(&[0; 4]);
    backup[24..32].copy_from_slice(&last.to_le_bytes());
    backup[32..40].copy_from_slice(&1u64.to_le_bytes());
    backup[72..80].copy_from_slice(&(last - 32).to_le_bytes());
    let backup_crc = crc32(&backup[..92]);
    backup[16..20].copy_from_slice(&backup_crc.to_le_bytes());

    let mut pmbr = vec![0u8; 512];
    pmbr[446 + 4] = 0xEE;
    pmbr[446 + 8..446 + 12].copy_from_slice(&1u32.to_le_bytes());
    let pmbr_size = (total_sectors - 1).min(u32::MAX as u64) as u32;
    pmbr[446 + 12..446 + 16].copy_from_slice(&pmbr_size.to_le_bytes());
    pmbr[510] = 0x55;
    pmbr[511] = 0xAA;

    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    file.write_all(&pmbr).map_err(|e| e.to_string())?;
    file.write_all(&header).map_err(|e| e.to_string())?;
    file.write_all(&entries).map_err(|e| e.to_string())?;

    file.seek(SeekFrom::Start((last - 32) * SECTOR))
        .map_err(|e| e.to_string())?;
    file.write_all(&entries).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(last * SECTOR))
        .map_err(|e| e.to_string())?;
    file.write_all(&backup).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())?;

    Ok((part_lba * SECTOR, part_bytes))
}

fn gpt_guid(u: Uuid) -> [u8; 16] {
    let b = *u.as_bytes();
    let mut o = [0u8; 16];
    o[0] = b[3];
    o[1] = b[2];
    o[2] = b[1];
    o[3] = b[0];
    o[4] = b[5];
    o[5] = b[4];
    o[6] = b[7];
    o[7] = b[6];
    o[8..16].copy_from_slice(&b[8..16]);
    o
}

fn crc32(data: &[u8]) -> u32 {
    let mut h = Hasher::new();
    h.update(data);
    h.finalize()
}

pub fn fat_label(raw: &str) -> [u8; 11] {
    let mut out = [b' '; 11];
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(11)
        .collect::<String>()
        .to_ascii_uppercase();
    let b = cleaned.as_bytes();
    out[..b.len()].copy_from_slice(b);
    out
}
