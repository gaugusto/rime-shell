# rime-power

Menu de energia em tela cheia, com quatro ações: **Sair** da sessão do niri, **Suspender**,
**Reiniciar** e **Desligar**. Cada uma é um botão grande com ícone e rótulo, numa linha no centro
da tela, sobre uma camada escurecida. Veja `rime-power --help` e o `.conf` padrão em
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
| `Ctrl+h` `Ctrl+k` / `Ctrl+l` `Ctrl+j` | Igual a `←` / `→`: volta e avança o botão, no estilo do vim (vale também com Shift) |
| `Enter`, espaço | Ativa o botão selecionado |
| `l` `s` `r` `d` | Ativa direto Sair, Suspender, Reiniciar e Desligar (as letras são configuráveis) |
| `Esc` | Fecha. Um clique fora dos botões também fecha |

O mouse funciona da mesma forma: passar o ponteiro sobre um botão o seleciona, e clicar o ativa.

### Confirmação

Sair, Reiniciar e Desligar pedem confirmação (`confirm = true` no `.conf`); Suspender não pede
(`confirm = false`). Na primeira ativação, o botão passa a mostrar **Confirmar?** em cor de alerta,
e o rodapé diz "Pressione de novo para confirmar". A segunda ativação do mesmo botão executa a
ação. Mover a seleção ou ativar outro botão cancela a confirmação pendente.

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
  selecionado ao abrir) e `confirm-label` (texto do botão enquanto espera a confirmação).
- `[overlay]`: `color` (um nome da paleta) e `opacity` (0 a 1) da camada escura sobre a tela.
- `[window]`: `font` (vazio = a sans-serif do fontconfig).
- `[row]`: `spacing`, o espaço entre os botões.
- `[button]`: `width`, `height`, `radius`, `border-width`, `spacing` (ícone e rótulo), `icon-size`,
  `font-size`, `font-weight`, e as cores de cada estado: `normal-*`, `selected-*` e `confirm-*`
  (`-background`, `-foreground`, `-border`).
- `[footer]`: `font-size`, `muted` (dica de teclas) e `alert` (aviso de confirmação).
- `[action.logout]`, `[action.suspend]`, `[action.reboot]`, `[action.poweroff]`:
  - `label`: o rótulo do botão;
  - `icon`: nome do ícone freedesktop (vazio = sem ícone; o botão mostra só o rótulo). Procurado
    nas categorias `actions`, `status` e `apps` dos temas de ícones (o do sistema, depois Adwaita
    e hicolor);
  - `key`: letra de atalho (vazio = sem atalho). Chave repetida em duas ações gera aviso;
  - `command`: o comando rodado com `sh -c`;
  - `confirm`: `true` pede a segunda ativação antes de executar.

Todas as cores são **nomes** da paleta (`~/.config/rime-shell/colors.conf`), como nos outros
programas. Use `error` para o alerta: é o nome que existe em todos os temas.

Validação: `rime-power --check-config` lê o `.conf` e as cores e sai com 0 se não houver avisos.

## Como funciona

- Superfície layer-shell de tela cheia, na camada `overlay`, com teclado exclusivo. A tela inteira
  fica escurecida atrás dos botões.
- Os botões, a seleção, a confirmação e a tradução das teclas são funções puras em
  `src/menu.rs`, com testes.
- Com o ponteiro sobre um botão, ele é selecionado: o destaque de "hover" é o de selecionado, por
  isso não há uma cor separada para ele.
