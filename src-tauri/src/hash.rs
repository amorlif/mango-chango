use std::fs::File;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};

use md5::Md5;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

use crate::types::{HashResult, LogEvent, ProgressEvent};

pub fn hash_iso(
    app: &AppHandle,
    path: &str,
    cancel: &AtomicBool,
) -> Result<HashResult, String> {
    let mut file = File::open(path).map_err(|e| format!("Не открыть ISO: {e}"))?;
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    let mut sha = Sha256::new();
    let mut md = Md5::new();
    let mut buf = vec![0u8; 1024 * 1024];
    let mut current = 0u64;

    emit_log(app, "info", "Считаю SHA-256 и MD5…");

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Проверку остановили.".into());
        }
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
        md.update(&buf[..n]);
        current += n as u64;
        if current == n as u64 || current % (8 * 1024 * 1024) < n as u64 || current == size {
            let _ = app.emit(
                "progress",
                ProgressEvent {
                    phase: "hash".into(),
                    current,
                    total: size,
                    message: "Проверка образа".into(),
                },
            );
        }
    }

    let sha256 = hex::encode(sha.finalize());
    let md5 = hex::encode(md.finalize());
    emit_log(
        app,
        "ok",
        &format!("SHA-256 {sha256}"),
    );
    emit_log(app, "ok", &format!("MD5     {md5}"));

    Ok(HashResult {
        sha256,
        md5,
        size,
    })
}

pub fn emit_log(app: &AppHandle, level: &str, message: &str) {
    let _ = app.emit(
        "log",
        LogEvent {
            level: level.into(),
            message: message.into(),
        },
    );
}
