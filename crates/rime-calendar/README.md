# rime-calendar

Calendário mensal em layer-shell, em formato paisagem. À esquerda da grade, um painel mostra o
dia de hoje em destaque; a grade mostra o mês atual, com o dia de hoje destacado, e permite
avançar e voltar meses. Veja `rime-calendar --help` e o `.conf` padrão em
[`rime-calendar.conf`](rime-calendar.conf) (`rime-calendar --print-default`).

```
  ┌────────────────────────────────────────────────────────────┐
  │  ┌──────────┐ │       ‹          Dezembro 2026          ›  │
  │  │    20    │ │    Dom  Seg  Ter  Qua  Qui  Sex  Sáb      │
  │  │  Domingo │ │     29   30    1    2    3    4    5     │
  │  │ Dezembro │ │      6    7    8    9   10   11   12     │
  │  │   2026   │ │    ...                                    │
  │  └──────────┘ │                                           │
  └────────────────────────────────────────────────────────────┘
```

O painel de hoje (número grande, dia da semana, mês de ano e horário) fica à esquerda da grade
(`position = left`), à direita (`right`) ou acima dela (`top`), separado dela por um divisor. Com
`[today-panel] show = false`, some o painel e o divisor, e a grade fica sozinha. (Números de semana só aparecem com `week-numbers = true`; a grade
sempre tem seis semanas.)

## Uso

```sh
rime-calendar                 # abre no monitor ativo
rime-calendar --output DP-1   # abre no monitor DP-1
```

Um clique fora do painel fecha. Clicar num dia que é de um mês vizinho (os que preenchem a grade)
mostra esse mês; clicar nos outros dias não faz nada. Teclas:

| Tecla | Ação |
|---|---|
| `←` `→`, `PgUp` `PgDn`, `h` `l` | Mês anterior / seguinte |
| `↑` `↓` | Ano anterior / seguinte |
| `Home`, `t` | Volta ao mês atual (o título, o botão **Hoje** e o painel de hoje também voltam) |
| `Esc`, `q` | Fecha |

## Abrir e fechar com um atalho

O calendário é uma **instância única**: ao iniciar, ele possui o nome `org.rimeshell.Calendar`
no D-Bus da sessão. Se outra execução for chamada enquanto ele está aberto, ela chama
`Toggle` nele e sai. Por isso o mesmo atalho abre e fecha. Na interface
`/org/rimeshell/Calendar` também existe o método `Close`.

Sem D-Bus da sessão, o calendário abre normalmente, com um aviso, mas sem a alternância.

Exemplo para o niri (`~/.config/niri/config.kdl`, dentro de `binds { }`):

```kdl
Mod+Alt+C { spawn "rime-calendar"; }
```

Para abrir no monitor onde o foco está, o padrão já serve (sem `--output`). Para um monitor
fixo, use `spawn "rime-calendar" "--output" "DP-1";`. Com o niri, o `spawn` herda o PATH da
sessão: se `rime-calendar` não estiver em `~/.cargo/bin` no PATH da sessão, use o caminho
completo. Confira se a tecla já não está em uso em outro arquivo incluído (como um
`binds.kdl`): no niri, a última definição de uma tecla vale, e `Mod+C` costuma ser
`center-column`.

Na `rime-bar`, o clique esquerdo na data abre o calendário no monitor da barra clicada
(chave `left-click` do módulo `clock`, padrão `rime-calendar --output {output}`).

## Configuração

`~/.config/rime-calendar/rime-calendar.conf` (é criado na primeira execução). O que não estiver
no arquivo usa o padrão embutido. Um perfil de aparência selecionado (veja o README da raiz) vale por
cima deste arquivo.

Sintaxes comuns (valem em todo o `.conf` dos programas):

- **Cor**: nome da paleta, com opacidade opcional (`surface 85%`). Cor vazia (`chave =`) quer
  dizer "nenhuma" (ex.: `veil =` sem véu).
- **Lados** (`padding`, `margin`, `nav-padding`...): um valor (todos), dois (vertical horizontal)
  ou quatro (cima direita baixo esquerda).
- **Cantos** (`radius`): um valor (todos), dois (cima e baixo) ou quatro (cima-esquerda,
  cima-direita, baixo-direita, baixo-esquerda).
- **Sombra**: `shadow` (cor; vazio = sem sombra), `shadow-blur` e `shadow-offset` (vertical
  horizontal, aceita negativo). Como a superfície é de tela cheia, a sombra não é cortada.
- **Fonte**: `font` (família; vazio = a do programa) e `font-weight` (thin a black, ou 100–900).
- **Formatos** (`month-format`, `weekday-format`, `format`, `time-format`): strftime do chrono
  (`%B %Y`, `%A`, `%a`, `%H:%M`). Formato inválido gera aviso e usa o padrão.

Principais chaves (o padrão de cada uma está no `.conf`):

- `[general]`: `first-weekday`, `week-numbers`, `locale` (vazio usa `LC_TIME` ou `LANG`),
  `position` (`top-left`, `top`, `top-right`, `left`, `center`, `right`, `bottom-left`, `bottom`,
  `bottom-right`; padrão `top`) e `margin` (padrão `36 0`: em cima e embaixo 36, nos lados 0). A
  margem só vale nos lados em que o painel encosta.
- `[window]`: `background`, `veil` (véu sobre a tela inteira, atrás do painel; vazio = nenhum),
  `border`, `border-width`, `radius`, `padding`, `spacing` (entre as partes do painel),
  `shadow`, `shadow-blur`, `shadow-offset`, `font`.
- `[header]`: `show` (false esconde a linha do título), `show-buttons` (os botões ‹ e ›),
  `align` (`left`, `center` ou `right`), `month-format` (`%B %Y`), `prev-text` / `next-text`
  (‹ e ›), `nav-padding` (espaço dos botões), `title-padding` (do título), `font`, `font-size`,
  `font-weight` (do título; os botões ficam no peso normal), `header-foreground`,
  `hover-background`, `radius`.
- `[weekdays]`: `show`, `format` (`%a`; `%A` escreve por extenso), `font`, `font-size`,
  `font-weight`, `muted`.
- `[days]`: `width` (padrão 48) e `height` (padrão 30) de cada célula, que é retangular; `spacing`
  (espaço entre as células, na horizontal e na vertical; padrão 0); `font`, `font-size`,
  `font-weight`; `foreground`, `muted` (dias de meses vizinhos), `weekend-foreground`,
  `weekend-background` (fundo de sábado e domingo; vazio = nenhum), `hover-background` (com o
  cursor em cima; no dia de hoje, vira um anel), `radius`, `show-other-months` (false deixa o
  espaço vazio, sem número). A chave antiga `size` não existe mais e gera aviso.
- `[today]`: `today-foreground`, `today-background`, `today-font-weight`, `today-radius` (vazio =
  o `radius` dos dias), `border` (borda fixa do dia de hoje; vazia = nenhuma), `border-width`,
  `hover-ring-width` (a espessura do anel com o cursor em cima do dia de hoje).
- `[today-panel]`: `show`, `position` (`left`, `right` ou `top`; acima, o painel ocupa a largura
  da grade), `width` (painel à esquerda ou à direita), `spacing` (entre o painel e a grade), `divider`
  e `divider-width` (0 = sem linha; o espaço continua), `background` (vazio = transparente),
  `radius`, `padding`. Cada linha pode ser escondida: `show-day`, `show-weekday`, `show-month`
  (e `time-format` vazio esconde o horário). Textos: `day-font` / `day-font-size` /
  `day-font-weight` / `day-foreground` (o número do dia); `weekday-format` (`%A`), `month-format`
  (`%B %Y`), `font`, `font-size`, `font-weight`, `foreground` (dia da semana) e `muted` (mês de
  ano); `time-format` (`%H:%M`), `time-font`, `time-font-size`, `time-font-weight` e
  `time-foreground`; `time-gap` (espaço entre o mês de ano e o horário). Clicar no painel volta
  ao mês atual.
- `[week-numbers]`: `width` (padrão 28), `font`, `font-size`, `font-weight`, `muted`.
- `[footer]`: `show` (false esconde a linha do botão **Hoje** e da dica), `font`, `font-size`,
  `muted`, `today-text` (padrão `Hoje`), `hint-text` (a dica das teclas) e `today-padding`
  (espaço interno do botão Hoje, vertical horizontal; padrão `2 8`).

- O horário e a data de hoje se atualizam sem polling: o programa acorda no começo de cada
  minuto (ou de cada segundo, se o formato tiver segundos). Depois da meia-noite, o dia de hoje
  (destaque e painel) passa ao novo dia; o mês mostrado só muda se ele era o mês de hoje, e
  fica onde está se você navegou para outro.

Cores do dia atual: `[today]` com `today-background` (padrão `accent`) e `today-foreground`
(padrão `background`). Fins de semana usam `weekend-foreground` (padrão `foreground-dim`); se
quiser que não se destaquem, use `foreground`. Dias de meses vizinhos usam `muted`.

Validação: `rime-calendar --check-config` lê o `.conf` e as cores e sai com 0 se não houver
avisos.

## Como funciona

- Superfície layer-shell de tela cheia, na camada `overlay`, com teclado exclusivo. A área
  fora do painel é transparente e fecha ao clicar. A barra fica coberta.
- A grade e as datas (semana inicial, números ISO, mês anterior e seguinte, virada de ano) são
  funções puras em `src/calendar.rs`, com testes.
- Nomes de meses e dias vêm do chrono no idioma configurado.
