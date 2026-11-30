//! `dispersonality login <session>` — вход в Telegram с хоста.
//! `dispersonality probe <session>` — живёт ли сохранённая сессия.
//! `dispersonality watch <session>` — слушать обновления и печатать факт
//! нового сообщения: ни текста, ни названий чатов в вывод не попадает.
//!
//! Клиент на телефоне ходит в те же функции через `crates/ffi`; CLI нужен
//! для проверки ядра на хосте, где нет Android.

#[cfg(feature = "live-session")]
mod inner {
    use std::io::Write;
    use std::path::Path;

    use session::live::{LiveConfig, LiveFlow};

    pub struct Args {
        pub session: String,
    }

    fn usage() -> ! {
        eprintln!(
            "использование: dispersonality <login|probe|watch> <session>\n\
             переменные: TELEGRAM_API_ID, TELEGRAM_API_HASH, TELEGRAM_PHONE"
        );
        std::process::exit(2)
    }

    pub fn parse() -> (String, Args) {
        let mut args = std::env::args().skip(1);
        let command = args.next().unwrap_or_else(|| usage());
        let session = args.next().unwrap_or_else(|| usage());
        (command, Args { session })
    }

    pub async fn run(command: &str, args: Args) -> Result<(), String> {
        let config = LiveConfig::from_env(Path::new(&args.session)).map_err(|e| e.to_string())?;
        let mut flow = LiveFlow::open(&config).await.map_err(|e| e.to_string())?;
        match command {
            "probe" => {
                let alive = flow.is_authorized().await.map_err(|e| e.to_string())?;
                println!("{}", if alive { "authorized" } else { "code_needed" });
                Ok(())
            }
            "login" => {
                if flow.is_authorized().await.map_err(|e| e.to_string())? {
                    println!("authorized");
                    return Ok(());
                }
                flow.request_code().await.map_err(|e| e.to_string())?;
                println!("код отправлен в приложение Telegram; введите его:");
                std::io::stdout().flush().ok();
                let code = tokio::task::spawn_blocking(|| {
                    let mut line = String::new();
                    std::io::stdin().read_line(&mut line).map(|_| line)
                })
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?
                .trim()
                .to_string();
                let state = flow.submit_code(&code).await.map_err(|e| e.to_string())?;
                println!("{state:?}");
                Ok(())
            }
            "watch" => {
                if !flow.is_authorized().await.map_err(|e| e.to_string())? {
                    return Err("сессия не авторизована: сначала login".to_string());
                }
                let mut stream = flow.stream().await.map_err(|e| e.to_string())?;
                println!("слушаю; Ctrl+C — выход");
                loop {
                    match LiveFlow::next_event(&mut stream).await {
                        Ok(true) => println!("событие"),
                        Ok(false) => continue,
                        Err(e) => return Err(e.to_string()),
                    }
                }
            }
            other => Err(format!("неизвестная команда `{other}`")),
        }
    }
}

fn main() -> std::process::ExitCode {
    #[cfg(not(feature = "live-session"))]
    {
        eprintln!("собрано без фичи live-session: cargo run --features live-session");
        std::process::ExitCode::from(1)
    }
    #[cfg(feature = "live-session")]
    {
        let (command, args) = inner::parse();
        let runtime = match tokio::runtime::Runtime::new() {
            Ok(runtime) => runtime,
            Err(e) => {
                eprintln!("рантайм: {e}");
                return std::process::ExitCode::FAILURE;
            }
        };
        match runtime.block_on(inner::run(&command, args)) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("ошибка: {e}");
                std::process::ExitCode::FAILURE
            }
        }
    }
}
