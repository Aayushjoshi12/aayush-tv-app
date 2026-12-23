#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

struct MpvChild(Mutex<Option<Child>>);

fn log_path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("AayushTV").join("app.log")
}
fn log(msg: &str) {
    let p = log_path();
    if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "[{}] {}", chrono_like(), msg);
    }
}
fn chrono_like() -> String {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string()).unwrap_or_default()
}
fn find_mpv() -> Result<PathBuf, String> {
    let exe_name = if cfg!(windows) { "mpv.exe" } else { "mpv" };
    let mut tried = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for c in [dir.join("mpv").join(exe_name), dir.join(exe_name)] {
                tried.push(c.display().to_string());
                if c.is_file() { return Ok(c); }
            }
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for d in std::env::split_paths(&paths) {
            let c = d.join(exe_name);
            if c.is_file() { return Ok(c); }
        }
    }
    Err(format!("mpv not found. Looked in: {}. Keep the mpv folder next to AayushTV.exe (unzip the whole folder, don't run from inside the zip).", tried.join(", ")))
}
fn safe_url(url: &str) -> Result<(), String> {
    if (url.starts_with("https://") || url.starts_with("http://"))
        && !url.contains('"') && !url.contains(char::is_whitespace) {
        Ok(())
    } else { Err(format!("Refused unsafe URL: {url}")) }
}

#[tauri::command]
fn open_external(url: String) -> Result<(), String> {
    safe_url(&url)?;
    log(&format!("open_external {url}"));
    #[cfg(windows)]
    let r = Command::new("rundll32").args(["url.dll,FileProtocolHandler", &url]).spawn();
    #[cfg(target_os = "macos")]
    let r = Command::new("open").arg(&url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = Command::new("xdg-open").arg(&url).spawn();
    r.map(|_| ()).map_err(|e| { log(&format!("open_external failed: {e}")); e.to_string() })
}

#[tauri::command]
fn play_native(state: tauri::State<MpvChild>, url: String, title: String) -> Result<String, String> {
    safe_url(&url)?;
    let mpv = find_mpv().map_err(|e| { log(&e); e })?;
    log(&format!("play_native title={title} url={url} mpv={}", mpv.display()));
    let mut guard = state.0.lock().unwrap();
    if let Some(mut old) = guard.take() { let _ = old.kill(); }
    let child = Command::new(&mpv)
        .args(["--no-config", "--force-window=yes", "--osc=yes", "--cache=yes",
               "--demuxer-max-bytes=64MiB", &format!("--title={title}"), &url])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().map_err(|e| {
            let m = format!("Could not start mpv ({}): {e}", mpv.display());
            log(&m); m
        })?;
    *guard = Some(child);
    Ok(format!("Playing in native player: {title}"))
}

#[tauri::command]
fn diagnostics() -> String {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    let mpv = match find_mpv() { Ok(p) => p.display().to_string(), Err(e) => e };
    format!("Aayush TV v4.0.0 (Tauri/Rust, bundled site UI)\nExe: {exe}\nmpv: {mpv}\nLog: {}\nBackend: minter.balenshah.tech + workers.dev\nPress Ctrl+Shift+D for this panel. Screenshot it if playback fails.",
        log_path().display())
}

#[tauri::command]
fn log_event(msg: String) { log(&msg); }

const BRIDGE: &str = r#"
(function(){
  if (window.__aayushBridge) return; window.__aayushBridge = true;
  const invoke = (c,a)=> window.__TAURI__ && window.__TAURI__.core.invoke(c,a);
  const origOpen = window.open.bind(window);
  window.open = function(url, ...rest){
    if (url && /^https?:/.test(url)) { invoke('open_external',{url:String(url)}); return null; }
    return origOpen(url, ...rest);
  };
  document.addEventListener('click', e=>{
    const a = e.target.closest && e.target.closest('a[target="_blank"]');
    if (a && /^https?:/.test(a.href)) { e.preventDefault(); invoke('open_external',{url:a.href}); }
  }, true);
  function toast(msg, url){
    let d = document.getElementById('aayush-toast');
    if (!d){ d=document.createElement('div'); d.id='aayush-toast';
      d.style.cssText='position:fixed;left:16px;bottom:16px;z-index:999999;background:#16161d;color:#fff;border:1px solid #e50914;border-radius:12px;padding:14px 16px;max-width:520px;font:14px system-ui;box-shadow:0 8px 30px #000a';
      document.body.appendChild(d); }
    d.innerHTML='';
    const p=document.createElement('div'); p.textContent=msg; d.appendChild(p);
    if (url){ const b=document.createElement('button'); b.textContent='▶ Try native player';
      b.style.cssText='margin-top:10px;background:#e50914;color:#fff;border:0;border-radius:8px;padding:9px 14px;cursor:pointer';
      b.onclick=()=>invoke('play_native',{url,title:document.title}).then(r=>p.textContent=r).catch(err=>p.textContent=String(err));
      d.appendChild(b); }
    const x=document.createElement('button'); x.textContent='✕';
    x.style.cssText='margin-left:8px;background:#333;color:#fff;border:0;border-radius:8px;padding:9px 12px;cursor:pointer';
    x.onclick=()=>d.remove(); d.appendChild(x);
  }
  document.addEventListener('error', e=>{
    const v=e.target;
    if (v && v.tagName==='VIDEO'){
      const src=v.currentSrc||v.src||'';
      const msg='Playback error in app player'+(v.error?(' (code '+v.error.code+')'):'')+'. '+(src?('Stream: '+src.slice(0,140)):'No stream URL yet — try another server.');
      invoke('log_event',{msg}); toast(msg, src||null);
    }
  }, true);
  document.addEventListener('keydown', e=>{
    if (e.ctrlKey && e.shiftKey && (e.key==='D'||e.key==='d')){
      invoke('diagnostics').then(t=>toast(t,null));
    }
  });
  invoke('log_event',{msg:'page '+location.href});
})();
"#;

fn main() {
    log("app start v4.0.0");
    tauri::Builder::default()
        .manage(MpvChild(Mutex::new(None)))
        .invoke_handler(tauri::generate_handler![open_external, play_native, diagnostics, log_event])
        .on_page_load(|win, _payload| { let _ = win.eval(BRIDGE); })
        .run(tauri::generate_context!())
        .expect("error while running Aayush TV");
}

#[cfg(test)]
mod tests {
    use super::safe_url;
    #[test]
    fn safe_url_accepts_http() {
        assert!(safe_url("https://example.com/stream.m3u8").is_ok());
        assert!(safe_url("http://example.com/a.mp4").is_ok());
    }
    #[test]
    fn safe_url_rejects_other_schemes_and_injection() {
        assert!(safe_url("file:///C:/Windows/win.ini").is_err());
        assert!(safe_url("javascript:alert(1)").is_err());
        assert!(safe_url("https://example.com/\" --evil").is_err());
        assert!(safe_url("https://example.com/a b").is_err());
    }
}
