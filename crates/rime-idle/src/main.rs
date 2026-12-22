//! rime-idle: daemon de inatividade do rime-shell.
//!
//! Sem interface gráfica. Usa o protocolo ext-idle-notify-v1 para saber quando o usuário
//! ficou sem usar o computador e executa os comandos de cada etapa `[timeout.NOME]`; com
//! o logind, executa comandos antes e depois de suspender e ao bloquear a sessão.

mod config;
mod logind;
mod runner;
mod wayland;

use std::path::PathBuf;
use std::process::ExitCode;

use config::{Config, check_programs, human};
use wayland::Event;

pub const PROGRAM: &str = "rime-idle";
pub const DEFAULT_CONF: &str = include_str!("../rime-idle.conf");

fn help() -> String {
    format!(
        "\
rime-idle: daemon de inatividade do rime-shell

USO:
    rime-idle [OPÇÕES]

Executa comandos depois de um tempo sem uso (etapas [timeout.NOME]), antes e depois
de suspender ([before-sleep], [after-sleep]) e quando a sessão é bloqueada pelo
logind ([lock-session], ex.: `loginctl lock-session`).

OPÇÕES:
    -v, --verbose         Mostra cada etapa e comando executado

CONFIGURAÇÃO:
    ~/.config/rime-idle/rime-idle.conf  (veja --print-default)
    Se o seu arquivo tiver qualquer [timeout.NOME], as suas etapas substituem as padrão.

{}",
        rime_core::cli::COMMON_HELP
    )
}

fn main() -> ExitCode {
    let mut startup = match rime_core::bootstrap(PROGRAM, env!("CARGO_PKG_VERSION"), &help(), DEFAULT_CONF) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let mut verbose = false;
    for arg in std::mem::take(&mut startup.args) {
        match arg.as_str() {
            "-v" | "--verbose" => verbose = true,
            other => {
                eprintln!("{PROGRAM}: opção desconhecida: {other} (veja --help)");
                return ExitCode::from(2);
            }
        }
    }
    let config = Config::from_conf(&startup.conf, &mut startup.diagnostics);
    // Confere os programas dos comandos com o PATH deste processo (o do terminal, com
    // --check-config; o da unidade do systemd, no serviço, e então o aviso vai para o journal).
    let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/local/bin:/usr/bin:/bin".into());
    let search_path: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    check_programs(&config, &search_path, home.as_deref(), &mut startup.diagnostics);
    if let Some(code) = startup.finish() {
        return code;
    }
    runner::set_verbose(verbose);

    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("{PROGRAM}: {e}");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(run(config))
}

async fn run(config: Config) -> ExitCode {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let afters: Vec<_> = config.steps.iter().map(|s| s.after).collect();
    match wayland::start(&afters, config.respect_inhibitors, tx) {
        Ok(setup) => {
            if !setup.inhibitors_as_requested {
                runner::log(
                    "respect-inhibitors = false não é suportado por este compositor (ext-idle-notify-v1 versão 1); os inibidores serão respeitados",
                );
            }
        }
        Err(e) => {
            runner::log(e);
            return ExitCode::FAILURE;
        }
    }
    for s in &config.steps {
        runner::info(format!(
            "etapa {} após {}: {}{}",
            s.name,
            human(s.after),
            s.command.as_deref().unwrap_or("(nenhum comando)"),
            s.resume.as_deref().map(|r| format!("; ao voltar: {r}")).unwrap_or_default()
        ));
    }
    if config.steps.is_empty() {
        runner::info("nenhuma etapa [timeout.*] configurada");
    }

    let cmds = logind::Commands {
        before_sleep: config.before_sleep.clone(),
        after_sleep: config.after_sleep.clone(),
        lock_session: config.lock_session.clone(),
    };
    if !cmds.is_empty() {
        tokio::spawn(logind::run(cmds));
    }

    while let Some(event) = rx.recv().await {
        match event {
            Event::Idle(i) => {
                let step = &config.steps[i];
                runner::info(format!("sem uso há {}: etapa {}", human(step.after), step.name));
                if let Some(cmd) = &step.command {
                    runner::run(cmd, &format!("timeout.{}", step.name));
                }
            }
            Event::Resumed(i) => {
                let step = &config.steps[i];
                runner::info(format!("de volta: etapa {}", step.name));
                if let Some(cmd) = &step.resume {
                    runner::run(cmd, &format!("timeout.{} (resume)", step.name));
                }
            }
            Event::Gone(reason) => {
                runner::log(format!("a conexão com o compositor acabou: {reason}"));
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}
