# rime-launcher

Launcher de aplicativos com modo dmenu (antes chamado rauncher). Veja `rime-launcher --help`
e o `.conf` padrão em [`rime-launcher.conf`](rime-launcher.conf) (`rime-launcher --print-default`).

- Modo app: lê os arquivos `.desktop`, com nomes traduzidos, ícones do tema GTK, busca
  aproximada e histórico de uso (`~/.local/state/rime-launcher/history`; o histórico do
  rauncher é aproveitado na primeira execução).
- Modo dmenu: `comando | rime-launcher --dmenu`, compatível com scripts de dmenu
  (`-p`, `-l`, `-i`, `--index`, `--only-match`).

O launcher é uma superfície layer-shell (namespace `rime-launcher`) que cobre o monitor
com foco, acima de tudo, inclusive da barra. A tela fica escurecida e o painel aparece
no centro:

- `[backdrop]`: `color` (da paleta), `opacity` (0 a 1, padrão 0,5; 0 não escurece) e
  `fade` (tempo para escurecer ao abrir, padrão 120 ms). `--no-dim` desliga só nesta
  execução.
- Um clique fora do painel fecha (`close-on-unfocus`, ou `--keep-open` para não fechar).
- Enquanto está aberto, o launcher fica com o teclado (as teclas não vão para as janelas).

## Aparência

Tudo o que é visual está no `.conf` (`rime-launcher --print-default`). Os padrões são os de sempre:
sem as opções novas, o launcher é igual ao de antes.

- `[window]`: `position` (`top-left`, `top`, `top-right`, `left`, `center`, `right`, `bottom-left`,
  `bottom` ou `bottom-right`), `margin` (distância da borda da tela: um valor ou vertical e
  horizontal), `width` (pixels, mínimo 200, ou porcentagem da tela, como `50%`), `padding` (lados),
  `spacing`, `radius` (cantos), `border-width`, `font`, `background`, `border` e a sombra (`shadow`,
  `shadow-blur`, `shadow-offset`; vazio em `shadow` = sem sombra). A porcentagem vale para a área
  que sobra depois da `margin`.
- `[input]`: `position` (`top` ou `bottom`, em relação à lista), `font`, `font-size`,
  `font-weight`, `padding` (lados), `radius` (cantos), `placeholder-text` (modo app),
  `dmenu-placeholder-text` (modo dmenu), e a lupa: `show-icon` (padrão `false`), `icon`, `icon-size`
  e `icon-spacing`. Com a lupa, a borda de foco vale sempre, pois o campo fica sempre focado.
- `[list]`: `spacing` (entre linhas, e entre células na grade), `columns` (1 é a lista; mais de 1 é
  a grade) e `cell-height` (altura de cada célula da grade). Na grade, `lines` (ou `-l`) conta
  linhas da grade; as setas para cima e para baixo andam uma linha, as para os lados andam uma
  célula (só com o campo vazio; com texto, elas movem o cursor). Tab anda uma célula. Na grade,
  cada célula mostra o ícone em cima e o nome embaixo, sem subtítulo. O nome quebra em até duas
  linhas, centralizado, e um nome maior que isso é cortado pela célula. Na grade, o nome fica centralizado; `align` vale na lista.
- `[row]`: `height`, `dmenu-height`, `padding` (lados), `radius` (cantos), `background`,
  `foreground`, `border-width`. Os estados `[row.hover]` e `[row.selected]` mudam só o que
  definirem; `radius` vazio herda o de `[row]`. `[row.selected]` tem `accent-width` (faixa ao lado
  da linha selecionada; 0 = sem faixa) e `accent-color`.
- `[title]` (nome do aplicativo): `font-size`, `font-weight`, `color`, `align` (`left`, `center` ou
  `right`). `[title.selected]`: `color`.
- `[subtitle]`: `show` (mostra o `Comment` ou o `GenericName` do `.desktop`), `position` (`below`:
  embaixo do nome; `right`: ao lado, com `spacing` entre os dois), `font-size`, `font-weight`,
  `color`, `align` (vale só com `position = below`). `[subtitle.selected]`: `color`.
- `[icon]`: `show`, `size`, `position` (`left` ou `right`, em relação ao texto) e `spacing` (entre o
  ícone e o texto; na grade, entre o ícone e o nome).
- `[empty]`: `text` (quando a busca não acha nada), `font-size`, `color`, `padding`.
- `[footer]`: `show`, `hint` (dica no modo app), `dmenu-hint` (dica no modo dmenu), `show-counter`
  (o `posição/total`), `font`, `font-size`, `font-weight`, `color`.

A altura do painel é calculada pelas partes: padding, campo, lista (com o espaço entre as linhas) e
rodapé (se mostrado), com o espaço entre elas. Com o rodapé escondido, ele some junto com o seu
espaço.
