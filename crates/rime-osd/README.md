# rime-osd

OSD do rime-shell: um indicador temporário com ícone, barra de nível e porcentagem, que
aparece embaixo e no centro da tela quando o **volume** ou o **brilho** mudam. Não precisa de
atalho para o volume: qualquer mudança no sink padrão (teclas de mídia, rolagem na rime-bar,
pavucontrol) mostra o OSD. O brilho passa pelo `rime-osd brightness`, que os atalhos do niri
chamam.

- Volume: acompanha o sink padrão pela libpulse (PulseAudio ou pipewire-pulse). Mostra o OSD
  só quando o volume ou o mudo muda de fato; não mostra na conexão inicial, numa reconexão
  nem quando a saída padrão troca. Acima de 100% (até 150%) a barra fica cheia na cor
  `over-foreground` e o texto mostra o valor real.
- Brilho: DDC/CI próprio (sem `ddcutil`) sobre `/dev/i2c-N`, com leitura do brilho ao
  iniciar e escrita só do último valor pedido.

## Instalação e serviço

```sh
cargo install --path crates/rime-osd
cp config/systemd/rime-osd.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user add-wants niri.service rime-osd.service
systemctl --user restart rime-osd      # depois de um cargo install
journalctl --user -u rime-osd -f
```

A unidade é `Type=dbus`: fica pronta quando ocupa `org.rimeshell.Osd`. Não use
`spawn-at-startup` para o daemon no niri (rodaria duas vezes).

## Linha de comando

| Comando | Efeito |
|---|---|
| `rime-osd` | Roda o daemon (é o que o serviço executa). |
| `rime-osd brightness up` / `down` | Sobe ou desce o brilho pelo `step` do `.conf` (padrão 5), no alvo. |
| `rime-osd brightness +5` / `-5` | Passo explícito, no alvo. |
| `rime-osd brightness 40` | Vai para 40%, no alvo. |
| `rime-osd brightness` | Imprime o brilho do alvo (erro se ainda não foi lido). |
| `rime-osd brightness --output DP-2 +5` | Escolhe a saída pelo nome (aceita em qualquer ordem com o valor). |
| `rime-osd brightness --all -5` | Todos os monitores: o passo vale para cada um sobre o próprio valor; com valor absoluto, igual para todos. |

**Alvo**: sem `--output` nem `--all`, o brilho muda **só o monitor com foco** no niri (consultado
no momento do pedido). Se o foco não for um monitor casado (ou for desconhecido), usa o primeiro
da lista e avisa uma vez no log. `--output NOME` com um nome que não é um monitor casado é erro.
O OSD aparece no monitor que mudou e mostra o valor dele; com `--all`, aparece no monitor com
foco e mostra o valor dele.
| `rime-osd --probe` | Lista barramento → saída → brilho atual/máximo. Só lê. |

Os comandos de brilho falam com o daemon pelo D-Bus. Se ele não estiver rodando, a CLI sai
com erro (`rime-osd: o rime-osd não está rodando`, código 1) e **não** mexe no monitor.

### Atalhos sugeridos no niri

No `config.kdl` do niri (ajuste o caminho se o `cargo` não instalar em `~/.cargo/bin`):

```kdl
binds {
    XF86MonBrightnessUp   { spawn "rime-osd" "brightness" "up"; }
    XF86MonBrightnessDown { spawn "rime-osd" "brightness" "down"; }
    // Alternativa, sem tecla de brilho no teclado:
    Mod+F12 { spawn "/home/USUARIO/.cargo/bin/rime-osd" "brightness" "+5"; }
    Mod+F11 { spawn "/home/USUARIO/.cargo/bin/rime-osd" "brightness" "-5"; }
}
```

O volume não precisa de atalho novo: os atalhos de `wpctl set-volume` e `wpctl set-mute`
que já existem mostram o OSD sozinhos.

## Interface D-Bus

Nome `org.rimeshell.Osd`, objeto `/org/rimeshell/Osd`, interface `org.rimeshell.Osd`:

| Método | Efeito |
|---|---|
| `BrightnessStep(i32 percent, s alvo)` | Muda o brilho das saídas do alvo em `percent` sobre o próprio valor de cada uma (ex.: `+5`), limitado a 0–100. |
| `SetBrightness(u32 percent, s alvo)` | Vai para o valor absoluto nas saídas do alvo (limitado a 100). |
| `Brightness(s alvo) -> u32` | Brilho da saída do alvo; para o foco e `*`, a do monitor com foco. Erro enquanto os monitores não foram lidos. |

O alvo é uma string: `""` é o monitor com foco, `"*"` todos, e qualquer outro é o nome da saída
(ex.: `DP-2`). Alvo desconhecido ou sem brilho lido vira erro devolvido ao cliente.

```sh
busctl --user call org.rimeshell.Osd /org/rimeshell/Osd org.rimeshell.Osd BrightnessStep is 5 DP-2
busctl --user call org.rimeshell.Osd /org/rimeshell/Osd org.rimeshell.Osd SetBrightness us "" 40
```

## Brilho com DDC/CI

- **Monitores**: os barramentos são casados com as saídas (`DP-1`, `DP-2`…) pela EDID. Só
  entram barramentos de placa de vídeo (nome com `NVIDIA`, `AMDGPU` ou `i915`); os SMBus da
  placa-mãe nunca são tocados. Uma EDID igual à de outro barramento, ou um barramento
  reclamado por duas saídas, fica de fora com aviso no log.
- **Leitura**: ao iniciar, numa thread própria, o daemon lê o brilho de cada monitor. Monitor
  que não responde ao DDC/CI gera um aviso uma vez e é ignorado.
- **Alvo**: o pedido escolhe as saídas (foco, uma pelo nome ou todas). Só essas são alteradas;
  as outras ficam como estão.
- **Passo por monitor**: `+5` soma 5 ao valor de cada saída do alvo, sobre o próprio valor
  (DP-1 em 100 e DP-2 em 50 viram 100 e 55 com `--all`), e cada uma para no seu limite (0 ou
  100). O valor absoluto vai igual para as saídas do alvo.
- **Escrita**: cada monitor tem o seu alvo (porcentagem). Apertos rápidos substituem o alvo
  pendente daquele monitor: só o último é escrito, com cerca de 50 ms entre os comandos, e um
  monitor cujo valor já é o alvo não é regravado. O OSD aparece na hora, sem esperar o monitor.
- **Falha na escrita**: se o monitor não aceita o valor, a escrita é repetida até 3 vezes no
  total, reabrindo `/dev/i2c-N` antes de cada nova tentativa (uma reabertura que falha conta como
  tentativa perdida). Se todas falham, o monitor **continua** na lista e o próximo pedido tenta de
  novo. O daemon recebe a falha e volta o valor mostrado ao que está no monitor, mas só se a saída
  ainda estiver no alvo que falhou: um pedido mais novo não é desfeito. O aviso no log sai uma vez
  por sequência de falhas de cada monitor; quando volta a funcionar, uma nova sequência avisa de novo.
- **Diagnóstico**: `rime-osd --probe` mostra o que foi casado e o brilho de cada monitor,
  sem escrever nada. Use-o antes de colocar `outputs` com nomes na configuração.

Limitações:

- O brilho só muda pelo daemon. Se você mexer nos botões do monitor, o OSD mostra o valor
  lido ao iniciar até o próximo passo (o daemon não relê).
- Nem todo monitor implementa DDC/CI, e alguns desligam o canal no menu do monitor. Sem
  resposta, o brilho fica indisponível e os passos não fazem nada (com aviso no log).
- Os monitores precisam estar ligados quando o daemon inicia: os que não respondem nesse
  momento não entram.
- O usuário precisa poder abrir `/dev/i2c-N` (grupo `i2c`).
- Uma falha de escrita só é tentada de novo no próximo pedido: o daemon não repete sozinho. Enquanto
  isso, o OSD mostra o último valor que de fato ficou no monitor.

## Configuração

`~/.config/rime-osd/rime-osd.conf` (o padrão está em [`rime-osd.conf`](rime-osd.conf);
`rime-osd --print-default` mostra). O padrão reproduz o visual de sempre; cada chave está
comentada no arquivo. Cores só pelo nome da paleta (`surface 85%` dá opacidade). Fundo e borda
vazios (`background = ""`) são transparentes, não pretos.

Ao salvar o `.conf`, o tema, as cores e o perfil, o daemon relê a aparência: se o OSD está na
tela, ele é atualizado no lugar, na nova posição e tamanho (o tempo de exibição continua). Só
muda de monitor (ao mudar `[general] monitor`) é que a superfície é recriada. Exigem reiniciar
o rime-osd: **ligar** `[volume] show` (o observador do volume começa na partida) e mudar
`[brightness] outputs` (os barramentos DDC/CI são abertos na partida). Desligar `[volume] show`
vale na hora.

| Seção | Chaves principais |
|---|---|
| `[general]` | `timeout` (1.5s), `position` (`top-left`, `top`, `top-right`, `left`, `center`, `right`, `bottom-left`, `bottom`, `bottom-right`), `margin` (96; 1 valor ou 2: vertical horizontal; `center` ignora), `monitor` (focused ou um nome, como `DP-1`; vale para o OSD de volume) |
| `[window]` | `orientation` (`horizontal` ou `vertical`), `width`, `height` (0 = a do conteúdo), `padding` e `radius` (1, 2 ou 4 valores), `border-width`, `background`, `border`, `foreground`, `icon-color`, `text-color`, `font`, `font-size`, `font-weight`, `icon-size`, `spacing`, `show-icon`, `show-bar`, `show-text`, `text-width` (largura reservada à porcentagem), `text-format` (`{value}` é o número), `shadow`, `shadow-blur`, `shadow-offset` |
| `[bar]` | `height`, `radius`, `fill-radius` (só contínua), `background` (trilho), `foreground` (preenchimento), `over-foreground` (acima de 100%), `border-width`, `border`, `segments` (0 = contínua; N = N blocos iguais, todos desenhados), `segment-spacing` |
| `[volume]` | `show`, `muted-foreground` (ícone, barra e texto no mudo), `muted-text` (texto no mudo, `mudo`) |
| `[brightness]` | `show`, `step` (1–50), `outputs` (`all`, `none` ou `DP-1, DP-2`) |

Barra segmentada: os N blocos ficam sempre na tela, acesos ou apagados, com o mesmo espaçamento e os
mesmos cantos. O nível arredonda para o bloco inteiro mais próximo; qualquer valor acima de 0 acende
pelo menos um bloco. Na vertical os blocos acendem de baixo para cima.

Posições: as nove combinações de canto, meio da borda e centro. Em `center` a janela fica no
meio da tela, sem borda presa. A vertical põe o ícone em cima, a barra de pé (cresce de baixo) e
a porcentagem embaixo; sem `height`, ela tem 200 px de altura.

A sombra (`shadow`) faz a superfície ficar maior que a janela pela folga da sombra, e a margem
desconta essa folga: a janela fica no mesmo lugar, com ou sem sombra. O OSD não recebe cliques,
então a sombra não interfere no que está embaixo.

`[brightness] outputs` é o conjunto de monitores que o brilho pode atingir: um alvo (foco, nome
ou `--all`) só alcança as saídas listadas e casadas. `outputs = none` não toca em monitor
nenhum: o brilho é simulado a partir de 50%, para testar o OSD. Um nome na lista que não tem
barramento DDC/CI é avisado no log e ignorado.

`[general] monitor` define onde aparece o OSD de **volume** (`focused` = o monitor com foco no
niri, consultado quando o OSD aparece). O OSD de **brilho** aparece no monitor que mudou
(o alvo; com `--all`, no monitor com foco).

## Testes

```sh
cargo test -p rime-osd
cargo run -p rime-osd -- --check-config
```

Os testes cobrem os pacotes DDC (checksum, resposta, porcentagem e valor bruto), o casamento
de EDIDs, a seleção de saídas, a escolha do alvo (foco, nome, todos), o passo por monitor e o valor mostrado, a decisão de mostrar o OSD do volume e as
opções de linha de comando, e a configuração (posições e margens, a folga da sombra, a vertical e a
barra segmentada, as chaves novas, o padrão sem avisos e os valores inválidos). A escrita com falhas (repetição com reabertura, falha total, falha
de uma saída sem afetar a outra, reabertura que falha, coalescência dos alvos e a reversão no
daemon só quando o alvo ainda é o atual) roda com um barramento falso, sem `/dev/i2c-*`.
