#![cfg(target_os = "windows")]

use std::process::Command;

pub fn physical_drive_number(id: &str) -> Result<u32, String> {
    let lower = id.to_ascii_lowercase().replace('/', "\\");
    let key = "physicaldrive";
    if let Some(idx) = lower.rfind(key) {
        return lower[idx + key.len()..]
            .trim_matches(|c: char| !c.is_ascii_digit())
            .parse()
            .map_err(|_| format!("Не понял номер диска: {id}"));
    }
    Err(format!("Жду \\\\.\\PhysicalDriveN, а не {id}"))
}

fn ps(script: &str) -> Result<String, String> {
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .output()
        .map_err(|e| format!("PowerShell: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !output.status.success() {
        return Err(if stderr.is_empty() { stdout } else { stderr });
    }
    Ok(stdout)
}

pub fn prepare_raw_partition(disk: u32, gpt: bool) -> Result<(String, u64), String> {
    let style = if gpt { "GPT" } else { "MBR" };
    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
$n = {disk}
$d = Get-Disk -Number $n
if ($d.IsSystem -or $d.IsBoot) {{ throw 'Системный диск. Стоп.' }}
if ($d.BusType -ne 'USB' -and $d.BusType -ne 'SD') {{ throw "Шина $($d.BusType), не USB." }}
Set-Disk -Number $n -IsReadOnly $false -ErrorAction SilentlyContinue
Set-Disk -Number $n -IsOffline $false -ErrorAction SilentlyContinue
Get-Disk -Number $n | Get-Partition -ErrorAction SilentlyContinue | ForEach-Object {{
  try {{ Remove-Partition -DiskNumber $n -PartitionNumber $_.PartitionNumber -Confirm:$false }} catch {{}}
}}
Clear-Disk -Number $n -RemoveData -RemoveOEM -Confirm:$false
Initialize-Disk -Number $n -PartitionStyle {style}
$p = New-Partition -DiskNumber $n -UseMaximumSize
$p | Add-PartitionAccessPath -AssignDriveLetter:$false -ErrorAction SilentlyContinue | Out-Null
$path = '\\.\Harddisk{disk}Partition' + $p.PartitionNumber
$size = [int64]$p.Size
Write-Output "$path|$size"
"#
    );
    let out = ps(&script)?;
    let (path, size) = out.split_once('|').ok_or_else(|| format!("Нет пути раздела: {out}"))?;
    let size: u64 = size.trim().parse().unwrap_or(0);
    if size < 64 * 1024 * 1024 {
        return Err("Раздел получился слишком маленький.".into());
    }
    Ok((path.trim().to_string(), size))
}

pub fn prepare_esp_ntfs(disk: u32, label: &str) -> Result<(String, String), String> {
    let safe: String = label
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(11)
        .collect();
    let label = if safe.is_empty() { "TRAIFUL".into() } else { safe };
    let script = format!(
        r#"
$ErrorActionPreference = 'Stop'
$n = {disk}
$d = Get-Disk -Number $n
if ($d.IsSystem -or $d.IsBoot) {{ throw 'Системный диск. Стоп.' }}
Set-Disk -Number $n -IsReadOnly $false -ErrorAction SilentlyContinue
Set-Disk -Number $n -IsOffline $false
Get-Partition -DiskNumber $n -ErrorAction SilentlyContinue | ForEach-Object {{
  try {{ Remove-Partition -DiskNumber $n -PartitionNumber $_.PartitionNumber -Confirm:$false }} catch {{}}
}}
Clear-Disk -Number $n -RemoveData -RemoveOEM -Confirm:$false
Initialize-Disk -Number $n -PartitionStyle GPT
$efi = New-Partition -DiskNumber $n -Size 512MB -GptType '{{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}}'
Format-Volume -Partition $efi -FileSystem FAT32 -NewFileSystemLabel EFI -Confirm:$false | Out-Null
$efi | Add-PartitionAccessPath -AssignDriveLetter
$data = New-Partition -DiskNumber $n -UseMaximumSize -GptType '{{ebd0a0a2-b9e5-4433-87c0-68b6b72699c7}}'
Format-Volume -Partition $data -FileSystem NTFS -NewFileSystemLabel '{label}' -Confirm:$false | Out-Null
$data | Add-PartitionAccessPath -AssignDriveLetter
Start-Sleep -Seconds 2
$e = (Get-Partition -DiskNumber $n -PartitionNumber $efi.PartitionNumber).DriveLetter
$t = (Get-Partition -DiskNumber $n -PartitionNumber $data.PartitionNumber).DriveLetter
if (-not $e -or -not $t) {{ throw 'Нет букв дисков после разметки.' }}
Write-Output "$e|$t"
"#
    );
    let out = ps(&script)?;
    let (e, t) = out.split_once('|').ok_or_else(|| format!("Нет букв: {out}"))?;
    Ok((format!("{}:\\", e.trim()), format!("{}:\\", t.trim())))
}

pub fn run_bootsect(data_root: &str) -> Result<(), String> {
    let script = format!(
        r#"
$ErrorActionPreference = 'SilentlyContinue'
$root = '{data_root}'
$bs = Join-Path $root 'boot\bootsect.exe'
if (Test-Path $bs) {{
  & $bs /nt60 $root /force /mbr | Out-Null
}}
"#
    );
    let _ = ps(&script);
    Ok(())
}
