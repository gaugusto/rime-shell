# rime-power

Menu de energia em tela cheia, com quatro ações: **Sair** da sessão do niri, **Suspender**,
**Reiniciar** e **Desligar**. Cada uma é um botão grande com ícone e rótulo, numa linha no centro
da tela, sobre o fundo do monitor (a imagem de fundo desfocada, como na tela de bloqueio, ou a área
de trabalho) escurecido. Veja `rime-power --help` e o `.conf` padrão em
[`rime-power.conf`](rime-power.conf) (`rime-power --print-default`).

## Uso

```sh
rime-power                    # abre no monitor ativo
rime-power --output DP-1      # abre no monitor DP-1
rime-power --dry-run          # não executa: imprime o comando da ação escolhida e sai
```

Teclas:

| Tecla | Ação |
|---|---|
| `←` `→`, `Tab` `Shift+Tab` | Muda o botão selecionado (dá a volta nas pontas) |
| `↑` `↓` | Sobe e desce o botão na coluna e na grade (na linha, não faz nada). Na grade, sobe ou desce uma linha, na mesma coluna |
| `Ctrl+h` / `Ctrl+l` | Igual a `←` / `→`: volta e avança o botão, no estilo do vim (vale também com Shift) |
| `Enter`, espaço | Segura para ativar o botão selecionado |
| `l` `s` `r` `d` | Segura para ativar Sair, Suspender, Reiniciar e Desligar (as letras são configuráveis e aparecem dentro de cada botão, no centro da base) |
| `Esc` | Fecha. Um clique fora dos botões também fecha |

O mouse funciona da mesma forma: passar o ponteiro sobre um botão o seleciona, e segurar o botão
esquerdo sobre ele o ativa.

### Segurar para ativar

Ativar um botão exige segurar: o Enter, a letra de atalho ou o botão esquerdo do mouse precisa ficar
pressionado pelo tempo de `hold-ms` (500 ms por padrão). Enquanto isso, o botão se enche da
esquerda para a direita, na cor `hold-color`, e o texto e o ícone trocam para `hold-foreground`.
Soltar antes do fim cancela, sem executar nada. Quando a barra completa, a ação roda uma vez, sem
precisar soltar a tecla.

Cancelam a contagem: soltar a mesma tecla (ou o botão do mouse, em qualquer lugar), mover a seleção
com as setas, Tab ou `Ctrl+h`/`Ctrl+l`, passar o ponteiro para outro botão ou sair do botão com ele,
e perder o foco da janela. Esc e clique fora continuam fechando na hora. A repetição automática da
tecla (segurar Enter no teclado) nunca inicia nem ativa um botão. Setas e Tab continuam andando.

`hold-ms = 0` desliga a espera: a ativação acontece ao pressionar, como nas versões anteriores.

### Confirmação

Sair, Reiniciar e Desligar pedem confirmação (`confirm = true` no `.conf`); Suspender não pede
(`confirm = false`). Com `hold-ms = 0`, a primeira ativação do botão passa a mostrar **Confirmar?**
em cor de alerta, e o rodapé diz "Pressione de novo para confirmar"; a segunda ativação do mesmo
botão executa a ação. Mover a seleção ou ativar outro botão cancela a confirmação pendente.

Com `hold-ms` maior que 0, segurar já é a confirmação: a ação com `confirm = true` não pede a
segunda ativação, e a espera substitui o aviso "Confirmar?".

O botão começa selecionado em **Sair**, que pede confirmação: assim, um `Enter` logo ao abrir não
encerra a sessão. Para começar em outro, use `selected` em `[general]`.

## Abrir e fechar com um atalho

O menu é uma **instância única**: ao iniciar, ele possui o nome `org.rimeshell.Power` no D-Bus da
sessão. Se outra execução for chamada enquanto ele está aberto, ela chama `Toggle` nele e sai. Por
isso o mesmo atalho abre e fecha. Na interface `/org/rimeshell/Power` também existe o método
`Close`:

```sh
busctl --user call org.rimeshell.Power /org/rimeshell/Power org.rimeshell.Power Close
```

Exemplo para o niri (`~/.config/niri/config.kdl`, dentro de `binds { }`), com o caminho completo do
programa, porque o `spawn` do niri herda o PATH da sessão, que costuma não incluir
`~/.cargo/bin`:

```kdl
Mod+Escape hotkey-overlay-title="Menu de energia" { spawn "/home/USUARIO/.cargo/bin/rime-power"; }
```

Troque `USUARIO` pelo seu usuário. Confira antes se `Mod+Escape` não está em uso em outro arquivo
incluído (no niri, a última definição de uma tecla vale).

Sem D-Bus da sessão, o menu abre normalmente, com um aviso, mas sem a alternância.

## Fundo

O fundo segue a tela de bloqueio do rime-lock: a imagem de fundo do monitor é desfocada e escurecida
pela cor de `[background] color`. A imagem é a que o rime-bg mostra **no monitor do menu**:

- com `--output NOME`, a do monitor NOME;
- sem `--output`, a do monitor focado no niri (consultado pelo socket do IPC, pedido
  `FocusedOutput`), que é o monitor onde o menu abre;
- sem niri ou sem foco conhecido, a do primeiro monitor (em ordem de nome).

Se o rime-bg não mostrar imagem nesse monitor, vale `image` (um caminho, se houver). Sem imagem, a
cor de escurecimento fica por cima da área de trabalho.

O menu abre já com a cor e troca pela imagem quando ela fica pronta. Se a cópia que o rime-bg grava
(`lock.rgba`) for da mesma imagem, ela é usada direto, sem decodificar de novo; senão, a imagem
original é decodificada e desfocada numa thread. Com `blur = 0`, a imagem aparece nítida.

## Como as ações são executadas

Cada ação tem um `command` no `.conf`, rodado com `sh -c` em processo próprio (grupo de processos
separado) e sem espera. Logo em seguida, o menu fecha e o programa sai. Assim, nada fica aberto
para reaparecer depois, por exemplo ao voltar da suspensão.

Comandos padrão:

| Ação | Comando |
|---|---|
| Sair | `niri msg action quit --skip-confirmation` |
| Suspender | `systemctl suspend` |
| Reiniciar | `systemctl reboot` |
| Desligar | `systemctl poweroff` |

Se o processo do comando não puder ser criado, o menu continua aberto e a falha vai para o terminal.

### Testando sem executar

`--dry-run` faz tudo igual (interface, confirmação, teclas), mas, em vez de rodar o comando da ação
escolhida, imprime esse comando na saída padrão e sai:

```sh
rime-power --dry-run          # Enter em Suspender imprime: systemctl suspend
```

Use-o para testar qualquer alteração no menu ou nos comandos.

## Configuração

`~/.config/rime-power/rime-power.conf` (é criado na primeira execução). O que não estiver no
arquivo usa o padrão embutido.

- `[general]`: `order` (ordem dos botões, as quatro ações uma vez cada), `selected` (botão
  selecionado ao abrir), `confirm-label` (texto do botão enquanto espera a confirmação) e `hold-ms`
  (tempo de segurar para ativar, em milissegundos, de 0 a 10000; 0 ativa ao pressionar).
- `[background]`: `color` (um nome da paleta; cor do escurecimento), `rime-bg` (usar a imagem do
  rime-bg no monitor do menu), `image` (caminho de uma imagem, vazio = nenhuma), `dim` (opacidade
  do escurecimento, 0 a 1) e `blur` (desfoque da imagem em pixels da tela, 0 a 200; 0 desliga).
- `[window]`: `font` (vazio = a sans-serif do fontconfig).
- `[layout]`: `orientation` (`row`: uma linha; `column`: uma coluna; `grid`: grade), `columns`
  (botões por linha, na grade), `position` (onde o conjunto de botões fica, acima do rodapé: os
  nomes de `top-left` a `bottom-right`, como no rime-launcher) e `margin` (distância do conjunto à
  borda: um valor ou vertical e horizontal).
- `[row]`: `spacing`, o espaço entre os botões (na coluna e na grade, entre as linhas também).
- `[title]`: `text` (vazio = sem título), `font-size`, `font-weight`, `color` e `spacing` (entre o
  título e os botões).
- `[panel]`: um painel atrás dos botões e do título. `background` (transparente no padrão),
  `border`, `border-width` (0 no padrão), `radius` (cantos), `padding` (lados), e a sombra
  (`shadow`, `shadow-blur`, `shadow-offset`; vazio em `shadow` = sem sombra).
- `[button]`: `show-key` (mostra a letra de atalho dentro do cartão, no centro da base, em
  maiúscula), `key-font-size`, `key-color` (com alfa, como `foreground 40%`) e `key-margin` (distância
  da base do cartão até a letra; ícone e rótulo não se movem). Peso e família são os do rótulo.
  `width`, `height`, `radius` (cantos), `border-width`, `spacing` (ícone e rótulo),
  `icon-size`, `font-size`, `font-weight`, `show-icon` e `show-label` (true/false), `label-position`
  (`below`: rótulo abaixo do ícone; `right`: à direita; `above`: acima), e a sombra (`shadow`,
  `shadow-blur`, `shadow-offset`). As cores de cada estado: `normal-*`, `selected-*` e `confirm-*`
  (`-background`, `-foreground`, `-border`, e `-icon-color`, que vazio usa a cor do texto). Enquanto
  o botão é segurado: `hold-color` (o preenchimento que avança, com alfa, como `accent 35%`, por cima
  de `selected-background`) e `hold-foreground` (texto e ícone; `selected-icon-color`, se definido,
  continua valendo para o ícone).
- `[footer]`: `show` (mostra a dica), `distance` (da base da tela até a linha; 64 no padrão), `font`,
  `font-size`, `font-weight`, `muted` (cor da dica de teclas), `alert` (cor do aviso de confirmação),
  `hint` (a dica de teclas) e `confirm-hint` (o aviso "Pressione de novo para confirmar", usado com
  `hold-ms = 0`).
- `[action.logout]`, `[action.suspend]`, `[action.reboot]`, `[action.poweroff]`:
  - `label`: o rótulo do botão;
  - `icon`: nome do ícone freedesktop (vazio = sem ícone; o botão mostra só o rótulo). Procurado
    nas categorias `actions`, `status` e `apps` dos temas de ícones (o do sistema, depois Adwaita
    e hicolor);
  - `key`: letra de atalho (vazio = sem atalho). Chave repetida em duas ações gera aviso;
  - `command`: o comando rodado com `sh -c`;
  - `confirm`: `true` pede a segunda ativação antes de executar (com `hold-ms` maior que 0, a espera
    já confirma e este valor não vale).

Todas as cores são **nomes** da paleta (`~/.config/rime-shell/colors.conf`), como nos outros
programas. Use `error` para o alerta: é o nome que existe em todos os temas.

Validação: `rime-power --check-config` lê o `.conf` e as cores e sai com 0 se não houver avisos.

## Como funciona

- Superfície layer-shell de tela cheia, na camada `overlay`, com teclado exclusivo. A tela inteira
  fica atrás dos botões, com o fundo e o escurecimento descritos em "Fundo".
- O desfoque e a decodificação são de `rime_core::blur` (feature `blur`), que também usa o
  rime-lock. A escolha do monitor e da imagem está em `src/background.rs` e `Background::image_for`.
- Os botões, a seleção, a confirmação e a tradução das teclas são funções puras em
  `src/menu.rs`, com testes.
- A contagem de `hold-ms` (quem segura, o progresso, o cancelamento e a cor do preenchimento) é
  outra função pura, em `src/hold.rs`, com testes. A animação usa os quadros da janela
  (`window::frames`) só enquanto há uma contagem; sem ela, nenhum quadro é pedido.
- Com o ponteiro sobre um botão, ele é selecionado: o destaque de "hover" é o de selecionado, por
  isso não há uma cor separada para ele.
