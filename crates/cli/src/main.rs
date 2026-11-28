//! `dispersonality analyze <result.json> [--window-days N] [--db PATH]`
//! `dispersonality optout <db> <chat-hash-hex> on|off`
//! `dispersonality dashboard <db> [--out PATH]`
//! `dispersonality login [--session PATH]`  — с фича-флагом `live-session`
//! `dispersonality watch [--session PATH]`  — с фича-флагом `live-session`

use std::process::ExitCode;

const USAGE: &str = "\
dispersonality — анализ собственного экспорта Telegram Desktop

Использование:
  dispersonality analyze <result.json> [--window-days N] [--db PATH]
  dispersonality optout <db> <chat-hash-hex> on|off
  dispersonality dashboard <db> [--out PATH]
  dispersonality bench <result.json> [--window-days N]
  dispersonality serve [--db PATH] [--port N]
  dispersonality login [--session PATH]     (нужна сборка --features live-session)
  dispersonality watch [--session PATH]     (нужна сборка --features live-session)

  --window-days N   длина окна агрегации в днях (по умолчанию 7)
  --db PATH         путь к SQLite-файлу; без флага окна не сохраняются
  --out PATH        куда писать дашборд (по умолчанию dispersonality.html)
  --port N          порт клиента пользователя на 127.0.0.1 (по умолчанию 8765)
  --session PATH    файл сессии grammers (по умолчанию dispersonality.session)
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("ошибка: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    match args.first().map(String::as_str) {
        Some("analyze") => analyze(&args[1..]),
        Some("optout") => optout(&args[1..]),
        Some("dashboard") => dashboard(&args[1..]),
        Some("bench") => bench(&args[1..]),
        Some("serve") => serve(&args[1..]),

        Some(cmd @ ("login" | "watch" | "probe")) => live(cmd, &args[1..]),
        Some("-h") | Some("--help") | None => {
            print!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        Some(other) => Err(format!("неизвестная команда `{other}`\n\n{USAGE}")),
    }
}

fn optout(args: &[String]) -> Result<ExitCode, String> {
    let [db, hash, state] = args else {
        return Err(format!(
            "нужно: optout <db> <chat-hash-hex> on|off\n\n{USAGE}"
        ));
    };
    let enabled = match state.as_str() {
        "on" => true,
        "off" => false,
        other => return Err(format!("третьим аргументом on или off, а не `{other}`")),
    };
    let chat = u64::from_str_radix(hash.trim_start_matches("0x"), 16)
        .map_err(|e| format!("хеш чата `{hash}`: {e}"))?;
    cli::set_optout(db, chat, enabled).map_err(|e| e.to_string())?;
    println!(
        "чат {chat:016x}: {}",
        if enabled {
            "выключен, окна удалены"
        } else {
            "включён обратно"
        }
    );
    Ok(ExitCode::SUCCESS)
}

fn dashboard(args: &[String]) -> Result<ExitCode, String> {
    let mut db = None;
    let mut out = "dispersonality.html".to_string();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--out" => {
                out = it
                    .next()
                    .ok_or_else(|| format!("--out требует путь\n\n{USAGE}"))?
                    .clone()
            }
            other => db = Some(other.to_string()),
        }
    }
    let db = db.ok_or_else(|| format!("нужна база: dashboard <db>\n\n{USAGE}"))?;
    let chats = cli::write_dashboard(&db, &out).map_err(|e| e.to_string())?;
    println!("дашборд: {out} (чатов: {chats})");
    Ok(ExitCode::SUCCESS)
}

fn bench(args: &[String]) -> Result<ExitCode, String> {
    let mut path = None;
    let mut window_days = 7u32;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--window-days" => {
                window_days = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| format!("--window-days требует число\n\n{USAGE}"))?
            }
            other => path = Some(other.to_string()),
        }
    }
    let path = path.ok_or_else(|| format!("нужен файл: bench <result.json>\n\n{USAGE}"))?;
    let json = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    let started = std::time::Instant::now();
    let report = cli::analyze(&json, window_days, None).map_err(|e| e.to_string())?;
    let elapsed = started.elapsed();
    let per_sec = if elapsed.as_secs_f64() > 0.0 {
        report.messages as f64 / elapsed.as_secs_f64()
    } else {
        f64::INFINITY
    };
    println!(
        "сообщений: {}, окон: {}, чатов: {}",
        report.messages, report.windows, report.chats
    );
    println!(
        "разбор и признаки: {:.1} мс, {:.0} сообщений/с",
        elapsed.as_secs_f64() * 1000.0,
        per_sec
    );
    Ok(ExitCode::SUCCESS)
}

fn serve(args: &[String]) -> Result<ExitCode, String> {
    let mut db = "store.db".to_string();
    let mut port = 8765u16;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--db" => {
                db = it
                    .next()
                    .ok_or_else(|| format!("--db требует путь\n\n{USAGE}"))?
                    .clone()
            }
            "--port" => {
                port = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| format!("--port требует число\n\n{USAGE}"))?
            }
            other => return Err(format!("лишний аргумент `{other}`\n\n{USAGE}")),
        }
    }
    cli::ensure_db(&db).map_err(|e| format!("хранилище `{db}`: {e}"))?;
    println!("клиент пользователя: http://127.0.0.1:{port}  (хранилище: {db})");
    println!("страница работает офлайн; остановить — Ctrl+C");
    cli::serve::serve(&cli::serve::ServeOptions { db, port }).map_err(|e| e.to_string())?;
    Ok(ExitCode::SUCCESS)
}

fn analyze(args: &[String]) -> Result<ExitCode, String> {
    let mut path = None;
    let mut window_days = 7u32;
    let mut db = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--window-days" => {
                let value = it.next().ok_or("--window-days требует число")?;
                window_days = value
                    .parse::<u32>()
                    .map_err(|_| format!("--window-days: не число `{value}`"))?
                    .max(1);
            }
            "--db" => {
                db = Some(it.next().ok_or("--db требует путь")?.clone());
            }
            other => {
                if path.replace(other.to_string()).is_some() {
                    return Err("указано больше одного файла экспорта".to_string());
                }
            }
        }
    }
    let path = path.ok_or("не указан файл экспорта")?;
    let json = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    let report = cli::analyze(&json, window_days, db.as_deref()).map_err(|e| e.to_string())?;

    println!("чатов: {}", report.chats);
    println!("сообщений: {}", report.messages);
    println!("окон по {window_days} дн.: {}", report.windows);
    if report.vector.is_empty() {
        println!("вектор профиля: пусто (нет данных)");
    } else {
        let values: Vec<String> = report.vector.iter().map(|v| format!("{v:.3}")).collect();
        println!("вектор профиля: [{}]", values.join(", "));
    }
    for h in &report.horizons {
        if h.vector.is_empty() {
            println!("за {} дн.: нет данных", h.days);
        } else {
            let values: Vec<String> = h.vector.values.iter().map(|v| format!("{v:.3}")).collect();
            println!(
                "за {} дн.: [{}] (окон: {})",
                h.days,
                values.join(", "),
                h.windows
            );
        }
    }
    match report.circadian.peak_hour {
        Some(hour) => println!(
            "циркад: пик {}:00–{}:00, ночь {:.1}%, сообщений {}",
            hour,
            (hour + 1) % 24,
            report.circadian.night_share * 100.0,
            report.circadian.messages
        ),
        None => println!("циркад: нет данных"),
    }
    if report.per_chat.len() > 1 {
        println!("по чатам:");
        for chat in &report.per_chat {
            let vector: Vec<String> = chat
                .vector
                .values
                .iter()
                .map(|v| format!("{v:.3}"))
                .collect();
            println!(
                "  чат {:016x}: окон {}, вектор [{}]",
                chat.chat_id_hash,
                chat.windows,
                vector.join(", ")
            );
            for h in &chat.horizons {
                if h.vector.is_empty() {
                    continue;
                }
                let values: Vec<String> =
                    h.vector.values.iter().map(|v| format!("{v:.3}")).collect();
                println!("    за {} дн.: [{}]", h.days, values.join(", "));
            }
            match &chat.drift {
                Some(s) => println!(
                    "    дрейф: {:.2} -> {:.2} в день (балл {:.2})",
                    s.baseline, s.recent, s.score
                ),
                None => println!("    дрейф: нет (данных меньше трёх месяцев или режим стабилен)"),
            }
        }
    }
    if db.is_some() {
        println!("сохранено в SQLite");
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(feature = "live-session")]
fn session_path(args: &[String]) -> Result<String, String> {
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "--session" {
            return it
                .next()
                .cloned()
                .ok_or_else(|| "--session требует путь".to_string());
        }
    }
    Ok(default_session_path())
}

#[cfg(feature = "live-session")]
fn default_session_path() -> String {
    session::live::DEFAULT_SESSION_FILE.to_string()
}

#[cfg(feature = "live-session")]
fn live(command: &str, args: &[String]) -> Result<ExitCode, String> {
    use session::live::{LiveConfig, LiveSession};

    let path = session_path(args)?;
    let config = if command == "probe" {
        let api_id =
            std::env::var("TELEGRAM_API_ID").map_err(|_| "нет TELEGRAM_API_ID".to_string())?;
        LiveConfig::api_only(&api_id, &path).map_err(|e| e.to_string())?
    } else {
        LiveConfig::from_env(&path).map_err(|e| e.to_string())?
    };
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;

    runtime.block_on(async move {
        let mut live = LiveSession::open(&config)
            .await
            .map_err(|e| e.to_string())?;
        match command {
            "probe" => {
                let dc = live.nearest_dc().await.map_err(|e| e.to_string())?;
                println!("соединение с Telegram установлено — {dc}");
                Ok(ExitCode::SUCCESS)
            }
            "login" => {
                if live.is_authorized().await.map_err(|e| e.to_string())? {
                    println!("сессия уже авторизована: {path}");
                    return Ok(ExitCode::SUCCESS);
                }
                live.ensure_login(|| {
                    eprint!("код из Telegram: ");
                    let mut line = String::new();
                    std::io::stdin().read_line(&mut line).ok()?;
                    Some(line)
                })
                .await
                .map_err(|e| e.to_string())?;
                println!("вход выполнен, сессия сохранена: {path}");
                Ok(ExitCode::SUCCESS)
            }
            _ => {
                let mut stream = live.stream().await.map_err(|e| e.to_string())?;
                println!("слушаю обновления (Ctrl+C — выход)");
                loop {
                    match LiveSession::next_event(&mut stream).await {
                        Ok(Some(ev)) => println!(
                            "чат {} · автор {} · {} симв. · {}",
                            ev.chat_id_hash, ev.author_id_hash, ev.length_chars, ev.timestamp
                        ),
                        Ok(None) => continue,
                        Err(e) => return Err(e.to_string()),
                    }
                }
            }
        }
    })
}

#[cfg(not(feature = "live-session"))]
fn live(command: &str, _args: &[String]) -> Result<ExitCode, String> {
    Err(format!(
        "команда `{command}` доступна только в сборке с флагом:\n  cargo run -p cli --features live-session -- {command}"
    ))
}
