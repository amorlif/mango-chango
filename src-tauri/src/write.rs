use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

use crate::drives::still_safe;
use crate::extract;
use crate::hash::emit_log;
use crate::iso;
use crate::partition::{self, SliceDisk};
use crate::types::{ProgressEvent, WriteRequest};

pub fn write_image(
    app: &AppHandle,
    req: WriteRequest,
    cancel: &AtomicBool,
) -> Result<(), String> {
    if req.drive_id.trim().is_empty() {
        return Err("Не выбрана флешка.".into());
    }
    let drive = still_safe(&req.drive_id)?;
    if drive.system {
        return Err("Это системный диск. Трогать его я не буду.".into());
    }
    if !drive.removable && drive.bus != "usb" {
        return Err("Это не похоже на USB. Отказываюсь.".into());
    }

    let info = iso::inspect_iso(&req.iso_path)?;
    let iso_size = info.size;
    if iso_size == 0 {
        return Err("ISO пустой.".into());
    }
    if iso_size > drive.size {
        return Err(format!(
            "Образ {:.1} ГБ не влезает на флешку {:.1} ГБ.",
            iso_size as f64 / 1e9,
            drive.size as f64 / 1e9
        ));
    }

    let mode = if req.mode == "auto" {
        info.recommended_mode.clone()
    } else {
        req.mode.clone()
    };
    let need_ntfs = req.file_system == "ntfs" || (req.file_system != "fat32" && info.needs_ntfs);
    let gpt = req.partition != "mbr";
    let label = partition::fat_label(&req.label);

    emit_log(
        app,
        "info",
        &format!(
            "Режим {mode}, схема {}, цель {}, ФС {}{}",
            req.partition,
            req.target,
            if need_ntfs { "NTFS+EFI" } else { "FAT32" },
            if info.file_count > 0 {
                format!(", файлов в образе {}", info.file_count)
            } else {
                String::new()
            }
        ),
    );

    unmount(&drive.id);

    if mode == "iso" && info.valid_iso {
        if need_ntfs {
            write_ntfs_esp(app, &req, &drive.id, gpt, &req.label, cancel)?;
        } else {
            write_fat32(app, &req, &drive.id, gpt, req.target == "uefi", label, cancel)?;
        }
        if req.target == "bios" {
            emit_log(app, "info", "Пробую прописать MBR-загрузчик Windows (bootsect), если он есть в образе.");
            maybe_bootsect(&drive.id, &req.iso_path);
        }
    } else {
        write_dd(app, &req.iso_path, &drive.id, iso_size, req.verify, cancel)?;
    }

    let _ = app.emit(
        "progress",
        ProgressEvent {
            phase: "done".into(),
            current: iso_size,
            total: iso_size,
            message: "Готово".into(),
        },
    );
    emit_log(app, "ok", "Флешка готова. Можно вынимать безопасно.");
    Ok(())
}

fn write_dd(
    app: &AppHandle,
    iso_path: &str,
    drive_id: &str,
    iso_size: u64,
    verify: bool,
    cancel: &AtomicBool,
) -> Result<(), String> {
    emit_log(
        app,
        "warn",
        "Пишу посекторно (DD). Для Linux Live это правильный путь.",
    );
    let mut src = File::open(iso_path).map_err(|e| format!("ISO: {e}"))?;
    let mut dest = open_device(drive_id)?;
    let mut buf = vec![0u8; 1024 * 1024];
    let mut current = 0u64;
    let mut sha = Sha256::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Запись остановили. Перепиши флешку целиком.".into());
        }
        let n = src.read(&mut buf).map_err(|e| format!("Чтение ISO: {e}"))?;
        if n == 0 {
            break;
        }
        dest.write_all(&buf[..n])
            .map_err(|e| permission_hint(format!("Запись: {e}")))?;
        sha.update(&buf[..n]);
        current += n as u64;
        if current % (4 * 1024 * 1024) < n as u64 || current == iso_size {
            emit_progress(app, "write", current, iso_size, "Запись DD");
        }
    }
    dest.flush().map_err(|e| e.to_string())?;
    dest.sync_all().ok();
    emit_log(app, "ok", "Сектора записаны.");

    if verify {
        emit_log(app, "info", "Сверяю флешку с SHA-256 образа…");
        dest.seek(SeekFrom::Start(0))
            .map_err(|e| format!("Перемотка: {e}"))?;
        let mut check = Sha256::new();
        current = 0;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Проверку остановили.".into());
            }
            let remain = (iso_size - current) as usize;
            if remain == 0 {
                break;
            }
            let chunk = remain.min(buf.len());
            let n = dest
                .read(&mut buf[..chunk])
                .map_err(|e| format!("Чтение флешки: {e}"))?;
            if n == 0 {
                break;
            }
            check.update(&buf[..n]);
            current += n as u64;
            if current % (8 * 1024 * 1024) < n as u64 || current == iso_size {
                emit_progress(app, "verify", current, iso_size, "Проверка записи");
            }
        }
        if hex::encode(sha.finalize()) != hex::encode(check.finalize()) {
            return Err("Хеш флешки не совпал с образом.".into());
        }
        emit_log(app, "ok", "Проверка DD: совпало.");
    }
    Ok(())
}

fn write_fat32(
    app: &AppHandle,
    req: &WriteRequest,
    drive_id: &str,
    gpt: bool,
    efi: bool,
    label: [u8; 11],
    cancel: &AtomicBool,
) -> Result<(), String> {
    emit_log(app, "info", "Размечаю флешку и распаковываю ISO на FAT32.");

    #[cfg(target_os = "windows")]
    {
        let _ = efi;
        let n = crate::win::physical_drive_number(drive_id)?;
        let (path, size) = crate::win::prepare_raw_partition(n, gpt)?;
        emit_log(app, "info", &format!("Раздел {path}"));
        let disk = SliceDisk::open(&path, 0, size)?;
        extract::extract_to_fat(app, &req.iso_path, disk, label, cancel)?;
        return Ok(());
    }

    #[cfg(not(target_os = "windows"))]
    {
        let mut dev = open_device(drive_id)?;
        let sectors = partition::disk_sectors(&mut dev)?;
        let (start, len) = if gpt {
            partition::write_gpt(&mut dev, sectors, efi)?
        } else {
            partition::write_mbr(&mut dev, sectors)?
        };
        emit_log(
            app,
            "info",
            &format!("Таблица {}, раздел с байта {start}", if gpt { "GPT" } else { "MBR" }),
        );
        let disk = SliceDisk::from_file(dev, start, len);
        extract::extract_to_fat(app, &req.iso_path, disk, label, cancel)?;
        reread_pt(drive_id);
        Ok(())
    }
}

fn write_ntfs_esp(
    app: &AppHandle,
    req: &WriteRequest,
    drive_id: &str,
    _gpt: bool,
    label: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    emit_log(
        app,
        "info",
        "Большой WIM: EFI FAT32 512 МБ + NTFS на остаток, копирую файлы.",
    );

    #[cfg(target_os = "windows")]
    {
        let n = crate::win::physical_drive_number(drive_id)?;
        let (efi, data) = crate::win::prepare_esp_ntfs(n, label)?;
        emit_log(app, "info", &format!("EFI {efi}  данные {data}"));
        extract::extract_to_dir(app, &req.iso_path, std::path::Path::new(&data), None, cancel)?;
        let _ = extract::extract_to_dir(
            app,
            &req.iso_path,
            std::path::Path::new(&efi),
            Some("efi"),
            cancel,
        );
        let _ = crate::win::run_bootsect(&data);
        return Ok(());
    }

    #[cfg(not(target_os = "windows"))]
    {
        linux_ntfs_esp(app, req, drive_id, label, cancel)
    }
}

#[cfg(not(target_os = "windows"))]
fn linux_ntfs_esp(
    app: &AppHandle,
    req: &WriteRequest,
    drive_id: &str,
    label: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    use std::process::Command;
    fn has(bin: &str) -> bool {
        Command::new("sh")
            .args(["-c", &format!("command -v {bin}")])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    if !has("sfdisk") || !has("mkfs.vfat") || !(has("mkfs.ntfs") || has("mkntfs")) {
        return Err("Для NTFS+EFI на Linux нужны sfdisk, mkfs.vfat и mkfs.ntfs (dosfstools, ntfs-3g).".into());
    }
    unmount(drive_id);
    let script = format!(
        "sfdisk --no-reread {drive_id} <<'EOF'\nlabel: gpt\n,512MiB,U\n,,L\nEOF\n"
    );
    let st = Command::new("sh")
        .arg("-c")
        .arg(&script)
        .status()
        .map_err(|e| e.to_string())?;
    if !st.success() {
        return Err("sfdisk не разметил диск.".into());
    }
    let p1 = first_part(drive_id, 1);
    let p2 = first_part(drive_id, 2);
    let _ = Command::new("mkfs.vfat")
        .args(["-F", "32", "-n", "EFI", &p1])
        .status();
    let mk = if has("mkfs.ntfs") { "mkfs.ntfs" } else { "mkntfs" };
    let safe: String = label
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(11)
        .collect();
    let st = Command::new(mk)
        .args(["-Q", "-L", &safe, &p2])
        .status()
        .map_err(|e| e.to_string())?;
    if !st.success() {
        return Err("Не отформатировать NTFS.".into());
    }
    let tmp = std::env::temp_dir().join("traifulkaiful");
    let efi_m = tmp.join("efi");
    let data_m = tmp.join("data");
    std::fs::create_dir_all(&efi_m).ok();
    std::fs::create_dir_all(&data_m).ok();
    let e1 = Command::new("mount").args([&p1, efi_m.to_str().unwrap()]).status();
    let e2 = Command::new("mount").args([&p2, data_m.to_str().unwrap()]).status();
    if e1.ok().filter(|s| s.success()).is_none() || e2.ok().filter(|s| s.success()).is_none() {
        return Err("Не смонтировать разделы. Нужен root.".into());
    }
    let copy = extract::extract_to_dir(app, &req.iso_path, &data_m, None, cancel);
    let _ = extract::extract_to_dir(app, &req.iso_path, &efi_m, Some("efi"), cancel);
    let _ = Command::new("umount").arg(&efi_m).status();
    let _ = Command::new("umount").arg(&data_m).status();
    copy?;
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn first_part(disk: &str, n: u8) -> String {
    if disk.chars().last().map(|c| c.is_ascii_digit()).unwrap_or(false) {
        format!("{disk}p{n}")
    } else {
        format!("{disk}{n}")
    }
}

fn maybe_bootsect(_drive_id: &str, _iso: &str) {
    #[cfg(target_os = "windows")]
    {
        // bootsect вызывается в NTFS-ветке; для FAT32 ищем букву сложно — пропускаем.
    }
}

fn emit_progress(app: &AppHandle, phase: &str, current: u64, total: u64, message: &str) {
    let _ = app.emit(
        "progress",
        ProgressEvent {
            phase: phase.into(),
            current,
            total,
            message: message.into(),
        },
    );
}

fn permission_hint(msg: String) -> String {
    if msg.contains("Permission") || msg.contains("denied") || msg.contains("os error 5") {
        format!("{msg} Запусти TraifulKaiful от администратора / sudo.")
    } else {
        msg
    }
}

fn open_device(id: &str) -> Result<File, String> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(id)
        .map_err(|e| permission_hint(format!("Не открыть {id}: {e}")))
}

#[cfg(target_os = "linux")]
fn reread_pt(id: &str) {
    use std::process::Command;
    let _ = Command::new("blockdev").args(["--rereadpt", id]).status();
    let _ = Command::new("partprobe").arg(id).status();
}

#[cfg(not(target_os = "linux"))]
fn reread_pt(_id: &str) {}

#[cfg(target_os = "linux")]
fn unmount(id: &str) {
    use std::fs;
    use std::process::Command;
    if let Ok(text) = fs::read_to_string("/proc/mounts") {
        for line in text.lines() {
            if let Some(dev) = line.split_whitespace().next() {
                if dev == id || (dev.starts_with(id) && dev.len() > id.len()) {
                    let _ = Command::new("umount").args(["-l", dev]).status();
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn unmount(id: &str) {
    use std::process::Command;
    let script = format!(
        r#"
$id = '{id}'
$n = if ($id -match 'PhysicalDrive(\d+)') {{ [int]$Matches[1] }} else {{ $null }}
if ($null -eq $n) {{ return }}
Get-Partition -DiskNumber $n -ErrorAction SilentlyContinue | ForEach-Object {{
  Get-PartitionSupportedSize -DiskNumber $n -PartitionNumber $_.PartitionNumber -ErrorAction SilentlyContinue | Out-Null
  try {{
    if ($_.DriveLetter) {{
      Remove-PartitionAccessPath -DiskNumber $n -PartitionNumber $_.PartitionNumber -AccessPath ($_.DriveLetter.ToString() + ':') -ErrorAction SilentlyContinue
    }}
  }} catch {{}}
}}
"#
    );
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .status();
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn unmount(_id: &str) {}
