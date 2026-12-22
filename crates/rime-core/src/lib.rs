//! Base compartilhada do rime-shell.
//!
//! Convenções que todos os programas seguem:
//! - Cada programa `rime-x` lê `~/.config/rime-x/rime-x.conf` (`$XDG_CONFIG_HOME` respeitado).
//! - As cores vêm de um tema (`~/.config/rime-shell/themes/NOME.conf`) ajustado por um
//!   arquivo do usuário (`~/.config/rime-shell/colors.conf`). Os `.conf` dos programas só
//!   referenciam cores pelo nome (`background = surface`). Veja [`theme`] e [`colors`].
//! - Os valores padrão ficam embutidos no binário; o arquivo do usuário só precisa ter
//!   o que muda. Na primeira execução, o arquivo padrão é criado como ponto de partida.
//! - Por cima do `.conf` do usuário vale o perfil selecionado (`~/.config/rime-shell/profiles/`),
//!   só com chaves de aparência. Veja [`profile`].
//!
//! Módulos opcionais (cada um atrás de uma feature, para o programa só puxar o que usa):
//! `blur`, `watch`, `niri`, `instance` e os ligados à feature `iced` (`iced_ext`, `fontconfig`).

#[cfg(feature = "blur")]
pub mod blur;
pub mod cli;
pub mod colors;
pub mod conf;
#[cfg(feature = "iced")]
pub mod fontconfig;
pub mod icons;
#[cfg(feature = "iced")]
pub mod iced_ext;
mod named;
#[cfg(feature = "instance")]
pub mod instance;
#[cfg(feature = "niri")]
pub mod niri;
pub mod paths;
pub mod profile;
pub mod reader;
pub mod theme;
pub mod value;
#[cfg(feature = "watch")]
pub mod watch;
pub mod wallpaper;

pub use colors::{Color, Palette};
pub use conf::{Conf, Diagnostics};

/// Nome do conjunto; também é o diretório das configurações compartilhadas.
pub const SHELL_NAME: &str = "rime-shell";

/// Configuração de um programa já carregada: o `.conf` (padrão + usuário) e a paleta.
pub struct Loaded {
    pub conf: Conf,
    pub palette: Palette,
    pub diagnostics: Diagnostics,
}

/// Carrega `~/.config/<program>/<program>.conf` sobre `default_conf`, o perfil selecionado e a
/// paleta compartilhada. `custom` substitui o caminho do arquivo do programa (opção `--config`).
/// Grava os arquivos padrão que faltam (primeira execução).
pub fn load(program: &str, default_conf: &str, custom: Option<&std::path::Path>) -> Loaded {
    load_with(program, default_conf, custom, true)
}

/// Como [`load`], para recarregar com o programa já em execução: não grava nenhum arquivo (nem
/// os temas, nem o `colors.conf`, nem o `.conf` do usuário ou os perfis embutidos). Use o
/// `custom` que [`Startup::flag_conf`] devolve, para manter o `--config` da primeira carga.
pub fn reload(program: &str, default_conf: &str, custom: Option<&std::path::Path>) -> Loaded {
    load_with(program, default_conf, custom, false)
}

fn load_with(program: &str, default_conf: &str, custom: Option<&std::path::Path>, create: bool) -> Loaded {
    let mut diagnostics = Diagnostics::new(program);
    let palette = colors::Palette::load_with(&mut diagnostics, create);
    let path = conf_path(program, custom);
    let mut conf = Conf::load_layered(default_conf, path.as_deref(), create && custom.is_none(), &mut diagnostics);
    profile::apply(program, default_conf, &mut conf, create, &mut diagnostics);
    Loaded { conf, palette, diagnostics }
}

/// Caminho efetivo do `.conf` de um programa: o de `--config`, ou `~/.config/<program>/<program>.conf`.
pub fn conf_path(program: &str, custom: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    match custom {
        Some(p) => Some(p.to_path_buf()),
        None => paths::program_conf(program),
    }
}

/// Resultado da inicialização comum (ver [`bootstrap`]).
pub struct Startup {
    pub program: &'static str,
    pub conf: Conf,
    pub palette: Palette,
    /// Avisos acumulados. O programa acrescenta os seus (valores inválidos) antes de
    /// chamar [`Startup::finish`].
    pub diagnostics: Diagnostics,
    /// Argumentos específicos do programa (as opções comuns já foram removidas).
    pub args: Vec<String>,
    pub check_config: bool,
    /// Caminho efetivo do `.conf` do programa (o de `--config`, se veio dele; senão o de
    /// `~/.config/<programa>/<programa>.conf`). Para observar mudanças e recarregar.
    pub conf_path: Option<std::path::PathBuf>,
    /// `true` se o caminho veio da opção `--config`.
    pub conf_from_flag: bool,
}

impl Startup {
    /// O `--config` dado na linha de comando (`None` se o padrão do programa foi usado). É o
    /// argumento `custom` para [`reload`], para a recarga usar o mesmo arquivo.
    pub fn flag_conf(&self) -> Option<&std::path::Path> {
        if self.conf_from_flag { self.conf_path.as_deref() } else { None }
    }
}

impl Startup {
    /// Imprime os avisos. Com `--check-config`, devolve o código de saída (0 sem avisos)
    /// e o programa deve terminar; senão devolve `None` e o programa segue.
    pub fn finish(&mut self) -> Option<std::process::ExitCode> {
        let clean = self.diagnostics.is_empty();
        self.diagnostics.flush();
        if !self.check_config {
            return None;
        }
        if clean {
            println!("{}: configuração e cores sem avisos", self.program);
            Some(std::process::ExitCode::SUCCESS)
        } else {
            Some(std::process::ExitCode::FAILURE)
        }
    }
}

/// Fluxo comum de inicialização: opções comuns e carga do `.conf` e das cores.
///
/// `Err` traz o código de saída quando o programa deve terminar já (`--help`,
/// `--version`, `--print-default`, erro nas opções).
pub fn bootstrap(
    program: &'static str,
    version: &str,
    help: &str,
    default_conf: &str,
) -> Result<Startup, std::process::ExitCode> {
    use std::process::ExitCode;

    let (common, args) = match cli::parse(program, version, help, default_conf, std::env::args()) {
        Ok(cli::Action::Run(common, rest)) => (common, rest),
        Ok(cli::Action::Exit(text)) => {
            print!("{text}");
            return Err(ExitCode::SUCCESS);
        }
        Err(e) => {
            eprintln!("{program}: {e} (veja --help)");
            return Err(ExitCode::from(2));
        }
    };
    let conf_path = conf_path(program, common.config.as_deref());
    let conf_from_flag = common.config.is_some();
    let Loaded { conf, palette, diagnostics } = load(program, default_conf, common.config.as_deref());
    Ok(Startup {
        program,
        conf,
        palette,
        diagnostics,
        args,
        check_config: common.check_config,
        conf_path,
        conf_from_flag,
    })
}
