//! Header-only FLACs from recipes, shared by the tests of several crates
//! (`common/mod.rs` re-exports them; the app's tests include this file alone).
#![allow(dead_code)]

use std::fs;
use std::path::Path;

use serde_json::Value;

// ---------- FLAC recipes (the same bytes the golden generator wrote) ----------

pub fn flac_bytes(tags: &[(String, String)], seconds: u64, padding: usize) -> Vec<u8> {
    let total = 44100 * seconds;
    let mut si = Vec::new();
    si.extend_from_slice(&4096u16.to_be_bytes());
    si.extend_from_slice(&4096u16.to_be_bytes());
    si.extend_from_slice(&[0; 6]);
    let packed: u64 = (44100u64 << 44) | (1 << 41) | (15 << 36) | total;
    si.extend_from_slice(&packed.to_be_bytes());
    si.extend_from_slice(&[0; 16]);
    let vendor = b"fsops-golden";
    let mut vc = Vec::new();
    vc.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    vc.extend_from_slice(vendor);
    vc.extend_from_slice(&(tags.len() as u32).to_le_bytes());
    for (k, v) in tags {
        let e = format!("{k}={v}");
        vc.extend_from_slice(&(e.len() as u32).to_le_bytes());
        vc.extend_from_slice(e.as_bytes());
    }
    let mut blocks: Vec<(u8, Vec<u8>)> = vec![(0, si), (4, vc)];
    if padding > 0 {
        blocks.push((1, vec![0; padding]));
    }
    let mut out = b"fLaC".to_vec();
    let n = blocks.len();
    for (i, (code, body)) in blocks.into_iter().enumerate() {
        out.push(if i + 1 == n { code | 0x80 } else { code });
        out.extend_from_slice(&(body.len() as u32).to_be_bytes()[1..]);
        out.extend_from_slice(&body);
    }
    out
}

/// Build one album of the golden's recipe (`{"dir", "files": [...]}`).
pub fn build_album(lib: &Path, album: &Value) {
    let d = lib.join(album["dir"].as_str().unwrap());
    fs::create_dir_all(&d).unwrap();
    for f in album["files"].as_array().unwrap() {
        let p = d.join(f["name"].as_str().unwrap());
        if let Some(t) = f.get("text") {
            fs::write(&p, t.as_str().unwrap()).unwrap();
            continue;
        }
        let tags: Vec<(String, String)> = f["tags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|kv| {
                (
                    kv[0].as_str().unwrap().to_string(),
                    kv[1].as_str().unwrap().to_string(),
                )
            })
            .collect();
        let bytes = flac_bytes(
            &tags,
            f["seconds"].as_u64().unwrap_or(3),
            f["padding"].as_u64().unwrap_or(0) as usize,
        );
        fs::write(&p, bytes).unwrap();
    }
}
