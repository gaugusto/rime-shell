# rime-bar

Barra modular do rime-shell para o niri: uma barra (layer-shell) em cada monitor, com os
módulos escolhidos e ordenados no `.conf`. Veja `rime-bar --help` e o `.conf` padrão em
[`rime-bar.conf`](rime-bar.conf) (`rime-bar --print-default`).

## Configuração

- `[bar]`: posição (em cima ou embaixo), camada, altura, margem (barra flutuante),
  monitores, cores, borda, cantos, fonte, o sublinhado do módulo selecionado
  (`selected-underline`, `selected-underline-width`) e o destaque ao passar o ponteiro
  (`hover-background`, `hover-radius`, `hover-padding`).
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
| `audio` | Ícone de alto-falante (com ondas conforme o nível; riscado no mudo, em 0 ou sem servidor) e o volume da saída padrão em porcentagem (`format`) | rolar muda o volume (`step`); clique esquerdo alterna o mudo; clique direito roda `right-click` (padrão `pavucontrol`) |
| `clock` | Data e hora no formato do strftime, com nomes no idioma do sistema (`locale`) | clique esquerdo roda `left-click` (padrão: `rime-calendar`); clique direito alterna para `format-alt` |
| `cpu` | Porcentagem de uso total da CPU no último intervalo (`format`, `{usage}`); ícone de chip; cores de alerta acima de `warning` e `critical` | clique esquerdo roda `left-click` (padrão vazio) |
| `memory` | Porcentagem da memória usada (`format`, `{usage}`), e `{used}` e `{total}` em GiB; mesmas cores e limites da CPU | clique esquerdo roda `left-click` (padrão vazio) |
| `notifications` | Sino com o número de notificações na central do rime-notify; destaca com notificações (`unread-foreground`); sino cortado com o "não perturbe" (`dnd-foreground`); sublinhado com a central aberta | clique abre/fecha a central; clique direito limpa; clique do meio liga/desliga o "não perturbe" |
| `theme` | Ícone de paleta de pintor (`icon-size`, `foreground`); o nome do tema atual aparece no menu, marcado com ✓; sublinhado com o menu aberto | clique abre o menu com os temas de `~/.config/rime-shell/themes/`; o escolhido vale ao vivo |

### Módulo selecionado

Um módulo fica *selecionado* enquanto o painel dele está aberto: o relógio com o
rime-calendar, o sino com a central do rime-notify e o tema com o menu de temas. O
`workspaces`, o `audio`, o `cpu` e o `memory` não têm painel, então nunca ficam selecionados. A barra desenha um
sublinhado (`selected-underline`, cor da paleta, padrão `accent`; vazio desliga) com a
espessura `selected-underline-width` (padrão 2 px), sobreposto à base do módulo. Ele não muda o
tamanho nem a posição de nada: a barra não se mexe quando o sublinhado aparece.

### Destaque ao passar o ponteiro

Ao passar o ponteiro sobre um módulo, a barra desenha atrás dele um fundo arredondado, igual ao
dos botões do `workspaces`: cor `hover-background` (cor da paleta, padrão `selection`; vazio
desliga), cantos `hover-radius` (padrão 6 px) e espaço em volta do conteúdo `hover-padding`
(padrão `2 8`, "vertical horizontal"). O destaque é por barra: o ponteiro numa barra não acende
o módulo da outra. O `workspaces` não recebe o destaque do módulo inteiro, porque já destaca cada
botão dele (`Module::hover_highlight`).

O padding fica sempre reservado (destacado ou não), então nada muda de lugar ao passar o
ponteiro. Como ele entra dos dois lados de cada módulo, o espaço entre módulos (`spacing`) é
descontado do padding horizontal: com `spacing = 16` e `hover-padding = 2 8`, o espaço entre os
conteúdos continua 16 px e os fundos ficam encostados. Se `spacing` for menor que o padding
horizontal, o espaço entre os conteúdos passa a ser o próprio padding dos dois lados.

O destaque não captura cliques: os botões e áreas de cada módulo (rolar o áudio, clicar no
relógio, etc.) continuam funcionando.

Como o calendário e a central são únicos na sessão, o sublinhado do relógio aparece em todas
as barras enquanto o calendário está aberto, e não só na do monitor clicado (o nome D-Bus não
diz em qual monitor ele abriu). O mesmo vale para o sino com a central aberta.

O relógio acompanha o nome `org.rimeshell.Calendar` no D-Bus da sessão (`NameOwnerChanged`,
sem polling): o rime-calendar só possui esse nome enquanto está aberto.

### Menu de temas

O módulo `theme` mostra o tema atual. Ao clicar, a barra abre um menu logo abaixo (ou acima,
na barra de baixo), do lado do módulo, com a lista de `rime_core::theme::list_themes()`; o tema
atual vem marcado com ✓. A lista é relida a cada abertura.

Ao lado do nome, cada tema mostra 6 quadradinhos com as cores principais dele, como prévia, na
ordem `background`, `accent`, `accent-alt`, `success`, `warning`, `error`. A prévia vem de
`rime_core::Palette::preview(nome)`: padrão embutido, depois o arquivo do tema (sem o
`colors.conf` do usuário, sem gravar nada e sem avisos). As cores são lidas ao abrir o menu, não
a cada desenho. Os quadradinhos têm borda `menu-border`, para aparecer sobre o painel; a largura
padrão do painel (`menu-width = 260`) comporta o nome mais longo e as seis prévias.

O menu é uma superfície layer-shell (camada overlay) de tela cheia e transparente, no monitor
da barra clicada, com o painel desenhado por cima. Clique fora do painel ou Esc fecha, e clicar
de novo no módulo também fecha (a camada cobre a barra). Não se usa popup xdg: a barra não
depende do tratamento de grab/`popup_done` do layershellev vendorizado. O painel fica encostado
no lado do módulo (esquerda, centro ou direita), não na posição exata dele dentro da parte.

Clicar num tema grava a escolha (`set_theme`) e fecha o menu. Erro na troca vai para o stderr.

#### Troca pelo atalho: `--next-theme`

`rime-bar --next-theme` troca para o próximo tema, na ordem alfabética da lista do menu, voltando
ao primeiro depois do último (se o tema atual não existir na lista, vai para o primeiro). Imprime o
nome escolhido e sai, sem abrir a barra nem ler o `.conf`. As barras em execução recarregam as
cores sozinhas.

Depois da troca, mostra uma notificação com o nome do tema (título `Tema`, ícone
`preferences-desktop-theme`, 2 s), pelo D-Bus da sessão. Apertos seguidos substituem a notificação
anterior (mesma tag `rime-shell-tema`), em vez de empilhar. Se o D-Bus ou o servidor de
notificações não responder em 2 s, a troca vale mesmo assim: o aviso vai para o stderr e o programa
sai com 0. Um atalho no niri:

```kdl
Mod+T hotkey-overlay-title="Próximo tema" { spawn "rime-bar" "--next-theme"; }
```

O PATH da sessão pode não ter `~/.cargo/bin`; se o atalho não achar o programa, use o caminho
completo (por exemplo `spawn "/home/USUARIO/.cargo/bin/rime-bar" "--next-theme";`).

### Cores ao vivo

A barra assina `rime_core::watch::palette_changes` (inotify, sem polling). Quando o tema
selecionado, a pasta `themes/` ou o `colors.conf` mudam, ela refaz a paleta e a configuração a
partir do `.conf` já lido, sem reiniciar. Os módulos mantêm o estado vivo: a conexão e o
status do rime-notify não se perdem. Avisos novos saem no stderr; os já mostrados não se repetem.

Mudanças no `.conf` da barra (posição, altura, módulos) continuam valendo só depois de reiniciar.

O relógio acorda só na virada do minuto (ou do segundo, se o formato tiver segundos).

O `notifications` fala com o rime-notify pelo D-Bus da sessão (interface
`org.rimeshell.Notifications`): lê o estado ao iniciar e acompanha o sinal `Changed`, sem
consultar de tempos em tempos. Sem o rime-notify, o sino fica com `offline-foreground` e
volta sozinho quando ele inicia.

### Relógio

O módulo `clock` mostra a data e a hora. O clique esquerdo roda `left-click`, por padrão
`rime-calendar --output {output}`, que abre o calendário no monitor da barra clicada (o
`{output}` vira o nome desse monitor, ex.: `DP-1`). O comando roda por `sh -c`, em segundo
plano, como o `right-click` do áudio; vazio desliga a ação. O clique direito alterna para
`format-alt`, se houver. O `rime-calendar` precisa estar instalado (`cargo install --path
crates/rime-calendar`) e no PATH da sessão, ou `left-click` deve usar o caminho completo.

### Áudio

O módulo `audio` mostra o volume da saída padrão (o sink padrão do servidor). Fala com o
PulseAudio ou com o pipewire-pulse pela libpulse (crate `libpulse-binding`), sem polling:
uma thread dona da conexão assina os eventos de sink e de servidor, então a troca de saída
padrão e o volume ou mudo mudados por outro programa aparecem na hora.

- O volume exibido é a média dos canais. Ao rolar, cada canal é escalado pelo mesmo fator
  (o balanço esquerda/direita se mantém), e o volume não passa de `max-volume` (padrão 100,
  até 150). Rolagem fina de touchpad é acumulada até dar um passo.
- Ações (volume, mudo) passam pela mesma conexão, não abrem uma nova.
- Sem servidor de áudio, ou se ele reiniciar, a thread tenta de novo a cada 3 s; o módulo
  mostra o ícone riscado com `offline-foreground`. No stderr, só a mudança de estado aparece
  (`rime-bar: áudio: …`).
- `right-click` roda o comando por `sh -c`, em segundo plano; vazio desliga a ação.

Para compilar é preciso a biblioteca `libpulse` com o link `libpulse.so` (no Arch, o pacote
`libpulse`; pacotes de desenvolvimento em outras distribuições). Não é preciso `pkg-config`.

Teste de leitura contra o servidor real (não altera o volume): `cargo test -p rime-bar --
--ignored conecta_ao_servidor_real --nocapture`.

### CPU e memória

Os módulos `cpu` e `memory` leem `/proc/stat` e `/proc/meminfo` a cada `interval` (padrão 2 s
para a CPU, 5 s para a memória; mínimo 500 ms). Não há evento do sistema para essa mudança, então
é a única leitura por intervalo da barra. A assinatura é uma por instância de módulo, não por
barra: com dois monitores, a leitura é única e as duas barras só desenham o resultado. A leitura
roda na assinatura, fora da thread de interface.

- CPU: porcentagem de uso total entre duas leituras, pela linha `cpu` (ocioso = `idle` +
  `iowait`; os campos `guest` e `guest_nice` ficam de fora, pois já estão em `user` e `nice`).
  A primeira porcentagem sai numa segunda leitura rápida (250 ms), sem mostrar `--`. Contador
  parado dá 0%.
- Memória: (`MemTotal` − `MemAvailable`) / `MemTotal`. Os marcadores `{used}` e `{total}` dão os
  valores em GiB com uma casa decimal (ex.: `7.3`).
- `format`: marcadores `{usage}` (ambos), `{used}` e `{total}` (só memória). Vazio = só o ícone.
  Marcador desconhecido gera aviso e o padrão continua. Sem leitura ainda, aparece `--`.
- `warning` (padrão 70) e `critical` (padrão 90), em porcentagem: o próprio limite já conta.
  A cor vem de `warning-foreground` (padrão `warning`) e `critical-foreground` (padrão `error`);
  a normal é `foreground`.
- `left-click` roda por `sh -c`, em segundo plano. Sem padrão. Para um monitor no terminal:
  `alacritty -e btop` (o btop precisa de terminal).

### Comandos de clique

Os comandos `right-click` e `left-click` de áudio, relógio, CPU e memória rodam
por `sh -c`, em segundo plano, sem esperar pela barra e sem deixar processo zumbi. Quando a
barra roda como `rime-bar.service` do systemd do usuário, cada comando vai para um escopo
próprio (`systemd-run --user --scope --expand-environment=no`), em vez de ficar no cgroup do
serviço. Assim `systemctl --user restart rime-bar` não fecha o que a barra abriu (um
pavucontrol, por exemplo). A decisão é tomada uma vez, na primeira vez, e vale por
`/proc/self/cgroup` (é serviço se o caminho termina em `.service`) e pela presença de
`systemd-run` no PATH; fora disso, o `sh -c` direto, como antes.

Com o escopo, o comando chega ao `sh` sem expansão do systemd: `$$`, `${HOME}` e `%h` são
interpretados pelo `sh` (ou ficam como estão), não pelo systemd-run. O código de saída é o do
comando, e um erro não é repetido, porque rodaria o comando em dobro.

## Como criar um módulo

1. `src/modules/NOME.rs` com o estado, `Message`, `KEYS` (chaves próprias do `.conf`),
   `from_conf`, `update`, `view` e, se precisar, `subscription`. O módulo só desenha o próprio
   conteúdo: fundo, espaçamento e fonte comuns são aplicados pela barra.
2. Em `src/modules/mod.rs`: uma variante em `Module` e `ModuleMessage`, uma linha em `TYPES`
   e um braço em cada `match`.
3. Uma seção `[module.NOME]` com as opções padrão em `rime-bar.conf`.
4. Um método `selected(&self) -> bool` no módulo, com um braço em `Module::selected`. O padrão
   é `false`: só fica `true` quando o módulo tem um painel próprio aberto (a barra desenha o
   sublinhado sob ele).
5. Um braço em `Module::hover_highlight` se o módulo não deve ganhar o destaque ao passar o
   ponteiro (o padrão é `true`; o `workspaces` responde `false`).

O estado do niri (workspaces) chega a todos os módulos pelo `Context`. O cliente do IPC
(`src/niri.rs`) lê só os campos que usa, então continua funcionando quando o niri ganha
eventos novos.

## Uso

Com a sessão, pela unidade do systemd `rime-bar.service` (veja [Iniciar com a sessão](../../README.md#iniciar-com-a-sessão)).

Renderiza com wgpu (GPU), que permite transparência (cantos arredondados, barra flutuante).
