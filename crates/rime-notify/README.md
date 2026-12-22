# rime-notify

Servidor de notificações do rime-shell: implementa `org.freedesktop.Notifications`
(especificação 1.2) no D-Bus da sessão e mostra cada notificação num popup em layer-shell,
empilhados no canto escolhido. Veja `rime-notify --help` e o `.conf` padrão em
[`rime-notify.conf`](rime-notify.conf) (`rime-notify --print-default`).

- Ícone do app (tema GTK), imagem enviada pelo app (`image-data`, `image-path`) ou nenhum.
- Corpo com marcação simples: `<b>`, `<i>`, `<a>`, etc. são removidos, `<br>` vira quebra de
  linha. Resumo e corpo são cortados em `max-summary-lines`/`max-body-lines`.
- Urgência baixa, normal ou crítica, cada uma com tempo de expiração e cores próprias
  (por padrão, a crítica só fecha com clique).
- Botões de ação; a ação `default` roda no clique esquerdo. Notificações `resident`
  continuam abertas depois da ação.
- Substituição: pelo `replaces_id` ou pela tag `x-canonical-private-synchronous` /
  `x-dunst-stack-tag` do mesmo app (útil para volume e brilho).
- Mostra no máximo `max-visible` popups; o resto fica numa fila.
- Passar o mouse pausa a expiração; clique direito ou do meio fecha.
- Central de notificações com o histórico e "não perturbe" (veja abaixo).

## Central de notificações

Um painel do lado de `position` (seção `[center]` do `.conf`) com as últimas
notificações recebidas (`history = 100`), da mais nova para a mais antiga, com a hora
("agora", "há 5 min", "14:32", "ontem 09:10"). O histórico fica só na memória.

```sh
rime-notify --toggle-center   # abre ou fecha
rime-notify --open-center
rime-notify --close-center
rime-notify --clear-history   # limpa o histórico e fecha todas as notificações
```

Um atalho no niri (`binds { … }`):

```kdl
Mod+N { spawn "rime-notify" "--toggle-center"; }
```

- Clique num item: executa a ação padrão do app, se a notificação ainda estiver ativa,
  e fecha a central. × remove o item. "Limpar tudo" esvazia a lista.
- Esc ou um clique fora do painel fecha. A barra continua visível e clicável.
- Com a central aberta, as notificações novas entram direto na lista, sem popup. Ao
  abrir, os popups na tela passam para a central e continuam ativos para o app até
  serem removidos, limpos ou fechados por ele.
- Notificações com o hint `transient` não entram no histórico.
- Os comandos usam a interface `org.rimeshell.Notifications` em
  `/org/rimeshell/Notifications` (métodos `ToggleCenter`, `OpenCenter`, `CloseCenter`,
  `ClearHistory`, `ToggleDnd`, `EnableDnd`, `DisableDnd` e `Status`, que devolve a
  quantidade, se a central está aberta e se o "não perturbe" está ligado). O sinal
  `Changed(u32 quantidade, bool aberta, bool não_perturbe)` avisa quando algo disso
  muda, para um indicador na barra, por exemplo.

## Não perturbe

Com o "não perturbe" ligado, as notificações novas não aparecem como popup: entram
direto na central, como se ela estivesse aberta. As de urgência crítica aparecem mesmo
assim (`dnd-critical = true` em `[general]`; `false` silencia todas). As `transient`
(volume, brilho…) são descartadas. Os popups que já estavam na tela continuam até
expirar.

```sh
rime-notify --toggle-dnd    # liga ou desliga
rime-notify --dnd-on
rime-notify --dnd-off
```

Também pelo botão "Não perturbe" no topo da central (destacado com as cores
`dnd-background`/`dnd-foreground` de `[center]` quando ligado) e pelo clique do meio no
módulo `notifications` da rime-bar, onde o sino aparece cortado. O estado fica em
`~/.local/state/rime-notify/dnd` e continua valendo depois de reiniciar.

## Aparência

O `.conf` controla a aparência inteira (o padrão reproduz o visual de antes; cada chave está
comentada em [`rime-notify.conf`](rime-notify.conf)):

| Seção | O que controla |
|---|---|
| `[general]` | `position`, `margin` (1 ou 2 valores), `gap`, `width`, `max-visible` e os tempos |
| `[icon]` | `enabled`, `size`, `position` (`left`/`right`), `align`, `radius` |
| `[popup]` | `background`, `border`, `border-width`, `radius` (1, 2 ou 4 valores), `padding` (idem), `spacing`, `text-gap`, `actions-gap`, `accent-width`, `accent-color`, `accent-side`, `shadow`, `shadow-blur`, `shadow-offset` |
| `[popup.low]`, `[popup.critical]` | sobrescrevem `[popup]` por urgência (fundo, borda, espessura, cor do resumo, faixa de destaque) |
| `[app-name]`, `[summary]`, `[body]` | cor, `font`, `font-size`, `font-weight`, `align` |
| `[action]` | botões: cores, `hover-background`, `radius`, `padding`, `spacing`, `border`, `border-width`, `font` |
| `[center]` | a central: `position`, `width`, `margin` (1, 2 ou 4 valores, como em `[general]`), `auto-height` e `max-height`, `scrollbar-width`, `scrollbar-radius`, `scrollbar-color`, `scrollbar-track` (a barra de rolagem da lista; cores vazias = as do iced), `padding`, `gap`, `header-gap`, `background`, `border`, `radius` (cantos), `shadow`, `backdrop` (fundo atrás da central), cores e textos (`title-text`, `clear-text`, `dnd-text`, `empty-text`, `count-text`, `count-one-text`) |
| `[center.item]`, `[center.title]`, `[center.count]`, `[center.time]`, `[center.close]` | os itens e o cabeçalho da central |

Fundo e borda vazios (`background = ""`) são transparentes, não pretos. A faixa de destaque
(`accent-width`) fica por dentro da borda e segue a curva dos cantos do cartão, do
lado dela. Com `accent-width = 0` não há faixa.

A sombra (`shadow`) amplia a superfície pela folga dela, e a margem desconta essa folga: o popup
fica no mesmo lugar, com ou sem sombra, e a distância entre popups não muda. O clique na sombra
não aciona o popup.

## Uso

Só um programa pode ser o servidor de notificações por vez. Desative as notificações de
outro shell (DMS, mako, dunst…) e inicie o rime-notify com a sessão, pela unidade do
systemd `rime-notify.service` (veja [Iniciar com a sessão](../../README.md#iniciar-com-a-sessão)).

`--replace` toma o lugar do servidor atual, se ele permitir substituição.

## Cores

As cores vêm da paleta (tema selecionado e `colors.conf`). Trocar o tema ou editar o
`colors.conf` recarrega as cores ao vivo: popups, central e itens passam a usar as novas
sem reiniciar. Notificações abertas, o histórico e o "não perturbe" continuam como estão.
O `.conf` também recarrega ao salvar (e ao mudar o tema ou o perfil): popups abertos são
redesenhados com a nova aparência, sem perder o tempo de expiração, a fila, o histórico nem o
"não perturbe". Mudar a posição ou a camada recria os popups; a altura e a largura deles são
atualizadas no lugar. Tempos de expiração e o limite do histórico valem para as próximas
notificações. Um `.conf` ilegível no meio de uma gravação mantém a configuração atual.

## Detalhes

- Renderiza com wgpu (GPU). Não use `ICED_BACKEND=tiny-skia`: no Wayland ele apresenta
  sem canal alfa e os cantos arredondados ficam com fundo preto. O congelamento de popups
  que aparecia com o wgpu foi corrigido no iced_layershell (veja `vendor/README.md`).
- Para testar sem mexer no servidor atual, use um D-Bus de sessão separado:
  `dbus-run-session -- sh -c 'rime-notify & sleep 1; notify-send Olá Mundo; sleep 6'`.
