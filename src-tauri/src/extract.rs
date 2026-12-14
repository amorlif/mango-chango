use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use fatfs::{FileSystem, FormatVolumeOptions, FsOptions};
use tauri::{AppHandle, Emitter};

use crate::iso::{self, IsoEntry};
use crate::partition::SliceDisk;
use crate::types::ProgressEvent;

pub fn extract_to_fat(
    app: &AppHandle,
    iso_path: &str,
    mut disk: SliceDisk,
    label: [u8; 11],
    cancel: &AtomicBool,
) -> Result<u64, String> {
    let opts = FormatVolumeOptions::new()
        .fat_type(fatfs::FatType::Fat32)
        .volume_label(label);
    fatfs::format_volume(&mut disk, opts).map_err(|e| format!("Формат FAT32: {e}"))?;
    disk.seek(std::io::SeekFrom::Start(0))
        .map_err(|e| e.to_string())?;
    let fs = FileSystem::new(&mut disk, FsOptions::new()).map_err(|e| format!("FAT: {e}"))?;
    let entries = iso::list_entries(iso_path)?;
    let total: u64 = entries.iter().filter(|e| !e.is_dir).map(|e| e.size).sum();
    let mut iso = File::open(iso_path).map_err(|e| e.to_string())?;
    let mut done = 0u64;

    {
        let root = fs.root_dir();
        for entry in &entries {
            if cancel.load(Ordering::Relaxed) {
                return Err("Распаковку остановили.".into());
            }
            if entry.is_dir {
                mkdir_fat(&root, &entry.path)?;
                continue;
            }
            if entry.size >= 4 * 1024 * 1024 * 1024 - 1 {
                return Err(format!(
                    "Файл {} больше 4 ГБ. FAT32 не подходит — нужен NTFS.",
                    entry.path
                ));
            }
            if let Some(parent) = parent_of(&entry.path) {
                mkdir_fat(&root, parent)?;
            }
            write_fat_file(&root, &mut iso, entry)?;
            done += entry.size;
            emit_copy(app, done, total.max(1));
        }
    }
    fs.unmount().map_err(|e| format!("закрытие FAT: {e}"))?;
    Ok(done)
}

pub fn extract_to_dir(
    app: &AppHandle,
    iso_path: &str,
    dest_root: &Path,
    only_prefix: Option<&str>,
    cancel: &AtomicBool,
) -> Result<u64, String> {
    fs::create_dir_all(dest_root).map_err(|e| e.to_string())?;
    let entries = iso::list_entries(iso_path)?;
    let filtered: Vec<&IsoEntry> = entries
        .iter()
        .filter(|e| match only_prefix {
            None => true,
            Some(p) => {
                let up = e.path.to_ascii_lowercase();
                let p = p.to_ascii_lowercase();
                up == p || up.starts_with(&format!("{p}/"))
            }
        })
        .collect();
    let total: u64 = filtered.iter().filter(|e| !e.is_dir).map(|e| e.size).sum();
    let mut iso = File::open(iso_path).map_err(|e| e.to_string())?;
    let mut done = 0u64;
    let sep = std::path::MAIN_SEPARATOR.to_string();

    for entry in filtered {
        if cancel.load(Ordering::Relaxed) {
            return Err("Копирование остановили.".into());
        }
        let dest = dest_root.join(entry.path.replace('/', &sep));
        if entry.is_dir {
            fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = File::create(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        iso::copy_file(&mut iso, entry, &mut out)?;
        done += entry.size;
        emit_copy(app, done, total.max(1));
    }
    Ok(done)
}

fn emit_copy(app: &AppHandle, current: u64, total: u64) {
    let _ = app.emit(
        "progress",
        ProgressEvent {
            phase: "write".into(),
            current,
            total,
            message: "Копирую файлы образа".into(),
        },
    );
}

fn parent_of(path: &str) -> Option<&str> {
    path.rfind('/').map(|i| &path[..i])
}

fn mkdir_fat<T: Read + Write + Seek>(root: &fatfs::Dir<T>, path: &str) -> Result<(), String> {
    let mut cur = root.clone();
    for part in path.split('/') {
        if part.is_empty() {
            continue;
        }
        cur = match cur.open_dir(part) {
            Ok(d) => d,
            Err(_) => {
                cur.create_dir(part)
                    .map_err(|e| format!("mkdir {part}: {e}"))?;
                cur.open_dir(part).map_err(|e| e.to_string())?
            }
        };
    }
    Ok(())
}

fn write_fat_file<T: Read + Write + Seek>(
    root: &fatfs::Dir<T>,
    iso: &mut File,
    entry: &IsoEntry,
) -> Result<(), String> {
    let mut cur = root.clone();
    let mut parts: Vec<&str> = entry.path.split('/').filter(|p| !p.is_empty()).collect();
    let file_name = parts.pop().ok_or("Пустой путь файла в ISO.")?;
    for part in parts {
        cur = cur
            .open_dir(part)
            .map_err(|e| format!("нет каталога {part}: {e}"))?;
    }
    let mut out = cur
        .create_file(file_name)
        .map_err(|e| format!("файл {file_name}: {e}"))?;
    iso::copy_file(iso, entry, &mut out)
}
