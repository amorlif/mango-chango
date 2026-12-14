use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::types::IsoInfo;

const SECTOR: u64 = 2048;

#[derive(Clone, Debug)]
pub struct IsoEntry {
    pub path: String,
    pub lba: u32,
    pub size: u64,
    pub is_dir: bool,
}

pub fn inspect_iso(path: &str) -> Result<IsoInfo, String> {
    let p = Path::new(path);
    let name = p
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("образ.iso")
        .to_string();

    let mut file = File::open(path).map_err(|e| format!("Не открыть ISO: {e}"))?;
    let size = file
        .metadata()
        .map_err(|e| format!("Нет размера файла: {e}"))?
        .len();

    let mut mbr = [0u8; 512];
    file.read_exact(&mut mbr)
        .map_err(|_| "Файл короче 512 байт — это не образ.".to_string())?;
    let hybrid_mbr = mbr[510] == 0x55 && mbr[511] == 0xAA;

    let mut pvd = [0u8; 2048];
    file.seek(SeekFrom::Start(16 * SECTOR))
        .map_err(|e| format!("Не прочитать ISO9660: {e}"))?;
    let valid_iso = file.read_exact(&mut pvd).is_ok() && &pvd[1..6] == b"CD001";

    let volume_id = if valid_iso {
        String::from_utf8_lossy(&pvd[40..72]).trim().to_string()
    } else {
        String::new()
    };

    let entries = if valid_iso {
        list_entries(path).unwrap_or_default()
    } else {
        Vec::new()
    };

    let max_file_size = entries
        .iter()
        .filter(|e| !e.is_dir)
        .map(|e| e.size)
        .max()
        .unwrap_or(0);
    let file_count = entries.iter().filter(|e| !e.is_dir).count() as u32;
    let needs_ntfs = max_file_size >= 4 * 1024 * 1024 * 1024 - 1;

    let names = entries
        .iter()
        .map(|e| e.path.to_ascii_uppercase())
        .collect::<Vec<_>>()
        .join("\n");

    let mut looks_like_windows = names.contains("SOURCES")
        || names.contains("BOOTMGR")
        || names.contains("INSTALL.WIM")
        || names.contains("INSTALL.ESD")
        || names.contains("SETUP.EXE");
    let mut looks_like_linux = names.contains("ISOLINUX")
        || names.contains("CASPER")
        || names.contains("ARCHISO")
        || names.contains("SQUASHFS")
        || names.contains("GRUB");
    let mut has_efi =
        names.contains("EFI") || names.contains("BOOTX64.EFI") || names.contains("BOOT/GRUB");

    if entries.is_empty() {
        let mut head = vec![0u8; (size.min(4 * 1024 * 1024)) as usize];
        file.seek(SeekFrom::Start(0)).ok();
        let n = file.read(&mut head).unwrap_or(0);
        head.truncate(n);
        let scan = String::from_utf8_lossy(&head).to_ascii_uppercase();
        looks_like_windows |= contains_any(&scan, &["SOURCES", "INSTALL.WIM", "BOOTMGR", "SETUP.EXE"]);
        looks_like_linux |= contains_any(
            &scan,
            &["ISOLINUX", "CASPER", "ARCHISO", "SQUASHFS", "GRUB"],
        );
        has_efi |= scan.contains("EFI") || scan.contains("BOOTX64.EFI");
    }

    let kind = if looks_like_windows {
        "windows"
    } else if looks_like_linux {
        "linux"
    } else if valid_iso {
        "iso"
    } else {
        "unknown"
    };

    let mut notes = Vec::new();
    if !valid_iso {
        notes.push("Это не ISO9660. Остаётся посекторная запись, если ты уверен в файле.".into());
    }
    if hybrid_mbr {
        notes.push("Гибридный MBR: Linux Live лучше писать режимом DD.".into());
    }
    if looks_like_windows {
        notes.push("Windows: пишу файлами на FAT32/NTFS с GPT, как Rufus в ISO-режиме. Так установщик грузится в UEFI.".into());
    }
    if needs_ntfs {
        notes.push("В образе есть файл больше 4 ГБ. FAT32 его не возьмёт — будет NTFS + маленький EFI.".into());
    }
    if looks_like_linux && hybrid_mbr {
        notes.push("Linux с гибридом: DD копирует диск 1-в-1 и обычно сразу грузится.".into());
    }

    let recommended_mode = if looks_like_windows && valid_iso {
        "iso"
    } else if hybrid_mbr || looks_like_linux {
        "dd"
    } else if valid_iso {
        "iso"
    } else {
        "dd"
    };


    Ok(IsoInfo {
        path: path.to_string(),
        name,
        size,
        valid_iso,
        hybrid_mbr,
        volume_id,
        kind: kind.into(),
        has_efi,
        looks_like_windows,
        looks_like_linux,
        recommended_mode: recommended_mode.into(),
        notes,
        max_file_size,
        file_count,
        needs_ntfs,
    })
}

pub fn list_entries(path: &str) -> Result<Vec<IsoEntry>, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let root = find_root(&mut file)?;
    let mut out = Vec::new();
    walk(&mut file, root.lba, root.size, "", &mut out)?;
    Ok(out)
}

struct Root {
    lba: u32,
    size: u64,
}

fn find_root(file: &mut File) -> Result<Root, String> {
    for sector in 16..32u64 {
        let mut rec = [0u8; 2048];
        file.seek(SeekFrom::Start(sector * SECTOR))
            .map_err(|e| e.to_string())?;
        if file.read_exact(&mut rec).is_err() {
            break;
        }
        if &rec[1..6] != b"CD001" {
            continue;
        }
        if rec[0] == 2 && rec[88] == 0x25 && rec[89] == 0x2F {
            return dir_from_pvd(&rec);
        }
    }
    let mut rec = [0u8; 2048];
    file.seek(SeekFrom::Start(16 * SECTOR))
        .map_err(|e| e.to_string())?;
    file.read_exact(&mut rec).map_err(|e| e.to_string())?;
    if &rec[1..6] != b"CD001" {
        return Err("Нет ISO9660 PVD.".into());
    }
    dir_from_pvd(&rec)
}

fn dir_from_pvd(rec: &[u8]) -> Result<Root, String> {
    let d = &rec[156..156 + 34];
    if d[0] < 34 {
        return Err("Битая корневая запись ISO.".into());
    }
    Ok(Root {
        lba: u32::from_le_bytes(d[2..6].try_into().unwrap()),
        size: u32::from_le_bytes(d[10..14].try_into().unwrap()) as u64,
    })
}

fn walk(
    file: &mut File,
    lba: u32,
    size: u64,
    prefix: &str,
    out: &mut Vec<IsoEntry>,
) -> Result<(), String> {
    let mut buf = vec![0u8; size as usize];
    file.seek(SeekFrom::Start(lba as u64 * SECTOR))
        .map_err(|e| e.to_string())?;
    file.read_exact(&mut buf).map_err(|e| e.to_string())?;

    let mut i = 0usize;
    while i < buf.len() {
        let len = buf[i] as usize;
        if len == 0 {
            i = ((i / 2048) + 1) * 2048;
            continue;
        }
        if i + len > buf.len() {
            break;
        }
        let rec = &buf[i..i + len];
        let flags = rec[25];
        let ident_len = rec[32] as usize;
        if 33 + ident_len > rec.len() {
            break;
        }
        let ident = &rec[33..33 + ident_len];
        if ident == [0] || ident == [1] {
            i += len;
            continue;
        }
        let name = decode_ident(ident);
        if name.is_empty() {
            i += len;
            continue;
        }
        let child_lba = u32::from_le_bytes(rec[2..6].try_into().unwrap());
        let child_size = u32::from_le_bytes(rec[10..14].try_into().unwrap()) as u64;
        let is_dir = flags & 2 != 0;
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        out.push(IsoEntry {
            path: path.clone(),
            lba: child_lba,
            size: child_size,
            is_dir,
        });
        if is_dir {
            walk(file, child_lba, child_size, &path, out)?;
        }
        i += len;
    }
    Ok(())
}

fn decode_ident(ident: &[u8]) -> String {
    let raw = if ident.len() >= 2 && ident.len() % 2 == 0 && ident[0] == 0 {
        let u16s: Vec<u16> = ident
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .filter(|c| *c != 0)
            .collect();
        String::from_utf16_lossy(&u16s)
    } else {
        String::from_utf8_lossy(ident).to_string()
    };
    raw.split(';').next().unwrap_or("").trim().replace('\\', "/")
}

pub fn copy_file(iso: &mut File, entry: &IsoEntry, dest: &mut dyn Write) -> Result<(), String> {
    iso.seek(SeekFrom::Start(entry.lba as u64 * SECTOR))
        .map_err(|e| e.to_string())?;
    let mut left = entry.size;
    let mut buf = vec![0u8; 1024 * 1024];
    while left > 0 {
        let n = left.min(buf.len() as u64) as usize;
        iso.read_exact(&mut buf[..n]).map_err(|e| e.to_string())?;
        dest.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        left -= n as u64;
    }
    dest.flush().map_err(|e| e.to_string())?;
    Ok(())
}

fn contains_any(hay: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| hay.contains(n))
}
