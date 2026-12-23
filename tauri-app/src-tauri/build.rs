// tauri-build hard-fails on Windows when icons/icon.ico is missing
// ("`icons/icon.ico` not found; required for generating a Windows
// Resource file"). The binary icon was never committed, so generate a
// valid .ico here (dark tile + red play triangle, site colours) before
// tauri_build runs. If a real icon is committed later, it wins.
use std::path::Path;

fn write_icon(path: &Path) -> std::io::Result<()> {
    const W: u32 = 64;
    const H: u32 = 64;
    let mut pixels = Vec::with_capacity((W * H * 4) as usize);
    for y in (0..H).rev() {
        for x in 0..W {
            let in_triangle = x >= 22 && x <= 46 && (y as i32 - 32).abs() <= (46 - x as i32) / 2 + 2;
            let (b, g, r) = if in_triangle { (20u8, 9u8, 229u8) } else { (8u8, 5u8, 5u8) };
            pixels.extend_from_slice(&[b, g, r, 255]);
        }
    }
    let mask_row = ((W + 31) / 32) * 4;
    let mask = vec![0u8; (mask_row * H) as usize];
    let dib_size = 40 + pixels.len() + mask.len();
    let mut ico = Vec::new();
    for v in [0u16, 1, 1] { ico.extend_from_slice(&v.to_le_bytes()); }
    ico.push(W as u8); ico.push(H as u8); ico.push(0); ico.push(0);
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&32u16.to_le_bytes());
    ico.extend_from_slice(&(dib_size as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(&40u32.to_le_bytes());
    ico.extend_from_slice(&(W as i32).to_le_bytes());
    ico.extend_from_slice(&((2 * H) as i32).to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&32u16.to_le_bytes());
    ico.extend_from_slice(&0u32.to_le_bytes());
    ico.extend_from_slice(&((pixels.len() + mask.len()) as u32).to_le_bytes());
    ico.extend_from_slice(&[0u8; 16]);
    ico.extend_from_slice(&pixels);
    ico.extend_from_slice(&mask);
    if let Some(dir) = path.parent() { std::fs::create_dir_all(dir)?; }
    std::fs::write(path, ico)
}

fn main() {
    let icon = Path::new("icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/icon.ico");
    if !icon.exists() {
        if let Err(e) = write_icon(icon) { panic!("failed to generate icons/icon.ico: {}", e); }
    }
    tauri_build::build()
}
