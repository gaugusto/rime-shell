//! Configuração do rime-idle.
//!
//! Regra das etapas: se o arquivo do usuário tiver qualquer `[timeout.NOME]`, só as
//! etapas dele valem (as padrão saem). Numa etapa do usuário, as chaves que faltarem vêm
//! do modelo `[timeout.*]`, nunca da etapa padrão de mesmo nome.

use std::time::Duration;

use rime_core::conf::{Entry, Section};
use rime_core::{Conf, Diagnostics, value};

/// Maior tempo aceito pelo protocolo (milissegundos em 32 bits, ~49 dias).
const MAX_AFTER: Duration = Duration::from_millis(u32::MAX as u64);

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
        assert_eq!(c.before_sleep.as_deref(), Some("rime-lock --daemonize"));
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

    #[test]
    fn human_durations() {
        assert_eq!(human(Duration::from_secs(240)), "4m");
        assert_eq!(human(Duration::from_secs(5400)), "1h30m");
        assert_eq!(human(Duration::from_secs(45)), "45s");
        assert_eq!(human(Duration::ZERO), "0s");
    }
}
