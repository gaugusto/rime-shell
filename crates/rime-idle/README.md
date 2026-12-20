# rime-idle

Daemon de inatividade do rime-shell, sem interface gráfica. Executa comandos:

- depois de um tempo sem uso, em etapas `[timeout.NOME]`, com um comando de volta
  (`resume`) opcional. Usa o protocolo `ext-idle-notify-v1`;
- antes de suspender (`[before-sleep]`) e depois de voltar (`[after-sleep]`), pelo
  logind;
- quando algo pede para bloquear a sessão (`[lock-session]`, ex.: `loginctl lock-session`).

Os comandos rodam com `sh -c`. Falhas (comando inexistente, código de saída diferente de
zero) aparecem na saída de erro.

## Uso

```sh
rime-idle                 # roda em primeiro plano (a unidade do systemd usa assim)
rime-idle --verbose       # mostra cada etapa e cada comando executado
rime-idle --check-config  # confere a configuração
```

Com a sessão, pela unidade do systemd `rime-idle.service` (veja [Iniciar com a sessão](../../README.md#iniciar-com-a-sessão)).

O PATH da sessão (do niri e do systemd do usuário) costuma não ter `~/.cargo/bin`, e os
comandos do rime-idle o herdam: nos `.conf`, chame os programas instalados com `cargo install` pelo caminho completo
(`command = "~/.cargo/bin/rime-lock --daemonize"`; o `sh -c` expande o `~`).

Rode um único gerenciador de inatividade: desative o do DMS, swayidle, hypridle etc.,
senão as etapas e o bloqueio acontecem em dobro.

## Etapas

```conf
[timeout.lock]
after = 5m
command = "rime-lock --daemonize"

[timeout.screen-off]
after = 10m
command = "niri msg action power-off-monitors"
resume = "niri msg action power-on-monitors"
```

- **As etapas do seu arquivo substituem as padrão.** Se o seu `rime-idle.conf` tiver
  qualquer `[timeout.NOME]`, só elas valem. Numa etapa sua, as chaves que faltarem vêm do
  modelo `[timeout.*]` (`after = 5m`, comandos vazios), nunca da etapa padrão de mesmo
  nome. Para tirar uma etapa, apague a seção.
- As outras seções (`[general]`, `[before-sleep]`…) continuam em camadas: basta escrever
  o que muda.
- `respect-inhibitors = true` (padrão): vídeos e apps que pedem para a tela não apagar
  adiam as etapas. Com `false`, só a entrada do usuário conta (precisa da versão 2 do
  protocolo; se o compositor não a tiver, aparece um aviso).
- A etapa padrão `dim` usa o `brightnessctl`, que só controla telas internas (notebook).
  Em monitores externos, apague essa seção.

## Suspensão

O rime-idle segura um inibidor `delay` do logind (aparece em `systemd-inhibit --list`).
Ao receber o aviso de que o sistema vai suspender, executa `[before-sleep]`, espera o
comando terminar e só então libera a suspensão. O logind espera no máximo
`InhibitDelayMaxSec`, em geral 5 s, e o rime-idle solta o inibidor um pouco antes disso.
Por isso o padrão é `rime-lock --daemonize`, que volta assim que a tela está bloqueada.

Sem logind (ou sem acesso ao D-Bus do sistema), essas seções ficam desativadas, com um
aviso, e as etapas continuam funcionando.
