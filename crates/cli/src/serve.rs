//! Клиент пользователя: одна команда поднимает страницу на `127.0.0.1`,
//! где видно профиль, горизонты 7/30/90 и переключатели opt-out по чатам.
//!
//! Ничего не уходит в сеть: сервер слушает только loopback, страница не
//! тянет внешних ресурсов, сырой текст сообщений сюда не попадает — на
//! страницу выходят только числа, хеши чатов и размеры.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use crate::{analyze, report_from_db, set_optout, CliError, Report};

/// Экспорт бывает большим, но всё, что больше этого, — уже не экспорт Telegram.
const MAX_BODY: usize = 64 * 1024 * 1024;
const CONN_TIMEOUT: Duration = Duration::from_secs(30);

pub struct ServeOptions {
    pub db: String,
    pub port: u16,
}

/// Запуск сервера: блокирует поток, пока не закроют или не занят порт.
pub fn serve(opts: &ServeOptions) -> Result<(), CliError> {
    let listener = TcpListener::bind(("127.0.0.1", opts.port))?;
    for stream in listener.incoming() {
        match stream {
            Ok(mut stream) => {
                let _ = stream.set_read_timeout(Some(CONN_TIMEOUT));
                let _ = stream.set_write_timeout(Some(CONN_TIMEOUT));
                if let Err(e) = handle_connection(&mut stream, &opts.db) {
                    eprintln!("соединение: {e}");
                }
            }
            Err(e) => return Err(CliError::Io(e)),
        }
    }
    Ok(())
}

fn handle_connection(stream: &mut TcpStream, db: &str) -> io::Result<()> {
    let req = match read_request(stream) {
        Ok(req) => req,
        Err(e) => {
            let response = Response::text(400, format!("плохой запрос: {e}"));
            return response.write_to(stream);
        }
    };
    route(&req, db).write_to(stream)
}

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// Страница ставит этот заголовок сама; чужой сайт из браузера его
    /// поставить не может без CORS-разрешения, которого сервер не даёт.
    fn is_from_page(&self) -> bool {
        self.header("x-dispersonality").is_some()
    }

    fn query(&self, key: &str) -> Option<&str> {
        let (_, query) = self.path.split_once('?')?;
        query.split('&').find_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            (k == key).then_some(v)
        })
    }
}

fn read_request(stream: &mut TcpStream) -> io::Result<Request> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "пустой запрос",
        ));
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    if method.is_empty() || path.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "нет метода или пути",
        ));
    }

    let mut headers = Vec::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }

    let length = headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0);
    if length > MAX_BODY {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "тело больше 64 МБ",
        ));
    }
    let mut raw = vec![0u8; length];
    if length > 0 {
        reader.read_exact(&mut raw)?;
    }
    let body = String::from_utf8_lossy(&raw).into_owned();

    Ok(Request {
        method,
        path,
        headers,
        body,
    })
}

struct Response {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

impl Response {
    fn text(status: u16, body: String) -> Self {
        Self {
            status,
            content_type: "text/plain; charset=utf-8",
            body: body.into_bytes(),
        }
    }

    fn json(body: String) -> Self {
        Self {
            status: 200,
            content_type: "application/json; charset=utf-8",
            body: body.into_bytes(),
        }
    }

    fn html(body: String) -> Self {
        Self {
            status: 200,
            content_type: "text/html; charset=utf-8",
            body: body.into_bytes(),
        }
    }

    fn write_to(self, stream: &mut TcpStream) -> io::Result<()> {
        let reason = match self.status {
            200 => "OK",
            400 => "Bad Request",
            403 => "Forbidden",
            404 => "Not Found",
            500 => "Internal Server Error",
            _ => "Error",
        };
        let head = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
            self.status,
            reason,
            self.content_type,
            self.body.len()
        );
        stream.write_all(head.as_bytes())?;
        stream.write_all(&self.body)?;
        stream.flush()
    }
}

fn route(req: &Request, db: &str) -> Response {
    let (path, _) = req.path.split_once('?').unwrap_or((req.path.as_str(), ""));
    match (req.method.as_str(), path) {
        ("GET", "/") => Response::html(PAGE.to_string()),
        ("GET", "/api/report") => match current_report(db) {
            Ok(json) => Response::json(json),
            Err(e) => Response::text(500, e),
        },
        ("GET", "/dashboard") => match current_report(db) {
            Ok(_) => match report_from_db(db) {
                Ok(report) => Response::html(analysis::dashboard::html(
                    &report.per_chat,
                    &report.circadian,
                )),
                Err(e) => Response::text(500, e.to_string()),
            },
            Err(e) => Response::text(500, e),
        },
        ("POST", "/api/analyze") | ("POST", "/api/export") | ("POST", "/api/optout") => {
            if !req.is_from_page() {
                return Response::text(403, "нужен заголовок x-dispersonality".to_string());
            }
            route_post(req, path, db)
        }
        ("GET", _) => Response::text(404, "нет такой страницы".to_string()),
        _ => Response::text(404, "нет такого маршрута".to_string()),
    }
}

fn route_post(req: &Request, path: &str, db: &str) -> Response {
    let result = match path {
        "/api/analyze" => analyze_from_body(&req.body, req.query("days"), db),
        "/api/export" => analyze_export(&req.body, req.query("days"), db),
        _ => optout_from_body(&req.body, db),
    };
    match result {
        Ok(()) => match current_report(db) {
            Ok(report) => Response::json(report),
            Err(e) => Response::text(500, e),
        },
        Err(e) => Response::text(400, e),
    }
}

fn window_days(query: Option<&str>) -> u32 {
    query
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(7)
        .clamp(1, 365)
}

fn analyze_from_body(body: &str, days: Option<&str>, db: &str) -> Result<(), String> {
    let path = json_string(body, "path").ok_or("в теле нет поля path")?;
    let days = json_number(body, "window_days")
        .map(|d| d as u32)
        .unwrap_or_else(|| window_days(days));
    let json = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    analyze(&json, days.clamp(1, 365), Some(db))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn analyze_export(body: &str, days: Option<&str>, db: &str) -> Result<(), String> {
    if body.trim().is_empty() {
        return Err("пустое тело: нужен текст result.json".to_string());
    }
    analyze(body, window_days(days), Some(db))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn optout_from_body(body: &str, db: &str) -> Result<(), String> {
    let chat = json_string(body, "chat").ok_or("в теле нет поля chat")?;
    let hash = u64::from_str_radix(chat.trim_start_matches("0x"), 16)
        .map_err(|e| format!("хеш чата `{chat}`: {e}"))?;
    let enabled = json_bool(body, "enabled").ok_or("в теле нет поля enabled")?;
    set_optout(db, hash, enabled).map_err(|e| e.to_string())
}

fn current_report(db: &str) -> Result<String, String> {
    let report = report_from_db(db).map_err(|e| e.to_string())?;
    let opted_out = crate::opted_out(db).map_err(|e| e.to_string())?;
    Ok(report_json(&report, &opted_out))
}

/// Отчёт в том виде, который читает страница: только числа и хеши.
pub fn report_json(report: &Report, opted_out: &[u64]) -> String {
    let mut out = String::from("{");
    out.push_str(&format!(
        "\"chats\":{},\"messages\":{},\"windows\":{},\"vector\":{},",
        report.chats,
        report.messages,
        report.windows,
        vector_json(&report.vector)
    ));
    out.push_str("\"horizons\":[");
    for (i, h) in report.horizons.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"days\":{},\"windows\":{},\"vector\":{}}}",
            h.days,
            h.windows,
            vector_json(&h.vector.values)
        ));
    }
    out.push_str("],\"per_chat\":[");
    for (i, chat) in report.per_chat.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"chat\":\"{:016x}\",\"windows\":{},\"vector\":{},\"opted_out\":{},\"horizons\":[",
            chat.chat_id_hash,
            chat.windows,
            vector_json(&chat.vector.values),
            opted_out.contains(&chat.chat_id_hash)
        ));
        for (j, h) in chat.horizons.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"days\":{},\"windows\":{},\"vector\":{}}}",
                h.days,
                h.windows,
                vector_json(&h.vector.values)
            ));
        }
        out.push_str("],\"drift\":");
        match &chat.drift {
            Some(d) => out.push_str(&format!(
                "{{\"day\":{},\"baseline\":{},\"recent\":{},\"score\":{}}}",
                d.day,
                num(d.baseline),
                num(d.recent),
                num(d.score)
            )),
            None => out.push_str("null"),
        }
        out.push('}');
    }
    out.push(']');
    // чаты, выключенные в opt-out, могут не иметь окон — их тоже надо показать
    let with_windows: Vec<u64> = report.per_chat.iter().map(|c| c.chat_id_hash).collect();
    out.push_str(",\"opted_only\":[");
    let mut first = true;
    for hash in opted_out {
        if with_windows.contains(hash) {
            continue;
        }
        if !first {
            out.push(',');
        }
        out.push_str(&format!("\"{hash:016x}\""));
        first = false;
    }
    out.push_str("]}");
    out
}

fn vector_json(values: &[f64]) -> String {
    let parts: Vec<String> = values.iter().map(|v| num(*v)).collect();
    format!("[{}]", parts.join(","))
}

fn num(v: f64) -> String {
    if v.is_finite() {
        format!("{v:.4}")
    } else {
        "null".to_string()
    }
}

fn json_string(body: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = body.find(&needle)? + needle.len();
    let rest = body[start..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next().map(|(_, e)| e) {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('u') => {
                    let hex: String = rest[i + 2..].chars().take(4).collect();
                    let code = u32::from_str_radix(&hex, 16).ok()?;
                    out.push(char::from_u32(code)?);
                    for _ in 0..4 {
                        chars.next();
                    }
                }
                _ => return None,
            },
            other => out.push(other),
        }
    }
    None
}

fn json_number(body: &str, key: &str) -> Option<f64> {
    let needle = format!("\"{key}\"");
    let start = body.find(&needle)? + needle.len();
    let rest = body[start..].trim_start().strip_prefix(':')?.trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

fn json_bool(body: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{key}\"");
    let start = body.find(&needle)? + needle.len();
    let rest = body[start..].trim_start().strip_prefix(':')?.trim_start();
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

const PAGE: &str = r#"<!DOCTYPE html>
<html lang="ru"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>dispersonality — профиль</title>
<style>
:root{--bg:#0A1430;--fg:#E6ECF5;--dim:#8FA3BF;--accent:#0297DE;--accent2:#FC734D}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--fg);
font:15px/1.5 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif}
main{max-width:960px;margin:0 auto;padding:24px 16px 64px}
header{display:flex;flex-wrap:wrap;gap:8px;align-items:baseline;justify-content:space-between;
margin:0 0 20px}
h1{font-size:22px;margin:0}
h1 b{color:var(--accent)}
.sub{color:var(--dim);font-size:13px;margin:0}
.card{background:rgba(255,255,255,.04);border:1px solid rgba(255,255,255,.08);
border-radius:14px;padding:18px;margin:0 0 16px}
.card h2{font-size:14px;font-family:ui-monospace,SFMono-Regular,Menlo,monospace;
margin:0 0 12px;color:var(--accent);font-weight:600}
label{display:block;font-size:13px;color:var(--dim);margin:0 0 6px}
input[type=text],select{width:100%;background:rgba(255,255,255,.05);color:var(--fg);
border:1px solid rgba(255,255,255,.14);border-radius:10px;padding:11px 12px;font:inherit}
input[type=file]{width:100%;color:var(--dim);font-size:13px}
.row{display:grid;gap:10px;grid-template-columns:1fr;margin:0 0 12px}
@media (min-width:700px){.row{grid-template-columns:1fr 150px}}
button{background:var(--accent);color:var(--bg);border:0;border-radius:10px;
padding:12px 20px;font:inherit;font-weight:600;cursor:pointer;display:inline-block}
button:disabled{opacity:.5;cursor:default}
button.ghost{background:transparent;color:var(--accent);border:1px solid var(--accent);
padding:9px 14px;font-weight:500;text-decoration:none}
.status{margin:10px 0 0;font-size:13px;color:var(--dim);min-height:18px}
.status.bad{color:var(--accent2)}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(120px,1fr));gap:10px}
.cell{background:rgba(255,255,255,.03);border-radius:10px;padding:10px 12px}
.cell b{display:block;font-size:20px;font-variant-numeric:tabular-nums}
.cell span{color:var(--dim);font-size:12px}
.vec{margin:0}
.vec li{list-style:none;display:grid;grid-template-columns:1fr;gap:4px;margin:0 0 10px}
.vec .track{height:8px;background:rgba(255,255,255,.08);border-radius:4px;overflow:hidden}
.vec .fill{height:100%;background:var(--accent)}
.vec .name{font-size:12px;color:var(--dim);display:flex;justify-content:space-between;gap:8px}
.vec b{color:var(--fg);font-variant-numeric:tabular-nums}
table{width:100%;border-collapse:collapse;font-variant-numeric:tabular-nums;font-size:14px}
th,td{text-align:left;padding:8px 6px;border-bottom:1px solid rgba(255,255,255,.07)}
th{color:var(--dim);font-weight:500;font-size:12px}
.chat{display:flex;flex-wrap:wrap;gap:12px;align-items:center;justify-content:space-between;
padding:12px 0;border-bottom:1px solid rgba(255,255,255,.07)}
.chat:last-child{border-bottom:0}
.mono{font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:13px}
.badge{display:inline-block;font-size:12px;border-radius:999px;padding:2px 9px;margin-left:6px}
.badge.drift{background:var(--accent2);color:var(--bg)}
.badge.off{background:rgba(252,115,77,.18);color:var(--accent2)}
.badge.ok{background:rgba(2,151,222,.16);color:var(--accent)}
.toggle{display:flex;align-items:center;gap:8px;font-size:13px;color:var(--dim)}
.toggle input{width:38px;height:22px;accent-color:var(--accent2);cursor:pointer}
.empty{color:var(--dim);font-size:14px;margin:0}
a{color:var(--accent)}
</style></head><body><main>
<header>
  <div>
    <h1><b>dispersonality</b> — профиль</h1>
    <p class="sub">Только ваш архив. Ничего не уходит в сеть: сервер слушает 127.0.0.1.</p>
  </div>
  <a class="ghost" href="/dashboard" target="_blank" rel="noopener">Открыть дашборд</a>
</header>

<section class="card">
  <h2>1. Экспорт Telegram Desktop</h2>
  <div class="row">
    <div>
      <label for="path">Файл result.json (путь на этом компьютере)</label>
      <input id="path" type="text" placeholder="например C:\Telegram\result.json" autocomplete="off">
    </div>
    <div>
      <label for="days">Окно, дней</label>
      <select id="days"><option>7</option><option>30</option><option>90</option></select>
    </div>
  </div>
  <div class="row">
    <div>
      <label for="file">…или выбрать файл с диска</label>
      <input id="file" type="file" accept=".json,application/json">
    </div>
  </div>
  <button id="run">Анализировать</button>
  <p class="status" id="status"></p>
</section>

<section class="card" id="summary-card" hidden>
  <h2>2. Профиль</h2>
  <div class="grid" id="summary"></div>
  <ul class="vec" id="vector" style="margin-top:16px"></ul>
</section>

<section class="card" id="horizons-card" hidden>
  <h2>3. Горизонты 7 / 30 / 90 дней</h2>
  <div style="overflow-x:auto"><table id="horizons"></table></div>
</section>

<section class="card" id="chats-card" hidden>
  <h2>4. Чаты и отказ от сбора</h2>
  <div id="chats"></div>
</section>

<script>
const LABELS = ["длина сообщения, симв.", "разброс длины", "сообщений в день",
                "доля ночных", "TTR", "слов в предложении"];
const $ = (id) => document.getElementById(id);
const statusEl = $("status");

function setStatus(text, bad) {
  statusEl.textContent = text || "";
  statusEl.className = "status" + (bad ? " bad" : "");
}

function fmt(v) {
  if (v === null || v === undefined) return "—";
  return Math.abs(v) >= 100 ? v.toFixed(0) : v.toFixed(2);
}

function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
}

function cell(value, label) {
  const box = el("div", "cell");
  box.append(el("b", "", value), el("span", "", label));
  return box;
}

function renderSummary(r) {
  $("summary-card").hidden = false;
  const box = $("summary");
  box.replaceChildren(
    cell(String(r.chats), "чатов"),
    cell(String(r.windows), "окон"),
    cell(r.vector.length ? fmt(r.vector[2]) : "—", "сообщений в день")
  );
  const list = $("vector");
  list.replaceChildren();
  if (!r.vector.length) {
    list.append(el("li", "empty", "Данных нет: в хранилище ни одного окна."));
    return;
  }
  const max = Math.max(1, ...r.vector.map((v) => Math.abs(v)));
  r.vector.forEach((v, i) => {
    const li = el("li");
    const name = el("div", "name");
    name.append(el("span", "", LABELS[i] || ("компонента " + (i + 1))), el("b", "", fmt(v)));
    const track = el("div", "track");
    const fill = el("div", "fill");
    fill.style.width = Math.max(2, (Math.abs(v) / max) * 100) + "%";
    track.append(fill);
    li.append(name, track);
    list.append(li);
  });
}

function renderHorizons(rows) {
  $("horizons-card").hidden = false;
  const table = $("horizons");
  table.replaceChildren();
  const head = el("tr");
  ["Период", "Окон", ...LABELS].forEach((t) => head.append(el("th", "", t)));
  table.append(head);
  rows.forEach((h) => {
    const tr = el("tr");
    tr.append(el("td", "", h.days + " дн."), el("td", "", String(h.windows)));
    for (let i = 0; i < LABELS.length; i++) {
      tr.append(el("td", "", h.vector.length ? fmt(h.vector[i]) : "—"));
    }
    table.append(tr);
  });
}

function chatRow(chat) {
  const row = el("div", "chat");
  const left = el("div");
  const hex = el("div", "mono", "чат " + chat.chat);
  if (chat.drift) {
    const delta = chat.drift.recent - chat.drift.baseline;
    const badge = el("span", "badge drift",
      "сдвиг " + fmt(chat.drift.baseline) + " → " + fmt(chat.drift.recent) +
      " (" + (delta > 0 ? "+" : "") + fmt(delta) + ")");
    hex.append(badge);
  }
  left.append(hex, el("div", "name", "окон: " + chat.windows));
  if (chat.opted_out) left.append(el("span", "badge off", "сбор выключен"));
  const toggle = el("label", "toggle");
  const box = document.createElement("input");
  box.type = "checkbox";
  box.checked = chat.opted_out;
  box.addEventListener("change", () => setOptout(chat.chat, box.checked, box));
  toggle.append(box, el("span", "", "не собирать"));
  row.append(left, toggle);
  return row;
}

function renderChats(r) {
  const chats = r.per_chat.slice();
  const only = (r.opted_only || []).map((hash) => ({
    chat: hash, windows: 0, vector: [], opted_out: true, horizons: [], drift: null
  }));
  const all = chats.concat(only);
  $("chats-card").hidden = false;
  const box = $("chats");
  box.replaceChildren();
  if (!all.length) {
    box.append(el("p", "empty", "Чатов пока нет — загрузите экспорт."));
    return;
  }
  all.forEach((chat) => box.append(chatRow(chat)));
}

function render(r) {
  renderSummary(r);
  renderHorizons(r.horizons || []);
  renderChats(r);
}

async function load() {
  try {
    const res = await fetch("/api/report", { cache: "no-store" });
    if (!res.ok) throw new Error(await res.text());
    render(await res.json());
  } catch (e) {
    setStatus("Не удалось прочитать хранилище: " + e.message, true);
  }
}

async function post(url, body, isJson) {
  const res = await fetch(url, {
    method: "POST",
    headers: { "x-dispersonality": "1", "Content-Type": isJson ? "application/json" : "text/plain; charset=utf-8" },
    body
  });
  const text = await res.text();
  if (!res.ok) throw new Error(text || res.statusText);
  return JSON.parse(text);
}

async function analyze() {
  const button = $("run");
  const file = $("file").files[0];
  const path = $("path").value.trim();
  const days = $("days").value;
  if (!file && !path) {
    setStatus("Укажите путь к result.json или выберите файл.", true);
    return;
  }
  button.disabled = true;
  setStatus("Анализирую, это может занять несколько секунд…");
  try {
    const report = file
      ? await post("/api/export?days=" + days, await file.text(), false)
      : await post("/api/analyze?days=" + days, JSON.stringify({ path, window_days: Number(days) }), true);
    render(report);
    setStatus("Готово: окна сохранены в хранилище.", false);
  } catch (e) {
    setStatus(e.message, true);
  } finally {
    button.disabled = false;
  }
}

async function setOptout(chat, enabled, box) {
  box.disabled = true;
  try {
    const report = await post("/api/optout", JSON.stringify({ chat, enabled }), true);
    render(report);
    setStatus(enabled ? "Чат выключен: его окна удалены." : "Чат снова включён.", false);
  } catch (e) {
    box.checked = !enabled;
    setStatus(e.message, true);
  } finally {
    box.disabled = false;
  }
}

$("run").addEventListener("click", analyze);
$("file").addEventListener("change", () => { if ($("file").files[0]) $("path").value = ""; });
load();
</script>
</main></body></html>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_export() -> String {
        let mut messages = Vec::new();
        for day in 0..14 {
            for k in 0..3 {
                let ts = 1_700_000_000 + day * 86_400 + k * 1_800;
                messages.push(format!(
                    r#"{{"id": {}, "type": "message", "date_unixtime": "{}", "from_id": "user1", "text": "привет мир"}}"#,
                    messages.len() + 1,
                    ts
                ));
            }
        }
        format!(
            r#"{{"chats": {{"list": [{{"id": 5, "type": "personal_chat", "messages": [{}]}}]}}}}"#,
            messages.join(",")
        )
    }

    fn temp_db(name: &str) -> String {
        let dir = std::env::temp_dir().join(format!("disp-serve-{}-{}", std::process::id(), name));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("store.db").to_string_lossy().to_string()
    }

    #[test]
    fn report_json_has_counts_vector_and_chat_hashes() {
        let db = temp_db("json");
        analyze(&tiny_export(), 7, Some(&db)).unwrap();
        let report = report_from_db(&db).unwrap();
        let json = report_json(&report, &[]);
        assert!(json.contains("\"chats\":1"), "{json}");
        assert!(json.contains("\"vector\":["));
        assert!(json.contains("\"horizons\":["));
        let hash = format!("\"{:016x}\"", report.per_chat[0].chat_id_hash);
        assert!(json.contains(&hash), "{json}");
        assert!(json.contains("\"opted_out\":false"));
        // число компонент вектора совпадает с analysis::VECTOR_LEN
        let vector = &json[json.find("\"vector\":[").unwrap()..];
        let closed = vector.find(']').unwrap();
        assert_eq!(
            vector[..closed].matches(',').count() + 1,
            analysis::VECTOR_LEN
        );
        std::fs::remove_dir_all(std::path::Path::new(&db).parent().unwrap()).ok();
    }

    #[test]
    fn opted_out_chat_still_listed() {
        let db = temp_db("optout");
        analyze(&tiny_export(), 7, Some(&db)).unwrap();
        let report = report_from_db(&db).unwrap();
        let hash = report.per_chat[0].chat_id_hash;
        set_optout(&db, hash, true).unwrap();
        let report = report_from_db(&db).unwrap();
        assert!(report.per_chat.is_empty(), "окна выключенного чата удалены");
        let json = report_json(&report, &[hash]);
        assert!(json.contains(&format!("\"{hash:016x}\"")), "{json}");
        assert!(json.contains("\"opted_only\":[\""), "{json}");
        std::fs::remove_dir_all(std::path::Path::new(&db).parent().unwrap()).ok();
    }

    #[test]
    fn json_fields_are_read_with_escapes() {
        assert_eq!(
            json_string(r#"{"path":"C:\\Telegram\\result.json"}"#, "path").unwrap(),
            r"C:\Telegram\result.json"
        );
        assert_eq!(json_string(r#"{"path":"a\"b"}"#, "path").unwrap(), "a\"b");
        assert_eq!(
            json_number(r#"{"window_days":30}"#, "window_days"),
            Some(30.0)
        );
        assert_eq!(json_bool(r#"{"enabled":false}"#, "enabled"), Some(false));
        assert!(json_string(r#"{"other":1}"#, "path").is_none());
    }

    #[test]
    fn only_page_requests_pass_the_guard() {
        let post = |headers: Vec<(String, String)>| Request {
            method: "POST".to_string(),
            path: "/api/optout".to_string(),
            headers,
            body: String::new(),
        };
        assert!(!post(vec![]).is_from_page());
        assert!(post(vec![("x-dispersonality".to_string(), "1".to_string())]).is_from_page());
    }

    #[test]
    fn query_limits_are_clamped() {
        assert_eq!(window_days(Some("30")), 30);
        assert_eq!(window_days(Some("0")), 1);
        assert_eq!(window_days(Some("9999")), 365);
        assert_eq!(window_days(None), 7);
    }

    #[test]
    fn page_is_offline_and_uses_palette() {
        assert!(PAGE.contains("#0A1430"));
        assert!(PAGE.contains("#0297DE"));
        assert!(PAGE.contains("#FC734D"));
        assert!(!PAGE.contains("http://"));
        assert!(!PAGE.contains("https://"));
    }
}
