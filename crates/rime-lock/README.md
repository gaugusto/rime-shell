# rime-lock

Bloqueio de tela do rime-shell. Usa o protocolo `ext-session-lock-v1` (via
[iced_sessionlock](https://crates.io/crates/iced_sessionlock)), com uma superfície em
cada monitor, e confere a senha pelo PAM (libpam ligada diretamente, sem `bindgen`).

Se o programa travar ou for morto, o compositor mantém a sessão bloqueada e nada fica
visível. Para sair dessa situação, aperte o atalho de bloqueio (veja [Com o niri](#com-o-niri)):
ele abre um rime-lock novo, que assume o bloqueio. Se nem o atalho funcionar, mude para
outro TTY (Ctrl+Alt+F2), entre e rode `WAYLAND_DISPLAY=wayland-1 rime-lock` (o nome do
socket está em `$XDG_RUNTIME_DIR`); ao desbloquear por ele, a sessão volta.

## Uso

```sh
rime-lock                 # bloqueia já (o comando fica rodando até desbloquear)
rime-lock --daemonize     # ou -f: volta assim que o bloqueio estiver confirmado
rime-lock --check-config  # confere a configuração sem bloquear
```

| Tecla | Ação |
|---|---|
| Enter | Confere a senha |
| Esc, Ctrl+U, Ctrl+Backspace | Apaga o que foi digitado |
| Backspace | Apaga o último caractere |

A digitação vale em qualquer monitor (o teclado é lido direto dos eventos, sem campo
de texto). Durante a conferência, novas teclas são ignoradas.

Resposta visual:

- cada tecla faz a borda acender (uma cor ao digitar, outra ao apagar) e a bolinha nova
  saltar e encolher;
- senha errada faz o campo tremer, e a mensagem de erro aparece abaixo dele;
- com o Caps Lock ativado aparece "Caps Lock ativado". O estado vem do LED do teclado
  (`/sys/class/leds/*::capslock`) e da forma das letras digitadas (maiúscula sem Shift).
  O LED só é levado em conta quando muda, para um teclado sem luz não desmentir as letras.

### `--daemonize`

Sem a opção, o comando só termina ao desbloquear. Com `-f`/`--daemonize`, o processo se
divide ao iniciar: a tela de bloqueio segue em segundo plano e o comando volta com código
0 assim que o compositor confirma que todas as telas estão cobertas (evento `locked` do
protocolo), ou com 1 se algo falhar antes. É o que convém antes de suspender: a
suspensão só acontece com a tela já bloqueada.

Se já houver outra tela de bloqueio ativa, o compositor recusa o bloqueio (evento
`finished`) e o rime-lock sai com código 1 e uma mensagem, em vez de ficar parado.

Diagnóstico: `RIME_LOCK_DEBUG=1 rime-lock` registra na saída de erro cada tecla recebida
(só o tipo e o monitor), o tamanho da senha e os redesenhos. O conteúdo digitado nunca é
registrado.

## Segurança

- **Antes de bloquear**, o programa confere se o serviço PAM existe
  (`/etc/pam.d/<pam-service>`). Sem ele o PAM usaria o serviço `other`, que recusa tudo,
  e a tela nunca mais desbloquearia; nesse caso o rime-lock sai com erro sem bloquear.
- Só a etapa `auth` do PAM é usada (como no swaylock): a etapa `account` poderia recusar,
  por exemplo, quem está com a senha expirada.
- **Buffer da senha** (`src/secret.rs`): uma página de memória anônima, reservada uma vez,
  com até 512 bytes de texto (UTF-8) e sempre terminada em nulo. Digitar acima do limite
  ou um nulo é recusado por inteiro; nada é cortado em silêncio. O PAM lê a senha direto
  desse buffer, sem outra cópia. Backspace zera os bytes do caractere apagado (os vários
  bytes de um "ç" ou de um emoji inclusive); Esc, Ctrl+U e a conferência zeram o buffer
  inteiro, com escritas que o compilador não elimina. Não há formato de depuração nem
  cópia que mostre o conteúdo.
- **Fora da memória e de core dumps**: o buffer é travado com `mlock` (não vai para o swap)
  e marcado com `MADV_DONTDUMP`. Se o limite de memória travada (`RLIMIT_MEMLOCK`) não
  permitir o `mlock`, o bloqueio segue sem ele.
- **Processo não dumpável**: antes de bloquear, o rime-lock marca o próprio processo com
  `PR_SET_DUMPABLE = 0`. O kernel não grava core dump dele, e outros processos do usuário
  não leem sua memória por `ptrace` ou `/proc/<pid>/mem`. O filho do `--daemonize` herda a
  marca. Efeito colateral: os arquivos em `/proc/self/` passam a pertencer a root; o
  programa não lê esses arquivos. Se a marca não puder ser aplicada, sai um aviso e o
  bloqueio acontece do mesmo jeito.
- **Limites**: as cópias que o iced faz de cada tecla nos eventos não são apagadas pelo
  rime-lock. A cópia entregue ao PAM é zerada pelo programa só quando a resposta é liberada
  por erro; nas demais, a liberação é feita pela biblioteca do PAM.
- Avisos do PAM (ex.: conta bloqueada pelo `pam_faillock` após várias tentativas) aparecem
  abaixo do campo.

## Configuração

`~/.config/rime-lock/rime-lock.conf` (veja `rime-lock --print-default`). O que não estiver no
arquivo usa o padrão embutido. Sintaxes comuns (cor com opacidade, lados, cantos, sombra, fonte):
veja o README do rime-calendar, que as descreve.

Aparência (só cores, tamanhos e posições; comportamento, teclas e PAM não mudam com elas):

- `[general] position`: onde o conjunto (relógio, data, usuário, campo e mensagens) fica:
  `top-left`, `top`, `top-right`, `left`, `center` (padrão), `right`, `bottom-left`, `bottom`
  ou `bottom-right`. `margin` (padrão `0`) afasta o conjunto da borda, só nos lados em que ele
  encosta. `spacing` é o espaço entre as partes e `clock-date-spacing` (padrão 16) o espaço
  entre o relógio e a data.
- `[general] clock-format` com `\n` (barra e n, dois caracteres no `.conf`) quebra a linha:
  `clock-format = "%H\n%M"` mostra as horas em cima dos minutos.
- `[panel]`: cartão atrás do relógio, da data, do usuário e do campo: `background`, `border`,
  `border-width`, `radius`, `padding`, `shadow`. No padrão é transparente e sem espaço.
- `[clock]`, `[date]`, `[user]`, `[message]`: `font` (vazia = a do programa), `font-size`,
  `font-weight` e cor. `[clock] line-height` é a altura de linha do relógio (fator, por exemplo
  `1.0` aperta o relógio empilhado; vazia = 1,3, o padrão do iced).
- `[background]`: `image`, `dim` (escurecimento, 0 a 1), `dim-color` (vazia = preto) e `blur`.
  `rime-bg` e `image` escolhem a imagem como antes.
- `[input]`: `width`, `height`, `radius` (cantos), `shadow`, `border-width` e as cores de borda;
  `alignment` (`left`, `center` ou `right`: texto e bolinhas dentro do campo); `padding` (espaço
  interno dos lados; vazio = metade da altura); `show-input-when-empty` (false esconde o campo
  enquanto ele está vazio e ocioso, o espaço fica reservado); as bolinhas da senha:
  `dot-size` (vazio = 60% do tamanho do texto), `dot-spacing` (vazio = 60% de uma bolinha),
  `dot-radius` (vazio = círculo) e `dot-color` (vazio = `foreground`); `feedback-scale` é quanto a
  bolinha nova cresce no salto.
- `[message]`: `checking-text` ("Verificando…"), `caps-lock-text` ("Caps Lock ativado"),
  `wrong-text` ("Senha incorreta") e `box-width` / `box-height`, a caixa reservada para as
  mensagens (vazias = 1,5 × a largura do campo e 4,2 × o tamanho do texto). Com `position` à direita
  ou à esquerda, defina `box-width` igual a `[input] width` para o conjunto encostar na margem. A caixa cresce se a
  mensagem for mais alta, então nada é cortado. `line-gap` (padrão 4) é o espaço entre a mensagem
  de erro e a de Caps Lock.

Textos e comportamento:

- `[general] pam-service`: padrão `login`.
- `[general] clock-format` / `date-format` / `locale`: formatos do strftime; nomes de dias
  e meses no idioma de `LC_TIME`/`LANG` ou de `locale`.
- `[background] rime-bg`: com `true` (padrão), usa a imagem que o rime-bg está mostrando, lida de
  `~/.local/state/rime-bg/current` (a do primeiro monitor, em ordem de nome). Se o arquivo não
  existir ou não indicar nenhuma imagem existente, vale `image`. A imagem é lida da cópia pronta
  que o rime-bg grava (`~/.local/state/rime-bg/lock.rgba`, já decodificada e no tamanho da tela),
  então aparece junto com o campo de senha e o relógio. Sem cópia válida, a imagem é decodificada
  no primeiro desenho e pode aparecer um pouco depois.
- `[background] blur`: desfoque da imagem, em pixels da tela (`0`, o padrão, desliga).
  Para ficar barato, a imagem é reduzida a 1/4 em cada dimensão e desfocada com raio
  proporcional; o desfoque esconde a ampliação ao cobrir a tela, e a textura enviada à
  GPU fica 16 vezes menor. Com a cópia do rime-bg, o desfoque é feito antes de bloquear
  (cerca de 40 ms numa tela 3440x1440, em `--release`) e o fundo aparece junto com o
  resto. Sem a cópia, a imagem original é decodificada e desfocada em segundo plano: a
  tela bloqueia na hora, só com a cor, e o fundo aparece depois. Com `RIME_LOCK_DEBUG=1`,
  o tempo do desfoque vai para a saída de erro.
- `[input] border-*`: a cor da borda indica o estado (vazio, digitando, conferindo, erro).
- `[input] feedback`: a cada tecla digitada, a bolinha nova nasce maior e encolhe até o
  tamanho normal; `feedback = 0` desliga.
- `[input] shake` / `shake-distance`: duração e deslocamento do tremor; `shake = 0` desliga.
- `[general] show-caps-lock` e `[message] color` / `warning`: aviso de Caps Lock e as cores.

## Com o niri

```kdl
binds {
    Mod+Alt+L allow-when-locked=true { spawn "rime-lock"; }
}
```

`allow-when-locked=true` deixa o atalho funcionar com a tela bloqueada. Se o rime-lock
morrer, o compositor mantém a tela bloqueada, sem interface; o atalho abre outro rime-lock,
que assume o bloqueio. Com um bloqueio já ativo, o segundo é recusado e sai com código 1.

No `[before-sleep]` do rime-idle, use `~/.cargo/bin/rime-lock --daemonize`: as unidades do systemd do usuário não têm `~/.cargo/bin` no PATH.
