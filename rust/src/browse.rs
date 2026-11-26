use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use actix_files::NamedFile;
use actix_web::http::{header, StatusCode};
use actix_web::{web, HttpRequest, HttpResponse, Result};
use chrono::Datelike;

const FOLDER_PNG: &[u8] = include_bytes!("../assets/folder.png");
const APP_ICON: &[u8] = include_bytes!("../../windows/runner/resources/app_icon.ico");
const PREVIEW_LIMIT: u64 = 8 * 1024 * 1024;

const PAGE_CSS: &str = r#"
:root { color-scheme: light; }
* { box-sizing: border-box; }
html, body {
  margin: 0;
  background: #fff;
  color: #2c2c2c;
  font-family: "Segoe UI", "Microsoft YaHei UI", "Microsoft YaHei", "PingFang SC", sans-serif;
}
::selection { background: #d9e2ff; }
.bar {
  position: sticky;
  top: 0;
  z-index: 2;
  min-height: 44px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 8px 22px;
  background: #fff;
  border-bottom: 1px solid #f1f2f4;
}
.crumbs {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 2px 0;
  min-width: 0;
}
.crumbs a, .crumbs .here {
  font-size: 13px;
  line-height: 1.4;
  text-decoration: none;
  padding: 2px 2px;
  border-radius: 4px;
}
.crumbs a, .crumbs a:visited { color: #8b919a; }
.crumbs a:hover { color: #1a1a1a; background: #f4f5f7; }
.crumbs .here { color: #1f1f1f; }
.sep { color: #d5d8de; margin: 0 4px; user-select: none; }
.count { flex: none; font-size: 12px; color: #b0b5bd; }
.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, 116px);
  justify-content: start;
  align-items: start;
  column-gap: 4px;
  row-gap: 14px;
  padding: 18px 16px 56px;
}
.item {
  display: flex;
  flex-direction: column;
  align-items: center;
  width: 116px;
  padding: 8px 4px 10px;
  border-radius: 8px;
  text-decoration: none;
  color: inherit;
}
.item:hover { background: #f4f5f7; }
.item:active { background: #eceef2; }
.item:focus-visible {
  outline: 2px solid #9db4ff;
  outline-offset: 1px;
  background: #f4f5f7;
}
.glyph {
  height: 74px;
  width: 100%;
  display: flex;
  align-items: flex-end;
  justify-content: center;
}
img.folder { width: 86px; height: auto; display: block; }
img.thumb {
  max-width: 62px;
  max-height: 58px;
  object-fit: contain;
  border-radius: 4px;
  background: #fff;
  box-shadow: 0 1px 3px rgba(0, 0, 0, 0.12);
}
.name {
  margin-top: 4px;
  width: 100%;
  font-size: 13px;
  font-weight: 400;
  line-height: 1.25;
  text-align: center;
  color: #333;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  overflow-wrap: anywhere;
}
.time {
  margin-top: 2px;
  max-width: 100%;
  font-size: 11px;
  line-height: 1.35;
  text-align: center;
  color: #b0b5bd;
  font-variant-numeric: tabular-nums;
}
.sheet {
  width: 54px;
  height: 62px;
  margin-bottom: 2px;
  border-radius: 8px;
  background: linear-gradient(180deg, #fbfcfe 0%, #f3f5f8 100%);
  border: 1px solid #e6e8ee;
  display: flex;
  align-items: flex-end;
  justify-content: center;
  padding-bottom: 9px;
}
.sheet span {
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 0.06em;
  line-height: 1;
  color: #8d94a3;
}
.sheet[data-kind="image"] span { color: #7f93c2; }
.sheet[data-kind="video"] span { color: #8a84be; }
.sheet[data-kind="audio"] span { color: #6aa39c; }
.sheet[data-kind="archive"] span { color: #c09a62; }
.sheet[data-kind="code"] span { color: #6d9476; }
.sheet[data-kind="doc"] span { color: #6d8eae; }
.empty {
  min-height: calc(100vh - 88px);
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 12px;
  color: #9aa0a8;
  font-size: 14px;
}
.empty p { margin: 0; }
.back {
  color: #5f6368;
  text-decoration: none;
  font-size: 13px;
  border-bottom: 1px solid #e3e5e8;
  padding-bottom: 1px;
}
.back:hover { color: #222; }
.back:focus-visible { outline: 2px solid #9db4ff; outline-offset: 3px; }
@media (max-width: 640px) {
  .bar { padding: 8px 12px; }
  .grid {
    grid-template-columns: repeat(auto-fill, 100px);
    padding: 12px 8px 40px;
    column-gap: 2px;
    row-gap: 10px;
  }
  .item { width: 100px; }
  img.folder { width: 74px; }
}
"#;

const IMG_ONERROR: &str = "var s=document.createElement('div');s.className='sheet';s.dataset.kind='image';var t=document.createElement('span');t.textContent=this.getAttribute('data-label')||'IMG';s.appendChild(t);this.replaceWith(s)";

struct Item {
    name: String,
    is_dir: bool,
    size: u64,
    modified: Option<SystemTime>,
}

#[derive(Debug)]
enum Access {
    Ok(PathBuf),
    NotFound,
    Forbidden,
}

pub(crate) fn mount(cfg: &mut web::ServiceConfig) {
    cfg.route("/", web::get().to(redirect_home));
    cfg.route("/__filecat/folder.png", web::get().to(folder_icon));
    cfg.route("/favicon.ico", web::get().to(app_icon));
    cfg.route("/file", web::get().to(handle));
    cfg.route("/file/", web::get().to(handle));
    cfg.route("/file/{tail:.*}", web::get().to(handle));
}

async fn redirect_home() -> HttpResponse {
    HttpResponse::Found()
        .append_header((header::LOCATION, "/file"))
        .finish()
}

async fn folder_icon() -> HttpResponse {
    HttpResponse::Ok()
        .content_type("image/png")
        .insert_header((header::CACHE_CONTROL, "public, max-age=604800"))
        .body(web::Bytes::from_static(FOLDER_PNG))
}

async fn app_icon() -> HttpResponse {
    HttpResponse::Ok()
        .content_type("image/x-icon")
        .insert_header((header::CACHE_CONTROL, "public, max-age=604800"))
        .body(web::Bytes::from_static(APP_ICON))
}

async fn handle(req: HttpRequest, root: web::Data<String>) -> Result<HttpResponse> {
    let rel = relative_path(req.path());
    match resolve(root.as_str(), &rel) {
        Access::Forbidden => Ok(message_page(
            StatusCode::FORBIDDEN,
            "无法打开",
            "这个位置不在共享目录里。",
        )),
        Access::NotFound => Ok(message_page(
            StatusCode::NOT_FOUND,
            "找不到",
            "这个文件或文件夹不存在。",
        )),
        Access::Ok(path) => {
            if path.is_dir() {
                match read_entries(&path) {
                    Ok(entries) => Ok(listing_response(root.as_str(), &rel, &entries)),
                    Err(_) => Ok(message_page(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "无法读取",
                        "这个文件夹暂时打不开。",
                    )),
                }
            } else {
                match NamedFile::open_async(&path).await {
                    Ok(file) => Ok(file.into_response(&req)),
                    Err(_) => Ok(message_page(
                        StatusCode::NOT_FOUND,
                        "找不到",
                        "这个文件或文件夹不存在。",
                    )),
                }
            }
        }
    }
}

fn relative_path(path: &str) -> String {
    let decoded = decode_percent(path);
    let rest = decoded.strip_prefix("/file").unwrap_or(&decoded);
    rest.trim_matches('/').to_string()
}

fn decode_percent(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
            {
                out.push((hi << 4) | lo);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn resolve(root: &str, rel: &str) -> Access {
    let root_path = Path::new(root);
    let Ok(root_canon) = root_path.canonicalize() else {
        return Access::NotFound;
    };

    let mut target = root_canon.clone();
    if !rel.is_empty() {
        for seg in rel.split(['/', '\\']) {
            if seg.is_empty() || seg == "." {
                continue;
            }
            if seg == ".." || seg.contains(':') {
                return Access::Forbidden;
            }
            target.push(seg);
        }
    }

    let Ok(canon) = target.canonicalize() else {
        return Access::NotFound;
    };
    if !canon.starts_with(&root_canon) {
        return Access::Forbidden;
    }
    Access::Ok(canon)
}

fn read_entries(dir: &Path) -> std::io::Result<Vec<Item>> {
    let mut items = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.is_empty() || is_noise(&name) {
            continue;
        }
        let meta = entry.metadata().ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let modified = meta.as_ref().and_then(|m| m.modified().ok());
        items.push(Item {
            name,
            is_dir,
            size,
            modified,
        });
    }
    sort_entries(&mut items);
    Ok(items)
}

fn sort_entries(items: &mut [Item]) {
    items.sort_by(|a, b| {
        b.is_dir.cmp(&a.is_dir).then_with(|| {
            entry_type(a)
                .cmp(&entry_type(b))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        })
    });
}

fn entry_type(item: &Item) -> String {
    if item.is_dir {
        String::new()
    } else {
        extension(&item.name)
    }
}

fn is_noise(name: &str) -> bool {
    name.eq_ignore_ascii_case("desktop.ini")
        || name.eq_ignore_ascii_case("thumbs.db")
        || name.eq_ignore_ascii_case(".ds_store")
}

fn listing_response(root: &str, rel: &str, entries: &[Item]) -> HttpResponse {
    let label = root_label(root);
    let current = rel
        .split('/')
        .filter(|s| !s.is_empty())
        .last()
        .unwrap_or(label.as_str());
    let bar = format!(
        r#"<header class="bar"><nav class="crumbs" aria-label="路径">{crumbs}</nav><div class="count">{count} 项</div></header>"#,
        crumbs = render_crumbs(&label, rel),
        count = entries.len(),
    );
    let main = if entries.is_empty() {
        r#"<div class="empty"><p>这个文件夹是空的</p></div>"#.to_string()
    } else {
        render_grid(rel, entries)
    };
    html_response(StatusCode::OK, shell(current, &bar, &main))
}

fn message_page(status: StatusCode, heading: &str, text: &str) -> HttpResponse {
    let main = format!(
        r#"<div class="empty"><p>{text}</p><a class="back" href="/file">返回共享目录</a></div>"#,
        text = esc(text),
    );
    html_response(status, shell(heading, "", &main))
}

fn html_response(status: StatusCode, html: String) -> HttpResponse {
    HttpResponse::build(status)
        .content_type("text/html; charset=utf-8")
        .insert_header((header::CACHE_CONTROL, "no-store"))
        .insert_header((header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .body(html)
}

fn shell(title: &str, bar: &str, main: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light">
<title>{title}</title>
<link rel="icon" href="/favicon.ico?v=2" type="image/x-icon">
<style>{css}</style>
</head>
<body>
{bar}
<main>{main}</main>
</body>
</html>"#,
        title = esc(title),
        css = PAGE_CSS,
        bar = bar,
        main = main,
    )
}

fn root_label(root: &str) -> String {
    Path::new(root)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "文件".to_string())
}

fn render_crumbs(root_label: &str, rel: &str) -> String {
    let parts: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
    let mut html = String::new();
    if parts.is_empty() {
        html.push_str(&format!(
            r#"<span class="here">{name}</span>"#,
            name = esc(root_label)
        ));
        return html;
    }

    html.push_str(&format!(
        r#"<a href="/file">{name}</a>"#,
        name = esc(root_label)
    ));
    let mut acc = String::from("/file");
    for (i, seg) in parts.iter().enumerate() {
        html.push_str(r#"<span class="sep">/</span>"#);
        acc.push('/');
        acc.push_str(&encode_component(seg));
        if i + 1 == parts.len() {
            html.push_str(&format!(
                r#"<span class="here">{name}</span>"#,
                name = esc(seg)
            ));
        } else {
            html.push_str(&format!(
                r#"<a href="{href}">{name}</a>"#,
                href = acc,
                name = esc(seg)
            ));
        }
    }
    html
}

fn render_grid(rel: &str, entries: &[Item]) -> String {
    let mut html = String::from(r#"<div class="grid">"#);
    for item in entries {
        let href = child_href(rel, &item.name);
        let time = item
            .modified
            .map(|t| {
                format!(
                    r#"<div class="time">{time}</div>"#,
                    time = esc(&format_modified(t))
                )
            })
            .unwrap_or_default();
        let title = if item.is_dir {
            esc(&item.name)
        } else {
            esc(&format!("{} · {}", item.name, format_size(item.size)))
        };
        let glyph = if item.is_dir {
            r#"<img class="folder" src="/__filecat/folder.png" alt="" width="230" height="180">"#
                .to_string()
        } else {
            file_glyph(&href, &item.name, item.size)
        };
        html.push_str(&format!(
            r#"<a class="item" href="{href}" title="{title}"><div class="glyph">{glyph}</div><div class="name">{name}</div>{time}</a>"#,
            href = href,
            title = title,
            glyph = glyph,
            name = esc(&item.name),
            time = time,
        ));
    }
    html.push_str("</div>");
    html
}

fn file_glyph(href: &str, name: &str, size: u64) -> String {
    let ext = extension(name);
    let label = ext_label(&ext);
    if is_previewable_image(&ext, size) {
        format!(
            r#"<img class="thumb" src="{src}" alt="" data-label="{label}" loading="lazy" decoding="async" onerror="{js}">"#,
            src = href,
            label = esc(&label),
            js = IMG_ONERROR,
        )
    } else {
        format!(
            r#"<div class="sheet" data-kind="{kind}"><span>{label}</span></div>"#,
            kind = kind_of(&ext),
            label = esc(&label),
        )
    }
}

fn child_href(rel: &str, name: &str) -> String {
    let mut href = String::from("/file");
    for seg in rel.split('/').filter(|s| !s.is_empty()) {
        href.push('/');
        href.push_str(&encode_component(seg));
    }
    href.push('/');
    href.push_str(&encode_component(name));
    href
}

fn extension(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

fn is_previewable_image(ext: &str, size: u64) -> bool {
    size > 0
        && size <= PREVIEW_LIMIT
        && matches!(
            ext,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif" | "svg"
        )
}

fn kind_of(ext: &str) -> &'static str {
    match ext {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif" | "svg" | "ico" | "heic"
        | "tif" | "tiff" | "psd" => "image",
        "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" => "video",
        "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" => "audio",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "iso" => "archive",
        "rs" | "dart" | "js" | "ts" | "tsx" | "jsx" | "py" | "go" | "java" | "c" | "cpp" | "h"
        | "hpp" | "cs" | "json" | "xml" | "html" | "css" | "yml" | "yaml" | "toml" | "md"
        | "sh" | "bat" | "ps1" => "code",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "rtf" | "csv" => "doc",
        _ => "file",
    }
}

fn ext_label(ext: &str) -> String {
    if ext.is_empty() {
        "FILE".to_string()
    } else {
        let mut label: String = ext.chars().take(4).collect();
        label.make_ascii_uppercase();
        label
    }
}

fn format_modified(time: SystemTime) -> String {
    let dt: chrono::DateTime<chrono::Local> = time.into();
    let now = chrono::Local::now();
    if dt.year() == now.year() {
        dt.format("%m/%d %H:%M").to_string()
    } else {
        dt.format("%Y/%m/%d %H:%M").to_string()
    }
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else if value >= 10.0 {
        format!("{:.0} {}", value, UNITS[unit])
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

fn encode_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{:02X}", byte)),
        }
    }
    out
}

fn esc(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_path_keeps_a_folder_named_file() {
        assert_eq!(relative_path("/file"), "");
        assert_eq!(relative_path("/file/"), "");
        assert_eq!(relative_path("/file/file"), "file");
        assert_eq!(relative_path("/file/a/b"), "a/b");
        assert_eq!(relative_path("/file/%E5%9B%BE%E6%90%9C"), "图搜");
        assert_eq!(relative_path("/file/%E5%9B%BE%E6%90%9C/a%20b"), "图搜/a b");
    }

    #[test]
    fn encodes_space_and_unicode() {
        assert_eq!(encode_component("a b"), "a%20b");
        assert!(encode_component("图搜").starts_with('%'));
        assert!(!encode_component("图搜").contains('/'));
    }

    #[test]
    fn names_are_escaped_in_the_grid() {
        let html = render_grid(
            "",
            &[Item {
                name: "<b>".to_string(),
                is_dir: true,
                size: 0,
                modified: None,
            }],
        );
        assert!(html.contains("&lt;b&gt;"));
        assert!(html.contains("/__filecat/folder.png"));
        assert!(!html.contains("<b>"));
    }

    #[test]
    fn sorts_by_type_then_name() {
        let mut items = vec![
            entry("b.txt", false),
            entry("a.png", false),
            entry("c.txt", false),
            entry("zeta", true),
            entry("alpha", true),
            entry("B.PNG", false),
            entry("readme", false),
        ];
        sort_entries(&mut items);
        let names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(
            names,
            ["alpha", "zeta", "readme", "a.png", "B.PNG", "b.txt", "c.txt"]
        );
    }

    fn entry(name: &str, is_dir: bool) -> Item {
        Item {
            name: name.to_string(),
            is_dir,
            size: 0,
            modified: None,
        }
    }

    #[test]
    fn modified_time_uses_slash_and_clock() {
        let text = format_modified(SystemTime::now());
        assert!(text.contains('/'));
        assert!(text.contains(':'));
    }

    #[test]
    fn resolves_unicode_child_and_blocks_parent() {
        let root = std::env::temp_dir().join(format!("filecat-browse-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("图搜")).unwrap();
        fs::write(root.join("note.txt"), b"hi").unwrap();
        let root_s = root.to_str().unwrap();

        match resolve(root_s, "图搜") {
            Access::Ok(path) => assert!(path.is_dir()),
            other => panic!("expected directory, got {other:?}"),
        }
        match resolve(root_s, "note.txt") {
            Access::Ok(path) => assert!(path.is_file()),
            other => panic!("expected file, got {other:?}"),
        }
        assert!(matches!(resolve(root_s, ".."), Access::Forbidden));
        assert!(matches!(
            resolve(root_s, "图搜/../../Windows"),
            Access::Forbidden
        ));
        assert!(matches!(resolve(root_s, "missing"), Access::NotFound));
        let _ = fs::remove_dir_all(&root);
    }
}
