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

O painel de hoje (número grande, dia da semana, mês de ano e horário) fica centralizado na altura
da grade, separado dela por um divisor vertical. Com `[today-panel] show = false`, some o painel e o
divisor, e a grade fica sozinha. (Números de semana só aparecem com `week-numbers = true`; a grade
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
no arquivo usa o padrão embutido.

- `[general]`: `first-weekday` (`monday` ou `sunday`), `week-numbers` (números de semana ISO
  numa coluna à esquerda), `locale` (ex.: `pt_BR`; vazio usa `LC_TIME` ou `LANG`), `position`
  (`top-left`, `top`, `top-right`, `left`, `center`, `right`, `bottom-left`, `bottom`,
  `bottom-right`; padrão `top`) e `margin` (vertical horizontal, padrão `36 0`, logo abaixo
  de uma barra de 32 px).
- `[window]`, `[header]`, `[weekdays]`, `[days]`, `[today]`, `[today-panel]`, `[week-numbers]`,
  `[footer]`: fonte, tamanhos, espaçamentos, raio e cores. Todas as cores são **nomes** da paleta
  (`~/.config/rime-shell/colors.conf`), como nos outros programas.
- `[days]`: `width` (padrão 48) e `height` (padrão 30) de cada célula, que é retangular. O dia de
  hoje é um retângulo arredondado com essas mesmas medidas (o `radius` vale para ambos).
  `hover-background` (padrão `surface-alt`) é o fundo do dia com o cursor em cima; no dia de hoje,
  o fundo continua `today-background` e o cursor põe um anel de dois pixels dessa cor em volta.
  A chave antiga `size` não existe mais e gera aviso de "desconhecida".
- `[today-panel]`: `show`, `width` (padrão 140), `spacing` (espaço entre o painel e a grade, padrão
  28; o divisor fica no meio), `day-font-size` (44), `day-font-weight` (bold), `font-size` (das linhas de texto),
  `day-foreground` (accent), `foreground` (dia da semana), `muted` (mês de ano) e `divider`
  (border). Clicar no painel volta ao mês atual.
  - `time-format` (padrão `%H:%M`): formato do horário no estilo strftime (`%H:%M:%S` mostra
    segundos). Vazio esconde a linha do horário. `time-font-size` (28), `time-font-weight`
    (semibold) e `time-foreground` (foreground) ajustam a aparência.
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
