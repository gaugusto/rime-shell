//! Opções do rime-launcher: `[general]` do `.conf`, sobrescrito pela linha de comando.

use std::path::Path;

use rime_core::{value, Conf, Diagnostics};

pub fn help() -> String {
    format!(
        "\
rime-launcher: launcher de aplicativos do rime-shell, com modo dmenu

USO:
    rime-launcher [OPÇÕES]
    comando | rime-launcher --dmenu [OPÇÕES]

MODOS:
    (padrão)              Lista os aplicativos dos arquivos .desktop e abre o escolhido.
    -d, --dmenu           Lê opções da entrada padrão e escreve a escolhida na saída.
                          Também é ativado se o executável se chamar `dmenu`.

OPÇÕES:
    -p, --prompt TEXTO    Texto exibido no campo de busca.
    -l, --lines N         Linhas visíveis (padrão em [general] lines / dmenu-lines).
    -i                    Busca sempre sem diferenciar maiúsculas (padrão: smart case).
        --index           (dmenu) Escreve o índice (a partir de 0) da linha escolhida em vez
                          do texto. Não aceita texto livre.
        --only-match      (dmenu) Não aceita texto livre: Enter sem resultado não faz nada.
        --keep-open       Não fecha com um clique fora do painel.
        --no-dim          Não escurece a tela atrás do launcher.
        --no-icons        Não carrega ícones.

TECLAS:
    ↑/↓, Ctrl+P/N, Ctrl+K/J, Tab/Shift+Tab   Muda a seleção
    PgUp/PgDn, Ctrl+Home/End                 Pula uma página / vai ao início ou fim
    Enter                                    Abre o app / devolve a linha selecionada
    Shift+Enter                              (dmenu) Devolve o texto digitado
    Esc                                      Cancela (no dmenu, sai com código 1)

CONFIGURAÇÃO:
    ~/.config/rime-launcher/rime-launcher.conf  (veja --print-default)

{}",
        rime_core::cli::COMMON_HELP
    )
}

#[derive(Debug, Clone)]
pub struct Config {
    pub dmenu: bool,
    pub prompt: Option<String>,
    pub lines: usize,
    pub ignore_case: bool,
    pub print_index: bool,
    pub only_match: bool,
    pub keep_open: bool,
    /// Escurecer a tela (`--no-dim` desliga).
    pub dim: bool,
    pub icons: bool,
}

/// `argv0` decide o modo dmenu pelo nome do executável; `args` são as opções específicas
/// (as comuns já foram tratadas pelo rime-core).
pub fn parse(argv0: &str, args: Vec<String>, conf: &Conf, diag: &mut Diagnostics) -> Result<Config, String> {
    let invoked_as_dmenu = Path::new(argv0).file_name().is_some_and(|name| name == "dmenu");

    let lines_conf = |key: &str, fallback: usize, diag: &mut Diagnostics| {
        conf.parse_with("general", key, diag, |v| {
            value::integer(v).and_then(|n| if (1..=50).contains(&n) { Ok(n as usize) } else { Err("use de 1 a 50".into()) })
        })
        .unwrap_or(fallback)
    };
    let app_lines = lines_conf("lines", 8, diag);
    let dmenu_lines = lines_conf("dmenu-lines", 12, diag);
    let close_on_unfocus = conf.parse_with("general", "close-on-unfocus", diag, value::boolean).unwrap_or(true);
    let icons_conf = conf.parse_with("general", "icons", diag, value::boolean).unwrap_or(true);

    let mut dmenu = invoked_as_dmenu;
    let mut prompt = None;
    let mut lines = None;
    let mut ignore_case = false;
    let mut print_index = false;
    let mut only_match = false;
    let mut keep_open = !close_on_unfocus;
    let mut icons = icons_conf;
    let mut dim = true;

    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-d" | "--dmenu" => dmenu = true,
            "-p" | "--prompt" => prompt = Some(args.next().ok_or("--prompt precisa de um valor")?),
            "-l" | "--lines" => {
                let value = args.next().ok_or("--lines precisa de um valor")?;
                let n: usize = value.parse().map_err(|_| format!("valor inválido para --lines: {value}"))?;
                lines = Some(n.clamp(1, 50));
            }
            "-i" => ignore_case = true,
            "--index" => print_index = true,
            "--only-match" => only_match = true,
            "--keep-open" => keep_open = true,
            "--no-icons" => icons = false,
            "--no-dim" => dim = false,
            // Opções do dmenu clássico que não fazem sentido aqui: aceitas e ignoradas,
            // para scripts existentes continuarem funcionando.
            "-b" | "-f" | "-v" => {}
            "-m" | "-fn" | "-nb" | "-nf" | "-sb" | "-sf" | "-w" => {
                args.next();
            }
            other => return Err(format!("opção desconhecida: {other}")),
        }
    }

    Ok(Config {
        dmenu,
        prompt,
        lines: lines.unwrap_or(if dmenu { dmenu_lines } else { app_lines }),
        ignore_case,
        print_index,
        only_match,
        keep_open,
        dim,
        icons: icons && !dmenu,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(conf_text: &str, args: &[&str]) -> Config {
        let mut d = Diagnostics::new("teste");
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        conf.merge(Conf::parse(conf_text, "user", &mut d));
        let cfg = parse("rime-launcher", args.iter().map(|s| s.to_string()).collect(), &conf, &mut d).unwrap();
        assert!(d.is_empty(), "{:?}", d.messages());
        cfg
    }

    #[test]
    fn defaults_from_conf() {
        let c = run("", &[]);
        assert!(!c.dmenu);
        assert_eq!(c.lines, 8);
        assert!(c.icons);
        assert!(!c.keep_open);
    }

    #[test]
    fn conf_then_cli() {
        let c = run("[general]\ndmenu-lines = 5\nclose-on-unfocus = false\n", &["--dmenu"]);
        assert_eq!(c.lines, 5);
        assert!(c.keep_open);
        assert!(!c.icons);
        let c = run("[general]\ndmenu-lines = 5\n", &["--dmenu", "-l", "3", "-p", "X", "-fn", "mono"]);
        assert_eq!(c.lines, 3);
        assert_eq!(c.prompt.as_deref(), Some("X"));
    }

    #[test]
    fn argv0_dmenu_and_errors() {
        let mut d = Diagnostics::new("t");
        let conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        assert!(parse("/usr/bin/dmenu", vec![], &conf, &mut d).unwrap().dmenu);
        assert!(parse("x", vec!["--xyz".into()], &conf, &mut d).is_err());
    }
}
