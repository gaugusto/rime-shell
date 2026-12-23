//! Opções do rime-power: `[general]` e `[action.*]` do `.conf`, mais a linha de comando.

use std::time::Duration;

use rime_core::{value, Conf, Diagnostics};

use crate::menu::{ActionId, Slot};

pub fn help() -> String {
    format!(
        "\
rime-power: menu de energia em tela inteira (sair, suspender, reiniciar, desligar)

USO:
    rime-power [OPÇÕES]

O menu abre centrado na tela. Se já houver uma instância aberta (por exemplo, quando o
mesmo atalho é usado de novo), ela é fechada: um atalho serve para abrir e fechar.

OPÇÕES:
        --output NOME    Mostra no monitor NOME (padrão: o monitor ativo).
        --dry-run        Não executa a ação escolhida: imprime o comando que rodaria e sai.
                         Serve para testar o menu sem desligar nada.

TECLAS:
    ←/→, Tab/Shift+Tab        Muda o botão selecionado
    ↑/↓                       Sobe e desce (na coluna e na grade; na linha não faz nada)
    Enter, espaço             Segura para ativar o botão selecionado
    letra do botão            Segura para ativar o botão (l sair, s suspender, r reiniciar, d desligar)
    Esc                       Fecha (um clique fora dos botões também fecha)

Segurar o Enter, a letra ou o botão esquerdo do mouse por um tempo (`hold-ms`, 1000 ms por
padrão) ativa o botão; ao soltar antes, nada acontece. Com `hold-ms = 0`, a ativação é imediata.

CONFIGURAÇÃO:
    ~/.config/rime-power/rime-power.conf  (veja --print-default)

{}",
        rime_core::cli::COMMON_HELP
    )
}

/// Uma ação do menu, como está no `.conf`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub id: ActionId,
    pub label: String,
    /// Nome do ícone (freedesktop); vazio = o botão mostra só o rótulo.
    pub icon: Option<String>,
    pub key: Option<char>,
    /// Comando executado com `sh -c`, em processo destacado.
    pub command: String,
    pub confirm: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Na ordem em que aparecem no menu.
    pub actions: Vec<Action>,
    pub selected: ActionId,
    /// Rótulo do botão enquanto espera a confirmação.
    pub confirm_label: String,
    /// Tempo que a tecla ou o clique precisa ser mantido para ativar um botão. Zero = ativa ao
    /// pressionar. Com tempo, segurar já confirma: a confirmação de duas ativações não vale.
    pub hold: Duration,
    /// Monitor pedido com `--output`; sem ele, o monitor ativo.
    pub output: Option<String>,
    /// Imprime o comando em vez de executar.
    pub dry_run: bool,
}

impl Config {
    pub fn slots(&self) -> Vec<Slot> {
        // Com contagem, segurar já é a confirmação: a segunda ativação não é pedida.
        let confirm_by_activation = self.hold.is_zero();
        self.actions
            .iter()
            .map(|a| Slot { action: a.id, key: a.key, confirm: a.confirm && confirm_by_activation })
            .collect()
    }

    pub fn action(&self, id: ActionId) -> &Action {
        self.actions.iter().find(|a| a.id == id).expect("toda ação tem uma entrada na configuração")
    }
}

/// Padrões de cada ação (usados se a chave faltar no `.conf`).
fn defaults(id: ActionId) -> (&'static str, &'static str, Option<char>, &'static str, bool) {
    match id {
        ActionId::Logout => ("Sair", "system-log-out-symbolic", Some('l'), "niri msg action quit --skip-confirmation", true),
        ActionId::Suspend => ("Suspender", "weather-clear-night-symbolic", Some('s'), "systemctl suspend", false),
        ActionId::Reboot => ("Reiniciar", "system-reboot-symbolic", Some('r'), "systemctl reboot", true),
        ActionId::Poweroff => ("Desligar", "system-shutdown-symbolic", Some('d'), "systemctl poweroff", true),
    }
}

/// `args` são as opções específicas (as comuns já foram tratadas pelo rime-core).
pub fn parse(args: Vec<String>, conf: &Conf, diag: &mut Diagnostics) -> Result<Config, String> {
    let order = conf
        .parse_with("general", "order", diag, parse_order)
        .unwrap_or_else(|| ActionId::ALL.to_vec());
    let selected = conf
        .parse_with("general", "selected", diag, |v| {
            ActionId::parse(v).ok_or_else(|| "use logout, suspend, reboot ou poweroff".to_string())
        })
        .unwrap_or(ActionId::Logout);
    let confirm_label = text(conf, "general", "confirm-label").unwrap_or_else(|| "Confirmar?".into());
    let hold = conf
        .parse_with("general", "hold-ms", diag, parse_hold)
        .map(Duration::from_millis)
        .unwrap_or(Duration::from_millis(HOLD_MS_PADRAO));

    let mut actions: Vec<Action> = Vec::with_capacity(order.len());
    for id in order {
        actions.push(action(conf, id, diag));
    }
    check_duplicate_keys(&actions, diag);

    let mut output = None;
    let mut dry_run = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--output" => output = Some(args.next().ok_or("--output precisa do nome do monitor")?),
            "--dry-run" => dry_run = true,
            other => return Err(format!("opção desconhecida: {other}")),
        }
    }

    Ok(Config { actions, selected, confirm_label, hold, output, dry_run })
}

fn action(conf: &Conf, id: ActionId, diag: &mut Diagnostics) -> Action {
    let (label, icon, key, command, confirm) = defaults(id);
    let section = format!("action.{}", id.name());
    let s = section.as_str();
    Action {
        id,
        label: text(conf, s, "label").unwrap_or_else(|| label.into()),
        icon: match conf.get(s, "icon").map(str::trim) {
            Some(name) => (!name.is_empty()).then(|| name.to_string()),
            None => Some(icon.to_string()),
        },
        key: conf.parse_with(s, "key", diag, parse_key).unwrap_or(key),
        command: text(conf, s, "command").unwrap_or_else(|| command.into()),
        confirm: conf.parse_with(s, "confirm", diag, value::boolean).unwrap_or(confirm),
    }
}

/// Texto não vazio de uma chave.
fn text(conf: &Conf, section: &str, key: &str) -> Option<String> {
    conf.get(section, key).map(str::trim).filter(|v| !v.is_empty()).map(String::from)
}

/// Tempo padrão de `hold-ms`, em milissegundos.
const HOLD_MS_PADRAO: u64 = 1000;

/// Tempo de segurar um botão, em milissegundos: de 0 (desliga) a 10000.
fn parse_hold(v: &str) -> Result<u64, String> {
    let ms = value::integer(v)?;
    if (0..=10_000).contains(&ms) {
        Ok(ms as u64)
    } else {
        Err("use um tempo de 0 a 10000 ms".into())
    }
}

/// Lista de ações: precisa ter as quatro, cada uma uma vez. Fora disso, vale a ordem padrão.
fn parse_order(v: &str) -> Result<Vec<ActionId>, String> {
    let mut out = Vec::new();
    for name in value::list(v) {
        let id = ActionId::parse(&name).ok_or_else(|| format!("ação desconhecida: {name}"))?;
        if out.contains(&id) {
            return Err(format!("ação repetida: {name}"));
        }
        out.push(id);
    }
    if out.len() != ActionId::ALL.len() {
        return Err("use as quatro ações: logout, suspend, reboot, poweroff".into());
    }
    Ok(out)
}

/// Tecla de atalho: uma letra, sem diferenciar maiúsculas. Vazio = sem atalho.
fn parse_key(v: &str) -> Result<Option<char>, String> {
    let v = v.trim();
    if v.is_empty() {
        return Ok(None);
    }
    let mut chars = v.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_alphabetic() => Ok(c.to_lowercase().next()),
        _ => Err("use uma única letra".into()),
    }
}

fn check_duplicate_keys(actions: &[Action], diag: &mut Diagnostics) {
    for (i, a) in actions.iter().enumerate() {
        let Some(key) = a.key else { continue };
        if let Some(other) = actions[..i].iter().find(|b| b.key == Some(key)) {
            diag.warn(format!(
                "[action.{}] key = {key}: a tecla já é de {}; o atalho não vai para este botão",
                a.id.name(),
                other.id.name()
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(conf_text: &str, args: &[&str]) -> (Config, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        conf.merge(Conf::parse(conf_text, "user", &mut d));
        let cfg = parse(args.iter().map(|s| s.to_string()).collect(), &conf, &mut d).unwrap();
        (cfg, d)
    }

    #[test]
    fn padrao_do_conf_embutido() {
        let (c, d) = run("", &[]);
        assert!(d.is_empty(), "{:?}", d.messages());
        let ids: Vec<ActionId> = c.actions.iter().map(|a| a.id).collect();
        assert_eq!(ids, ActionId::ALL.to_vec());
        assert_eq!(c.selected, ActionId::Logout);
        assert_eq!(c.hold, Duration::from_millis(1000));
        assert_eq!(c.action(ActionId::Suspend).key, Some('s'));
        assert!(!c.action(ActionId::Suspend).confirm);
        assert!(c.action(ActionId::Poweroff).confirm);
        assert_eq!(c.action(ActionId::Poweroff).command, "systemctl poweroff");
        assert!(!c.dry_run);
        assert_eq!(c.output, None);
    }

    #[test]
    fn ordem_selecao_e_linha_de_comando() {
        let (c, d) = run("[general]\norder = poweroff, reboot, suspend, logout\nselected = suspend\n", &["--dry-run", "--output", "DP-2"]);
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(c.actions[0].id, ActionId::Poweroff);
        assert_eq!(c.selected, ActionId::Suspend);
        assert!(c.dry_run);
        assert_eq!(c.output.as_deref(), Some("DP-2"));
    }

    #[test]
    fn ordem_invalida_volta_ao_padrao_com_aviso() {
        let (c, d) = run("[general]\norder = logout, suspend\n", &[]);
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
        assert_eq!(c.actions[0].id, ActionId::Logout);
        assert_eq!(c.actions.len(), 4);
    }

    #[test]
    fn acao_com_valores_proprios() {
        let (c, d) = run(
            "[action.logout]\nlabel = Encerrar\nicon =\nkey = X\ncommand = loginctl terminate-user \"$USER\"\nconfirm = false\n",
            &[],
        );
        assert!(d.is_empty(), "{:?}", d.messages());
        let a = c.action(ActionId::Logout);
        assert_eq!(a.label, "Encerrar");
        assert_eq!(a.icon, None);
        assert_eq!(a.key, Some('x'));
        assert_eq!(a.command, "loginctl terminate-user \"$USER\"");
        assert!(!a.confirm);
    }

    #[test]
    fn valores_invalidos_avisam_e_usam_o_padrao() {
        let (c, d) = run("[general]\nselected = hibernar\n[action.reboot]\nkey = ab\nconfirm = talvez\n", &[]);
        assert_eq!(d.messages().len(), 3, "{:?}", d.messages());
        assert_eq!(c.selected, ActionId::Logout);
        assert_eq!(c.action(ActionId::Reboot).key, Some('r'));
        assert!(c.action(ActionId::Reboot).confirm);
    }

    #[test]
    fn tecla_repetida_avisa() {
        let (_, d) = run("[action.suspend]\nkey = d\n", &[]);
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
    }

    #[test]
    fn opcoes_desconhecidas_e_sem_valor() {
        let mut d = Diagnostics::new("t");
        let conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        assert!(parse(vec!["--xyz".into()], &conf, &mut d).is_err());
        assert!(parse(vec!["--output".into()], &conf, &mut d).is_err());
    }

    #[test]
    fn tempo_de_segurar() {
        let (c, d) = run("[general]\nhold-ms = 1500\n", &[]);
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(c.hold, Duration::from_millis(1500));
        let (c, _) = run("[general]\nhold-ms = 0\n", &[]);
        assert!(c.hold.is_zero());
        let (c, d) = run("[general]\nhold-ms = 10001\n", &[]);
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
        assert_eq!(c.hold, Duration::from_millis(1000));
        let (_, d) = run("[general]\nhold-ms = rapido\n", &[]);
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
    }

    #[test]
    fn com_tempo_segurar_substitui_a_confirmacao() {
        let (c, _) = run("", &[]);
        let slots = c.slots();
        assert!(slots.iter().all(|s| !s.confirm), "{slots:?}");
        let (c, _) = run("[general]\nhold-ms = 0\n", &[]);
        let slots = c.slots();
        assert!(slots.iter().any(|s| s.confirm), "sem tempo, a confirmação continua valendo");
    }

    #[test]
    fn tecla_so_aceita_uma_letra() {
        assert_eq!(parse_key("").unwrap(), None);
        assert_eq!(parse_key("S").unwrap(), Some('s'));
        assert!(parse_key("1").is_err());
        assert!(parse_key("sd").is_err());
    }
}
