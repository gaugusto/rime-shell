//! Comandos disparados por clique (`right-click`, `left-click`): rodam por `sh -c`, desanexados.
//!
//! Quando a barra roda como `rime-bar.service` do systemd do usuário, cada comando vai para
//! um escopo próprio (`systemd-run --user --scope`). Assim, `systemctl --user restart rime-bar`
//! não mata o que a barra abriu (por exemplo, o pavucontrol).

use std::fs;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Monta o programa e os argumentos para rodar `command`. Com `escopo`, o `sh` roda num escopo
/// do systemd. `--expand-environment=no` impede o systemd-run de expandir `$VAR` e `${VAR}`
/// (sem isso `$$` viraria `$`): o `sh` recebe o comando literal.
pub fn argumentos(command: &str, escopo: bool) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if escopo {
        v.extend(
            ["systemd-run", "--user", "--scope", "--quiet", "--collect", "--expand-environment=no", "--"]
                .map(String::from),
        );
    }
    v.extend(["sh", "-c", command].map(String::from));
    v
}

/// Diz se o processo está num serviço do systemd: alguma linha de `/proc/self/cgroup` tem
/// como última parte do caminho um nome que termina em `.service`. Função pura, para teste.
pub fn no_servico(cgroup: &str) -> bool {
    cgroup.lines().any(|linha| {
        let caminho = linha.splitn(3, ':').nth(2).unwrap_or("");
        caminho.rsplit('/').next().is_some_and(|ultima| ultima.ends_with(".service"))
    })
}

/// Decide uma vez só (na primeira chamada) se os comandos vão para um escopo do systemd.
static ESCOPO: OnceLock<bool> = OnceLock::new();

fn usar_escopo() -> bool {
    *ESCOPO.get_or_init(|| {
        let cgroup = fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
        no_servico(&cgroup) && no_path("systemd-run")
    })
}

/// Confere se `programa` existe em alguma pasta do PATH.
fn no_path(programa: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(programa).is_file()))
}

/// Roda `command` por `sh -c`, sem esperar por ele na barra e sem deixar processo zumbi.
/// `quem` identifica o módulo nas mensagens de erro (ex.: `áudio`).
///
/// Não há repetição em caso de erro: com `--scope`, o código de saída é o do comando (o
/// systemd-run faz exec dele), e tentar de novo rodaria o comando em dobro.
pub fn detached(command: &str, quem: &'static str) {
    let command = command.to_string();
    let spawned = std::thread::Builder::new().name("rime-bar-comando".into()).spawn(move || {
        let argv = argumentos(&command, usar_escopo());
        let child = Command::new(&argv[0])
            .args(&argv[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn();
        match child {
            Ok(mut child) => {
                let _ = child.wait();
            }
            Err(e) => eprintln!("{}: {quem}: não foi possível rodar {command}: {e}", crate::PROGRAM),
        }
    });
    if let Err(e) = spawned {
        eprintln!("{}: {quem}: não foi possível criar a thread: {e}", crate::PROGRAM);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fora_do_escopo_usa_sh_direto() {
        assert_eq!(argumentos("pavucontrol", false), ["sh", "-c", "pavucontrol"]);
        assert_eq!(argumentos("echo \"$HOME\"", false), ["sh", "-c", "echo \"$HOME\""]);
    }

    #[test]
    fn no_escopo_o_comando_chega_literal() {
        let v = argumentos("echo $$ ${HOME} %h; exit 3", true);
        assert_eq!(
            v,
            [
                "systemd-run",
                "--user",
                "--scope",
                "--quiet",
                "--collect",
                "--expand-environment=no",
                "--",
                "sh",
                "-c",
                "echo $$ ${HOME} %h; exit 3",
            ]
        );
    }

    #[test]
    fn detecta_servico_pelo_cgroup() {
        // cgroup v2, unidade do systemd do usuário
        let servico = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/rime-bar.service\n";
        assert!(no_servico(servico));
        // cgroup v1 (hierarquia systemd em uma linha)
        assert!(no_servico("1:name=systemd:/system.slice/rime-bar.service\n"));
        // escopo, sessão, raiz: não é serviço
        assert!(!no_servico("0::/user.slice/user-1000.slice/user@1000.service/app.slice/run-p1-i2.scope\n"));
        assert!(!no_servico("0::/user.slice/user-1000.slice/session-2.scope\n"));
        assert!(!no_servico("0::/\n"));
        // `.service` no meio do caminho não conta
        assert!(!no_servico("0::/system.slice/foo.service/bar\n"));
        assert!(!no_servico(""));
    }
}
