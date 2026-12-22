//! Opções de linha de comando comuns a todos os programas.

use std::path::PathBuf;

/// Texto de ajuda das opções comuns, para incluir no `--help` de cada programa.
pub const COMMON_HELP: &str = "\
OPÇÕES COMUNS:
    -c, --config ARQUIVO  Usa outro arquivo de configuração no lugar de
                          ~/.config/<programa>/<programa>.conf.
        --check-config    Lê a configuração e as cores, mostra os avisos e sai
                          (código 0 se não houver avisos).
        --print-default   Mostra o .conf padrão do programa e sai.
    -h, --help            Mostra esta ajuda.
    -V, --version         Mostra a versão.

Cores: tema em ~/.config/rime-shell/themes/ (selecionado em ~/.local/state/rime-shell/theme)
e ajustes em ~/.config/rime-shell/colors.conf (compartilhados por todos os programas).
Perfis: aparência em ~/.config/rime-shell/profiles/ (selecionado em
~/.local/state/rime-shell/profile), por cima do .conf do usuário. Sem cores, só aparência.
";

#[derive(Debug, Default, Clone)]
pub struct Common {
    pub config: Option<PathBuf>,
    pub check_config: bool,
}

pub enum Action {
    /// Seguir executando; `rest` são os argumentos específicos do programa.
    Run(Common, Vec<String>),
    /// Imprimir o texto e sair com sucesso (`--help`, `--version`, `--print-default`).
    Exit(String),
}

/// Separa as opções comuns das específicas. `help` é o texto completo de ajuda do programa.
pub fn parse(
    program: &str,
    version: &str,
    help: &str,
    default_conf: &str,
    args: impl IntoIterator<Item = String>,
) -> Result<Action, String> {
    let mut common = Common::default();
    let mut rest = Vec::new();
    let mut args = args.into_iter().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-c" | "--config" => {
                common.config = Some(PathBuf::from(args.next().ok_or("--config precisa de um caminho")?));
            }
            "--check-config" => common.check_config = true,
            "--print-default" => return Ok(Action::Exit(default_conf.to_string())),
            "-h" | "--help" => return Ok(Action::Exit(help.to_string())),
            "-V" | "--version" => return Ok(Action::Exit(format!("{program} {version}\n"))),
            _ => rest.push(arg),
        }
    }
    Ok(Action::Run(common, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        std::iter::once("prog").chain(list.iter().copied()).map(String::from).collect()
    }

    #[test]
    fn splits_common_and_rest() {
        let Ok(Action::Run(c, rest)) = parse("p", "1", "", "", args(&["-c", "/tmp/x.conf", "--dmenu", "--check-config"]))
        else {
            panic!()
        };
        assert_eq!(c.config, Some(PathBuf::from("/tmp/x.conf")));
        assert!(c.check_config);
        assert_eq!(rest, vec!["--dmenu"]);
    }

    #[test]
    fn exits() {
        assert!(matches!(parse("p", "1", "ajuda", "", args(&["--help"])), Ok(Action::Exit(t)) if t == "ajuda"));
        assert!(parse("p", "1", "", "", args(&["-c"])).is_err());
    }
}
