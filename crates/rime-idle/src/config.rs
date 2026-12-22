//! Configuração do rime-idle.
//!
//! Regra das etapas: se o arquivo do usuário tiver qualquer `[timeout.NOME]`, só as
//! etapas dele valem (as padrão saem). Numa etapa do usuário, as chaves que faltarem vêm
//! do modelo `[timeout.*]`, nunca da etapa padrão de mesmo nome.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rime_core::conf::{Entry, Section};
use rime_core::{Conf, Diagnostics, value};

/// Maior tempo aceito pelo protocolo (milissegundos em 32 bits, ~49 dias).
const MAX_AFTER: Duration = Duration::from_millis(u32::MAX as u64);

/// Palavras que o `sh` trata como embutidas ou reservadas: não há arquivo a procurar.
const SH_BUILTINS: &[&str] = &[
    ".", ":", "[", "alias", "bg", "break", "case", "cd", "command", "continue", "do", "done", "echo", "elif", "else",
    "esac", "eval", "exec", "exit", "export", "false", "fi", "fg", "for", "getopts", "hash", "if", "in", "jobs", "kill",
    "local", "printf", "pwd", "read", "readonly", "return", "set", "shift", "test", "then", "time", "times", "trap",
    "true", "type", "ulimit", "umask", "unset", "until", "wait", "while",
];

/// Caracteres de sintaxe do shell. Se a primeira palavra tiver algum, não se adivinha o programa.
const SH_SYNTAX: &[char] = &[
    '"', '\'', '`', '$', '=', '(', ')', '{', '}', ';', '|', '&', '<', '>', '\\', '*', '?', '[', ']', '!', '#',
];

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub name: String,
    pub after: Duration,
    pub command: Option<String>,
    pub resume: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub respect_inhibitors: bool,
    pub steps: Vec<Step>,
    pub before_sleep: Option<String>,
    pub after_sleep: Option<String>,
    pub lock_session: Option<String>,
}

impl Config {
    pub fn from_conf(conf: &Conf, diag: &mut Diagnostics) -> Self {
        let respect_inhibitors =
            conf.parse_with("general", "respect-inhibitors", diag, value::boolean).unwrap_or(true);

        let template = conf.section("timeout.*");
        let step_sections: Vec<&Section> = conf
            .sections()
            .iter()
            .filter(|s| s.name.strip_prefix("timeout.").is_some_and(|n| !n.is_empty() && n != "*"))
            .collect();
        let user_defines_steps = step_sections.iter().any(|s| s.entries.iter().any(|e| !e.origin.is_default()));

        let mut steps = Vec::new();
        for section in step_sections {
            let name = section.name["timeout.".len()..].to_string();
            // Com etapas do usuário, só valem os valores escritos por ele.
            let pick = |key: &str| -> Option<&Entry> {
                let mut e = section.entries.iter().find(|e| e.key == key);
                if user_defines_steps {
                    // Descarta o valor herdado do padrão (camada anterior ou só padrão).
                    e = e.filter(|e| !e.origin.is_default());
                }
                e.or_else(|| template.and_then(|t| t.entries.iter().find(|e| e.key == key)))
            };
            if user_defines_steps && !section.entries.iter().any(|e| !e.origin.is_default()) {
                continue; // etapa só do padrão: substituída pelas do usuário
            }

            let after = match pick("after") {
                Some(e) => match value::duration(&e.value) {
                    Ok(d) if d.is_zero() => {
                        diag.warn(format!("{}: [timeout.{name}] after = {}: use um tempo maior que zero", e.origin, e.value));
                        continue;
                    }
                    Ok(d) if d > MAX_AFTER => {
                        diag.warn(format!("{}: [timeout.{name}] after = {}: tempo grande demais", e.origin, e.value));
                        continue;
                    }
                    Ok(d) => d,
                    Err(err) => {
                        diag.warn(format!("{}: [timeout.{name}] after = {}: {err}; etapa ignorada", e.origin, e.value));
                        continue;
                    }
                },
                None => Duration::from_secs(300),
            };
            let text = |key: &str| pick(key).map(|e| e.value.trim().to_string()).filter(|v| !v.is_empty());
            let (command, resume) = (text("command"), text("resume"));
            if command.is_none() && resume.is_none() {
                if user_defines_steps && let Some(e) = section.entries.iter().find(|e| !e.origin.is_default()) {
                    diag.warn(format!("{}: [timeout.{name}] sem command nem resume; etapa ignorada", e.origin));
                }
                continue;
            }
            steps.push(Step { name, after, command, resume });
        }
        steps.sort_by_key(|s| s.after);

        let command = |section: &str| {
            conf.get(section, "command").map(str::trim).filter(|v| !v.is_empty()).map(String::from)
        };
        Self {
            respect_inhibitors,
            steps,
            before_sleep: command("before-sleep"),
            after_sleep: command("after-sleep"),
            lock_session: command("lock-session"),
        }
    }
}

/// Avisa cada comando efetivo cujo programa não existe. Confere só a primeira palavra:
/// caminhos com `/` e `~/` direto no arquivo; sem barra, nas pastas de `search_path`.
/// Fica fora de [`Config::from_conf`] para que os testes de configuração não dependam da
/// máquina. Não avisa quando há sintaxe de shell, embutido ou `~usuario` (falso aviso é pior
/// que silêncio). `home` é o `$HOME` já lido (sem ele, `~/` não é conferido).
pub fn check_programs(config: &Config, search_path: &[PathBuf], home: Option<&Path>, diag: &mut Diagnostics) {
    let mut commands: Vec<(String, &str)> = Vec::new();
    for step in &config.steps {
        if let Some(cmd) = &step.command {
            commands.push((format!("[timeout.{}] command", step.name), cmd));
        }
        if let Some(cmd) = &step.resume {
            commands.push((format!("[timeout.{}] resume", step.name), cmd));
        }
    }
    let logind = [
        ("[before-sleep] command", &config.before_sleep),
        ("[after-sleep] command", &config.after_sleep),
        ("[lock-session] command", &config.lock_session),
    ];
    for (label, cmd) in logind {
        if let Some(cmd) = cmd {
            commands.push((label.to_string(), cmd));
        }
    }

    let mut avisados = HashSet::new();
    for (label, cmd) in &commands {
        let Some(prog) = program_is_missing(cmd, search_path, home) else { continue };
        if !avisados.insert((label.clone(), prog.clone())) {
            continue;
        }
        let motivo = if prog.contains('/') { "arquivo não encontrado ou não executável" } else { "programa não encontrado no PATH" };
        diag.warn(format!("{label}: {motivo}: {prog}"));
    }
}

/// Primeira palavra do comando, se dá para conferi-la sem risco de falso aviso.
fn first_word(command: &str) -> Option<&str> {
    let word = command.split_whitespace().next()?;
    let shell_only = word.contains(SH_SYNTAX) || SH_BUILTINS.contains(&word) || (word.starts_with('~') && !word.starts_with("~/"));
    (!shell_only).then_some(word)
}

/// A primeira palavra do comando quando ela não existe (ou não é executável); `None` quando
/// existe ou quando não dá para conferir.
fn program_is_missing(command: &str, search_path: &[PathBuf], home: Option<&Path>) -> Option<String> {
    let word = first_word(command)?;
    let found = match word.strip_prefix("~/") {
        Some(rest) => is_executable(&home?.join(rest)),
        None if word.contains('/') => is_executable(Path::new(word)),
        None => search_path.iter().any(|dir| is_executable(&dir.join(word))),
    };
    (!found).then(|| word.to_string())
}

/// Arquivo regular com alguma permissão de execução (segue links simbólicos).
fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Duração legível para mensagens: `4m`, `1h30m`, `45s`.
pub fn human(d: Duration) -> String {
    let secs = d.as_secs();
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    let mut out = String::new();
    if h > 0 {
        out.push_str(&format!("{h}h"));
    }
    if m > 0 {
        out.push_str(&format!("{m}m"));
    }
    if s > 0 || out.is_empty() {
        out.push_str(&format!("{s}s"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rime_core::conf::DEFAULT_SOURCE;

    fn build(user: &str) -> (Config, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let mut conf = Conf::parse(crate::DEFAULT_CONF, DEFAULT_SOURCE, &mut d);
        let user = Conf::parse(user, "user.conf", &mut d);
        user.warn_unknown_against(&conf, &mut d);
        conf.merge(user);
        (Config::from_conf(&conf, &mut d), d)
    }

    fn names(c: &Config) -> Vec<&str> {
        c.steps.iter().map(|s| s.name.as_str()).collect()
    }

    #[test]
    fn defaults() {
        let (c, d) = build("");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(names(&c), ["dim", "lock", "screen-off"]);
        assert_eq!(c.steps[0].after, Duration::from_secs(240));
        assert_eq!(c.steps[1].resume, None);
        assert_eq!(c.before_sleep.as_deref(), Some("~/.cargo/bin/rime-lock --daemonize"));
        assert_eq!(c.after_sleep, None);
        assert!(c.respect_inhibitors);
    }

    #[test]
    fn user_steps_replace_defaults() {
        let (c, d) = build("[timeout.lock]\nafter = 10m\n[timeout.suspend]\nafter = 30m\ncommand = systemctl suspend\n");
        assert_eq!(names(&c), ["suspend"]);
        // [timeout.lock] do usuário só tem `after`: o comando padrão de lock NÃO é herdado;
        // sem comando a etapa é ignorada, com aviso.
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
        assert!(d.messages()[0].contains("sem command"));
    }

    #[test]
    fn same_name_step_uses_only_user_values() {
        let (c, _) = build("[timeout.lock]\nafter = 10m\ncommand = swaylock\n");
        assert_eq!(names(&c), ["lock"]);
        assert_eq!(c.steps[0].after, Duration::from_secs(600));
        assert_eq!(c.steps[0].command.as_deref(), Some("swaylock"));
        assert_eq!(c.steps[0].resume, None);
    }

    #[test]
    fn missing_after_uses_template() {
        let (c, _) = build("[timeout.x]\ncommand = true\n");
        assert_eq!(c.steps[0].after, Duration::from_secs(300));
    }

    #[test]
    fn non_step_sections_still_layer() {
        let (c, d) = build("[before-sleep]\ncommand = \"\"\n[general]\nrespect-inhibitors = false\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(names(&c), ["dim", "lock", "screen-off"]);
        assert_eq!(c.before_sleep, None);
        assert!(!c.respect_inhibitors);
    }

    #[test]
    fn invalid_after_warns_and_skips() {
        let (c, d) = build("[timeout.a]\nafter = logo\ncommand = x\n[timeout.b]\nafter = 0\ncommand = y\n[timeout.c]\nafter = 1m\ncommand = z\n");
        assert_eq!(names(&c), ["c"]);
        assert_eq!(d.messages().len(), 2, "{:?}", d.messages());
    }

    /// Pasta temporária própria de um teste; é apagada ao sair do escopo (mesmo com falha).
    struct Tmp(PathBuf);

    impl Tmp {
        fn new(nome: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("rime-idle-teste-{nome}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Tmp(dir)
        }

        /// Cria um arquivo (com o modo dado) dentro da pasta e devolve o caminho.
        fn arquivo(&self, rel: &str, modo: u32) -> PathBuf {
            let p = self.0.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, "#!/bin/sh\n").unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(modo)).unwrap();
            p
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Config montada à mão, com comandos escolhidos pelo teste.
    fn com_comandos(command: &str, resume: Option<&str>, logind: [Option<&str>; 3]) -> Config {
        Config {
            respect_inhibitors: true,
            steps: vec![Step {
                name: "x".into(),
                after: Duration::from_secs(60),
                command: Some(command.into()),
                resume: resume.map(String::from),
            }],
            before_sleep: logind[0].map(String::from),
            after_sleep: logind[1].map(String::from),
            lock_session: logind[2].map(String::from),
        }
    }

    fn avisos(c: &Config, path: &[PathBuf], home: Option<&Path>) -> Vec<String> {
        let mut d = Diagnostics::new("teste");
        check_programs(c, path, home, &mut d);
        d.messages().to_vec()
    }

    #[test]
    fn programa_procurado_no_path() {
        let tmp = Tmp::new("path");
        tmp.arquivo("bin/prog", 0o755);
        let vazio = tmp.0.join("vazio");
        fs::create_dir_all(&vazio).unwrap();
        let com = com_comandos("prog --x", None, [None, None, None]);
        assert!(avisos(&com, &[tmp.0.join("bin")], None).is_empty());
        let msgs = avisos(&com, &[vazio], None);
        assert_eq!(msgs, ["[timeout.x] command: programa não encontrado no PATH: prog"]);
    }

    #[test]
    fn caminho_absoluto_precisa_ser_executavel() {
        let tmp = Tmp::new("abs");
        let nao_exec = tmp.arquivo("solto", 0o644).display().to_string();
        let exec = tmp.arquivo("ok", 0o755).display().to_string();
        let msgs = avisos(&com_comandos(&format!("{nao_exec} -a"), None, [None; 3]), &[], None);
        assert_eq!(msgs.len(), 1, "{msgs:?}");
        assert!(msgs[0].starts_with("[timeout.x] command: arquivo não encontrado ou não executável: "));
        assert!(avisos(&com_comandos(&exec, None, [None; 3]), &[], None).is_empty());
        // Caminho inexistente também avisa.
        let inexistente = tmp.0.join("nao-existe").display().to_string();
        assert_eq!(avisos(&com_comandos(&inexistente, None, [None; 3]), &[], None).len(), 1);
    }

    #[test]
    fn til_expandido_com_o_home_recebido() {
        let tmp = Tmp::new("home");
        let com = com_comandos("~/.cargo/bin/rime-lock --daemonize", None, [None; 3]);
        // Sem o arquivo: aviso que mostra o caminho como foi escrito.
        let msgs = avisos(&com, &[], Some(&tmp.0));
        assert_eq!(msgs.len(), 1, "{msgs:?}");
        assert!(msgs[0].ends_with("~/.cargo/bin/rime-lock"), "{msgs:?}");
        // Com o arquivo executável dentro do home recebido: sem aviso.
        tmp.arquivo(".cargo/bin/rime-lock", 0o755);
        assert!(avisos(&com, &[], Some(&tmp.0)).is_empty());
        // Sem HOME não dá para conferir: silêncio.
        assert!(avisos(&com_comandos("~/.cargo/bin/rime-lock", None, [None; 3]), &[], None).is_empty());
    }

    #[test]
    fn sintaxe_de_shell_e_embutidos_nao_avisam() {
        let sem_aviso = [
            "prog;outro",
            "prog&",
            "VAR=1 prog",
            "\"prog\" x",
            "'prog' x",
            "$HOME/x",
            "`x`",
            "a|b",
            "(x)",
            "{ x; }",
            "*",
            "x?",
            "[ -f x ]",
            "!x",
            "x#",
            "a\\b",
            "cd /tmp",
            "exec x",
            "true",
            "echo oi",
            "test -f x",
            "if x",
            "kill 1",
            "~otro/x",
        ];
        for cmd in sem_aviso {
            assert_eq!(program_is_missing(cmd, &[], None), None, "comando {cmd}");
        }
        // `sleep` não é embutido: sem ele no PATH, avisa.
        assert_eq!(program_is_missing("sleep 5", &[], None), Some("sleep".into()));
        assert_eq!(program_is_missing("", &[], None), None);
    }

    #[test]
    fn todas_as_secoes_sao_conferidas() {
        let com = Config {
            respect_inhibitors: true,
            steps: vec![Step {
                name: "x".into(),
                after: Duration::from_secs(60),
                command: Some("nao-existe-1".into()),
                resume: Some("nao-existe-2".into()),
            }],
            before_sleep: Some("nao-existe-3".into()),
            after_sleep: Some("nao-existe-4".into()),
            lock_session: Some("nao-existe-5".into()),
        };
        let msgs = avisos(&com, &[], None);
        assert_eq!(msgs.len(), 5, "{msgs:?}");
        for (rotulo, prog) in [
            ("[timeout.x] command", "nao-existe-1"),
            ("[timeout.x] resume", "nao-existe-2"),
            ("[before-sleep] command", "nao-existe-3"),
            ("[after-sleep] command", "nao-existe-4"),
            ("[lock-session] command", "nao-existe-5"),
        ] {
            assert!(msgs.contains(&format!("{rotulo}: programa não encontrado no PATH: {prog}")), "{msgs:?}");
        }
    }

    #[test]
    fn mesmo_aviso_nao_se_repete() {
        let step = |nome: &str| Step {
            name: nome.into(),
            after: Duration::from_secs(60),
            command: Some("nao-existe-1".into()),
            resume: None,
        };
        let com = Config {
            respect_inhibitors: true,
            steps: vec![step("x"), step("x")],
            before_sleep: None,
            after_sleep: None,
            lock_session: None,
        };
        assert_eq!(avisos(&com, &[], None).len(), 1);
    }

    #[test]
    fn padrao_usa_caminho_completo_para_rime_lock() {
        // Regressão: as unidades do systemd não têm ~/.cargo/bin no PATH.
        let linhas: Vec<&str> = crate::DEFAULT_CONF
            .lines()
            .filter(|l| !l.trim_start().starts_with('#') && l.contains("rime-lock"))
            .collect();
        assert_eq!(linhas.len(), 3, "{linhas:?}");
        for linha in linhas {
            assert!(linha.contains("command = \"~/.cargo/bin/rime-lock --daemonize\""), "{linha}");
        }
        let (c, _) = build("");
        let lock = c.steps.iter().find(|s| s.name == "lock").unwrap();
        for cmd in [lock.command.as_deref(), c.before_sleep.as_deref(), c.lock_session.as_deref()] {
            let cmd = cmd.unwrap();
            assert!(cmd.starts_with("~/") && cmd.contains('/'), "{cmd}");
        }
    }

    #[test]
    fn padrao_com_rime_lock_instalado_nao_avisa() {
        let tmp = Tmp::new("padrao");
        let (c, _) = build("");
        // Sem o rime-lock no home: os três comandos são avisados.
        let msgs = avisos(&c, &[], Some(&tmp.0));
        assert_eq!(msgs.iter().filter(|m| m.contains("rime-lock")).count(), 3, "{msgs:?}");
        // Com ele instalado em ~/.cargo/bin: nenhum aviso sobre o rime-lock.
        tmp.arquivo(".cargo/bin/rime-lock", 0o755);
        let msgs = avisos(&c, &[], Some(&tmp.0));
        assert!(msgs.iter().all(|m| !m.contains("rime-lock")), "{msgs:?}");
    }

    #[test]
    fn after_entre_o_maximo_do_protocolo_e_o_teto_avisa() {
        // Aceito até MAX_AFTER (u32::MAX ms, ~49 dias); acima disso, o aviso do rime-idle
        // (não o de duração) e a etapa é ignorada, mesmo que value::duration aceite o valor.
        let (c, d) = build("[timeout.ok]\nafter = 4294967s\ncommand = x\n[timeout.longo]\nafter = 5000000s\ncommand = y\n");
        assert_eq!(names(&c), ["ok"]);
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
        assert!(d.messages()[0].contains("tempo grande demais"), "{:?}", d.messages());
    }

    #[test]
    fn human_durations() {
        assert_eq!(human(Duration::from_secs(240)), "4m");
        assert_eq!(human(Duration::from_secs(5400)), "1h30m");
        assert_eq!(human(Duration::from_secs(45)), "45s");
        assert_eq!(human(Duration::ZERO), "0s");
    }
}
