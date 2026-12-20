# rime-bar

Barra modular do rime-shell para o niri: uma barra (layer-shell) em cada monitor, com os
módulos escolhidos e ordenados no `.conf`. Veja `rime-bar --help` e o `.conf` padrão em
[`rime-bar.conf`](rime-bar.conf) (`rime-bar --print-default`).

## Configuração

- `[bar]`: posição (em cima ou embaixo), camada, altura, margem (barra flutuante),
  monitores, cores, borda, cantos, fonte.
- `[layout]`: `left`, `center` e `right`, cada um com uma lista de módulos. O centro fica
  centralizado de verdade, mesmo com laterais de tamanhos diferentes.
- `[module.NOME]`: uma instância de módulo. `type` diz qual é o módulo (se omitido, é o
  próprio NOME), então dá para ter várias instâncias do mesmo tipo com opções diferentes.
  Todo módulo aceita `foreground`, `background`, `padding`, `radius` e `font-size`.
  Chaves que o tipo não aceita geram aviso (`rime-bar --check-config`).

## Módulos

| Tipo | O que mostra | Interação |
|---|---|---|
| `workspaces` | Workspaces do niri (do monitor da barra ou de todos), com cores para foco, visível, vazio e urgente | clique foca; rolar troca para o vizinho |
| `clock` | Data e hora no formato do strftime, com nomes no idioma do sistema (`locale`) | clique alterna para `format-alt` |
| `notifications` | Sino com o número de notificações na central do rime-notify; destaca com notificações (`unread-foreground`) e com a central aberta (`open-background`); sino cortado com o "não perturbe" (`dnd-foreground`) | clique abre/fecha a central; clique direito limpa; clique do meio liga/desliga o "não perturbe" |

O relógio acorda só na virada do minuto (ou do segundo, se o formato tiver segundos).

O `notifications` fala com o rime-notify pelo D-Bus da sessão (interface
`org.rimeshell.Notifications`): lê o estado ao iniciar e acompanha o sinal `Changed`, sem
consultar de tempos em tempos. Sem o rime-notify, o sino fica com `offline-foreground` e
volta sozinho quando ele inicia.

## Como criar um módulo

1. `src/modules/NOME.rs` com o estado, `Message`, `KEYS` (chaves próprias do `.conf`),
   `from_conf`, `update`, `view` e, se precisar, `subscription`. O módulo só desenha o próprio
   conteúdo: fundo, espaçamento e fonte comuns são aplicados pela barra.
2. Em `src/modules/mod.rs`: uma variante em `Module` e `ModuleMessage`, uma linha em `TYPES`
   e um braço em cada `match`.
3. Uma seção `[module.NOME]` com as opções padrão em `rime-bar.conf`.

O estado do niri (workspaces) chega a todos os módulos pelo `Context`. O cliente do IPC
(`src/niri.rs`) lê só os campos que usa, então continua funcionando quando o niri ganha
eventos novos.

## Uso

Com a sessão, pela unidade do systemd `rime-bar.service` (veja [Iniciar com a sessão](../../README.md#iniciar-com-a-sessão)).

Renderiza com wgpu (GPU), que permite transparência (cantos arredondados, barra flutuante).
