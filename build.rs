// Generates the low-res app icon and embeds it in the exe, so the taskbar and
// pinned shortcuts show it instead of a browser icon.
#[path = "src/icon.rs"]
mod icon;

use std::{env, fs, path::PathBuf};

fn ico(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&s| {
            let rgba = icon::rgba(s);
            let mask_row = ((s + 31) / 32 * 4) as usize;
            let mut b = Vec::new();
            // BITMAPINFOHEADER (height doubled: colour + AND mask).
            for v in [40u32, s, s * 2] {
                b.extend_from_slice(&v.to_le_bytes());
            }
            b.extend_from_slice(&1u16.to_le_bytes());
            b.extend_from_slice(&32u16.to_le_bytes());
            b.extend_from_slice(&[0u8; 24]);
            // BGRA, bottom-up.
            for y in (0..s).rev() {
                for x in 0..s {
                    let i = ((y * s + x) * 4) as usize;
                    b.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
                }
            }
            b.extend(std::iter::repeat(0u8).take(mask_row * s as usize));
            b
        })
        .collect();

    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, img) in sizes.iter().zip(&images) {
        out.extend_from_slice(&[*s as u8, *s as u8, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(img.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        out.extend(img);
    }
    out
}

/// rc.exe usually isn't on PATH outside a VS dev prompt: take the newest Windows SDK one.
fn find_rc() -> Option<PathBuf> {
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = fs::read_dir(&kits)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join(r"x64\rc.exe").is_file())
        .collect();
    versions.sort();
    versions.pop().map(|p| p.join(r"x64\rc.exe"))
}

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    if env::var_os("RC").is_none() {
        if let Some(rc) = find_rc() {
            env::set_var("RC", rc);
        }
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ico_path = out.join("app.ico");
    fs::write(&ico_path, ico(&[16, 32])).unwrap();
    let rc_path = out.join("app.rc");
    let escaped = ico_path.display().to_string().replace('\\', "\\\\");
    fs::write(&rc_path, format!("1 ICON \"{escaped}\"\n")).unwrap();
    embed_resource::compile(&rc_path, embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}
