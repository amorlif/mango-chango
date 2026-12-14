use crate::types::Drive;

pub fn list_drives() -> Result<Vec<Drive>, String> {
    #[cfg(target_os = "linux")]
    {
        linux_drives()
    }
    #[cfg(target_os = "windows")]
    {
        windows_drives()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Err("Пока только Windows и Linux.".into())
    }
}

#[cfg(target_os = "linux")]
fn linux_drives() -> Result<Vec<Drive>, String> {
    use std::fs;
    use std::path::PathBuf;

    let mut out = Vec::new();
    let block = match fs::read_dir("/sys/block") {
        Ok(d) => d,
        Err(e) => return Err(format!("Нет /sys/block: {e}")),
    };

    let system_dev = system_disk_linux();

    for entry in block.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("loop")
            || name.starts_with("ram")
            || name.starts_with("sr")
            || name.starts_with("dm-")
            || name.starts_with("zram")
            || name.starts_with("nvme") && name.contains('p')
        {
            continue;
        }

        let base = PathBuf::from("/sys/block").join(&name);
        let removable = fs::read_to_string(base.join("removable"))
            .unwrap_or_default()
            .trim()
            == "1";
        let size_sectors: u64 = fs::read_to_string(base.join("size"))
            .unwrap_or_else(|_| "0".into())
            .trim()
            .parse()
            .unwrap_or(0);
        let size = size_sectors.saturating_mul(512);
        if size == 0 {
            continue;
        }

        let mut bus = fs::read_to_string(base.join("device/uevent"))
            .unwrap_or_default()
            .lines()
            .find_map(|l| l.strip_prefix("DRIVER=").map(|s| s.to_string()))
            .unwrap_or_else(|| "disk".into());

        if let Ok(link) = fs::read_link(base.join("device")) {
            let s = link.to_string_lossy();
            if s.contains("usb") {
                bus = "usb".into();
            }
        }

        let model = fs::read_to_string(base.join("device/model"))
            .or_else(|_| fs::read_to_string(base.join("device/name")))
            .unwrap_or_else(|_| name.clone())
            .trim()
            .to_string();

        let id = format!("/dev/{name}");
        if system_dev.as_ref() == Some(&id) {
            continue;
        }

        let usbish = removable || bus == "usb";
        if !usbish {
            continue;
        }

        let mounted = fs::read_to_string("/proc/mounts")
            .unwrap_or_default()
            .lines()
            .any(|l| l.split_whitespace().next().is_some_and(|d| d.starts_with(&id)));

        out.push(Drive {
            id,
            name: if model.is_empty() {
                name
            } else {
                model
            },
            size,
            bus,
            removable,
            system: false,
            mounted,
        });
    }

    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

#[cfg(target_os = "linux")]
fn system_disk_linux() -> Option<String> {
    use std::fs;
    let mounts = fs::read_to_string("/proc/mounts").ok()?;
    let src = mounts.lines().find_map(|l| {
        let mut p = l.split_whitespace();
        let dev = p.next()?;
        let mp = p.next()?;
        if mp == "/" {
            Some(dev.to_string())
        } else {
            None
        }
    })?;
    let base = src
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .trim_end_matches('p');
    if base.starts_with("/dev/") {
        Some(base.to_string())
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
fn windows_drives() -> Result<Vec<Drive>, String> {
    use std::process::Command;
    let script = r#"
$ErrorActionPreference = 'Stop'
$sys = $null
try { $sys = (Get-Partition -DriveLetter (Get-PSDrive -PSProvider FileSystem | Where-Object { $_.Used -ne $null } | Select-Object -First 1).Name.Trim(':') -ErrorAction SilentlyContinue).DiskNumber } catch {}
try {
  $c = Get-Partition -DriveLetter C -ErrorAction SilentlyContinue
  if ($c) { $sys = $c.DiskNumber }
} catch {}
Get-CimInstance Win32_DiskDrive | ForEach-Object {
  $isUsb = $_.InterfaceType -eq 'USB' -or $_.PNPDeviceID -match 'USB' -or $_.MediaType -match 'Removable'
  if (-not $isUsb) { return }
  $idx = $_.Index
  if ($sys -ne $null -and $idx -eq $sys) { return }
  [pscustomobject]@{
    id = $_.DeviceID
    name = $_.Model
    size = [int64]($_.Size)
    bus = 'usb'
    removable = $true
    system = $false
    mounted = $true
  }
} | ConvertTo-Json -Compress
"#;
    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", script])
        .output()
        .map_err(|e| format!("PowerShell: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() || text == "null" {
        return Ok(vec![]);
    }
    if text.starts_with('[') {
        serde_json::from_str(&text).map_err(|e| format!("Разбор дисков: {e}"))
    } else {
        let one: Drive = serde_json::from_str(&text).map_err(|e| format!("Разбор дисков: {e}"))?;
        Ok(vec![one])
    }
}

pub fn still_safe(drive_id: &str) -> Result<Drive, String> {
    let drives = list_drives()?;
    drives
        .into_iter()
        .find(|d| d.id == drive_id)
        .ok_or_else(|| {
            "Эта флешка пропала из списка. Не пишу вслепую — воткни снова и обнови диски.".into()
        })
}
