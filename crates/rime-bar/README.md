# rime-bar

Barra modular do rime-shell para o niri: uma barra (layer-shell) em cada monitor, com os
módulos escolhidos e ordenados no `.conf`. Veja `rime-bar --help` e o `.conf` padrão em
[`rime-bar.conf`](rime-bar.conf) (`rime-bar --print-default`).

## Configuração

- `[bar]`: posição (em cima ou embaixo), camada, altura, margem por lado (barra flutuante),
  monitores, cores, borda, cantos por canto, padding por lado, fonte e peso, separador entre
  módulos, o sublinhado do módulo selecionado e o destaque ao passar o ponteiro
  (`hover-background`, `hover-radius`, `hover-padding`). Veja "Aparência" abaixo.
- `[group.left]`, `[group.center]`, `[group.right]` e o modelo `[group.*]`: uma caixa (fundo,
  borda, cantos, padding, sombra, espaço entre módulos e altura) em volta de cada parte da barra.
- `[layout]`: `left`, `center` e `right`, cada um com uma lista de módulos. O centro fica
  centralizado de verdade, mesmo com laterais de tamanhos diferentes.
- `[module.NOME]`: uma instância de módulo. `type` diz qual é o módulo (se omitido, é o
  próprio NOME), então dá para ter várias instâncias do mesmo tipo com opções diferentes.
  Todo módulo aceita as chaves comuns (abaixo, em "Aparência"). Chaves que o tipo não aceita
  geram aviso (`rime-bar --check-config`).
- `[module.*]`: modelo. Uma chave comum escrita aqui vale para todo módulo que não a defina na
  própria seção (ex.: um fundo de pílula em todos).
- Perfil (`~/.config/rime-shell/profiles/`): vale por cima do `.conf` do usuário, só com
  aparência. Veja "Perfil" abaixo.

## Módulos

| Tipo | O que mostra | Interação |
|---|---|---|
| `workspaces` | Workspaces do niri (do monitor da barra ou de todos), com cores para foco, visível, vazio e urgente | clique foca; rolar troca para o vizinho |
| `audio` | Ícone de alto-falante (com ondas conforme o nível; riscado no mudo, em 0 ou sem servidor) e o volume da saída padrão em porcentagem (`format`) | rolar muda o volume (`step`); clique esquerdo alterna o mudo; clique direito roda `right-click` (padrão `pavucontrol`) |
| `clock` | Data e hora no formato do strftime, com nomes no idioma do sistema (`locale`) | clique esquerdo roda `left-click` (padrão: `rime-calendar`); clique direito alterna para `format-alt` |
| `cpu` | Porcentagem de uso total da CPU no último intervalo (`format`, `{usage}`); ícone de chip; cores de alerta acima de `warning` e `critical` | clique esquerdo roda `left-click` (padrão vazio) |
| `memory` | Porcentagem da memória usada (`format`, `{usage}`), e `{used}` e `{total}` em GiB; mesmas cores e limites da CPU | clique esquerdo roda `left-click` (padrão vazio) |
| `notifications` | Sino com o número de notificações na central do rime-notify; destaca com notificações (`unread-foreground`); sino cortado com o "não perturbe" (`dnd-foreground`); sublinhado com a central aberta | clique abre/fecha a central; clique direito limpa; clique do meio liga/desliga o "não perturbe" |
| `theme` | Ícone de paleta de pintor (`icon-size`, `icon-color`, `show-icon`); o nome do tema atual aparece no menu, marcado com ✓; sublinhado com o menu aberto | clique abre o menu com os temas de `~/.config/rime-shell/themes/`; o escolhido vale ao vivo |
| `profile` | Ícone de controles deslizantes (`icon-size`, `icon-color`, `show-icon`, `icon-position`); com `show-text = true`, mostra o nome do perfil atual; sublinhado com o menu aberto | clique abre o menu com os perfis de `~/.config/rime-shell/profiles/` (nome e descrição, o atual com ✓); o escolhido vale ao vivo |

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

O clique vale em toda a área destacada, inclusive no padding do destaque (`hover-padding`), e
também com o destaque desligado (`hover-background` vazio): a área do clique é a do módulo com o
padding dele. A rolagem do áudio e a do workspaces também valem na área inteira do módulo. Os
botões do workspaces continuam tratando o próprio clique. O destaque não captura cliques: ele
fica por baixo (o ponteiro só entra e sai dele).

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

### Menu de perfis

O módulo `profile` segue o mesmo modelo: um ícone de controles e um menu com os perfis
(`rime_core::profile::list_profiles()`). Cada item mostra o nome e, abaixo, a descrição do perfil
(`[profile] description`), e o atual vem com ✓. Clicar grava a escolha (`set_profile`) e aplica na
hora, pela recarga da barra.

O painel é o mesmo dos temas (um só código, em `modules/menu.rs`), e as chaves `menu-*` valem para
os dois: cada módulo as lê da própria seção. O `theme` tem a mais `menu-swatches` (prévias de cor).

#### Troca pelo atalho: `--next-profile`

`rime-bar --next-profile` troca para o próximo perfil (ordem alfabética, com volta), imprime o nome,
mostra a notificação `Perfil` (ícone `preferences-system`, mesma regra do `--next-theme`) e sai.
Um atalho no niri:

```kdl
Mod+P hotkey-overlay-title="Próximo perfil" { spawn "rime-bar" "--next-profile"; }
```

Se o layout do perfil não tem o módulo `profile`, a barra não mostra o ícone para trocar de perfil:
nesse caso, `--next-profile` (o atalho acima) é a volta para um perfil que tenha o módulo.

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

### Recarga ao vivo

A barra assina `rime_core::watch::appearance_changes` (inotify, sem polling), com o `.conf` que
está usando. Quando muda o tema, o `colors.conf`, o perfil selecionado, a pasta de perfis ou o
próprio `.conf`, ela relê tudo com `rime_core::reload` (sem gravar nada) e refaz a configuração.

- Os módulos são casados pelo nome da instância (`[module.NOME]`), não pela posição. Uma
  instância que muda de lugar na `[layout]`, ou que aparece ou some, mantém o estado vivo dela:
  a conexão do rime-notify, a leitura da CPU, o áudio, e o menu aberto (que segue o módulo).
- A superfície (layer-shell) só é recriada se mudou o que o compositor precisa saber: `position`,
  `layer`, `height`, `margin`, `exclusive` ou `outputs`. Mudança de cor, de fonte, de grupo ou de
  layout só redesenha. O aviso de recriação é o `Bar::surface_key`.
- Um `.conf` vazio ou ilegível no meio de uma gravação não muda nada: a barra mantém o que está na
  tela, sem piscar para o padrão. Um arquivo que sumiu volta ao padrão.
- Avisos novos saem no stderr; os já mostrados não se repetem.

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

## Aparência

Todas as opções novas têm como padrão o que antes estava fixo no código: sem `.conf` ou perfil,
a barra sai igual à de antes (pixel a pixel). As chaves estão comentadas no `.conf` padrão
(`rime-bar --print-default`). Resumo:

- Lados (`margin`, `padding`, `menu-padding`, `menu-item-padding`): 1, 2 ou 4 valores (cima
  direita baixo esquerda; 2 = vertical horizontal). Cantos (`radius`, `button-radius`): 1, 2 ou 4
  valores (cima-esquerda cima-direita baixo-direita baixo-esquerda; 2 = cima e baixo).
- Sombra: `shadow` (cor, vazio = sem sombra), `shadow-blur` (16) e `shadow-offset` (`4 0`).
  No painel de menu, o prefixo é `menu-shadow`.
- `[bar]`: `margin` e `padding` por lado; `radius` por canto; `font-weight` (400);
  A zona exclusiva (`exclusive`) é só a altura da barra: o niri soma a margem da borda onde ela
  está; a margem da borda oposta não tem efeito.
  `separator` (vazio = nenhum) e `separator-color`; `selected-underline-radius` (0),
  `selected-underline-inset` (0) e `selected-underline-position` (`bottom`, ou `top`).
  A margem de cima (ou de baixo, na barra de baixo) entra na zona exclusiva.
- Grupos (`[group.left]`, `[group.center]`, `[group.right]`, modelo `[group.*]`): `background`
  (vazio), `border` (vazio), `border-width` (0), `radius` (0), `padding` (0), `shadow` (vazio),
  `spacing` (vazio = o da barra) e `height` (`fill` ou `fit`, padrão `fill`). Grupo sem módulos
  não desenha nada. Para "ilhas": `[bar] background = ""` e um fundo nos grupos.
- Chaves comuns de módulo (valem também no modelo `[module.*]`): `foreground`, `background`,
  `border`, `border-width` (0), `radius` (0), `padding` (0), `min-width` (0), `font`, `font-size`,
  `font-weight`, `hover-background` (vazio = o da barra), `hover-foreground` (vazio = o da barra),
  `fill-height` (true). Com `fill-height = false`, o fundo só ocupa a altura do conteúdo.
  `min-width` é a largura mínima do fundo (ou do botão): o conteúdo fica centrado nela e, se for
  mais largo, o fundo cresce até ele. Vale também para os botões dos workspaces.
- Precedência: a seção `[module.NOME]` ganha do modelo `[module.*]`, e o modelo ganha do padrão da
  barra. Um valor vazio no modelo conta como não definido. O padrão não define chaves comuns no
  modelo nem nos módulos, para que o modelo não seja bloqueado. Um valor vazio na própria seção
  (ex.: `background = ""`) é uma escolha: sem fundo, mesmo que o modelo tenha um.
- Ícones (`audio`, `cpu`, `memory`, `notifications`, `theme`, `profile`): `show-icon` (true),
  `icon-color` (vazio = a do texto ou do estado), `icon-position` (`left` ou `right`) e, onde há
  texto, `show-text` (true; no `profile`, false). `spacing` (4) entre o ícone e o texto.
  O `theme` não tem texto, então `icon-position` e `show-text` não se aplicam a ele.
- `workspaces`: `button-min-width` (0), `button-height` (0 = a do texto), `active-min-width` e
  `focused-min-width` (0; pílula que cresce), `button-border` (vazio), `button-border-width` (0),
  `focused-border` (vazio = o de `button-border`), `focused-font-weight` (vazio = o do módulo).
  Com `label = ""`, cada botão vira um ponto: `dot-size` dá o diâmetro (vazio = metade da fonte).
- Menus (`menu-*`, tema e perfil): `menu-width` (260; no tema, o nome é cortado antes das prévias), `menu-radius` (6), `menu-padding` (6),
  `menu-spacing` (2), `menu-background`, `menu-foreground`, `menu-border`, `menu-border-width` (1),
  `menu-hover`, `menu-current`, `menu-current-mark` (`✓`, vazio = sem marca), `menu-font-size`
  (vazio = o da barra), `menu-item-padding` (`4 8`), `menu-item-radius` (4), `menu-gap` (4,
  distância da barra além da altura e da margem), `menu-shadow` (vazio), `menu-shadow-blur` (16),
  `menu-shadow-offset` (`4 0`). O `theme` ainda tem `menu-swatches` (true) e
  `menu-swatch-radius` (2), `menu-swatch-size` (vazio = 0,9 da fonte) e `menu-swatch-spacing` (3).

## Como criar um módulo

1. `src/modules/NOME.rs` com o estado, `Message`, `KEYS` (chaves próprias do `.conf`),
   `from_conf`, `update`, `view` e, se precisar, `subscription`. O `view` desenha só o conteúdo:
   fundo, espaçamento e fonte comuns são aplicados pela barra. Cliques e rolagem ficam numa
   função `actions(&self, element)` (ou `actions(&self, ctx, element)`, se precisar do monitor),
   que recebe o elemento já com a aparência comum e o envolve com o `mouse_area`. Assim a área
   do clique é a área destacada.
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
