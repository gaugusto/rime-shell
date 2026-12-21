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
| `rime-osd brightness up` / `down` | Sobe ou desce o brilho de **cada** monitor pelo `step` do `.conf` (padrão 5). |
| `rime-osd brightness +5` / `-5` | Passo explícito, também por monitor. |
| `rime-osd brightness 40` | Vai para 40% em todos os monitores. |
| `rime-osd brightness` | Imprime o brilho do monitor com foco (erro se ainda não foi lido). |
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
| `BrightnessStep(i32 percent)` | Muda o brilho de cada monitor em `percent` sobre o próprio valor (ex.: `+5`, `-5`), limitado a 0–100 em cada um. |
| `SetBrightness(u32 percent)` | Vai para o valor absoluto, igual em todos os monitores (limitado a 100). |
| `Brightness() -> u32` | Brilho do monitor com foco (ou do primeiro configurado, se o foco não for um deles); erro enquanto os monitores não foram lidos. |

```sh
busctl --user call org.rimeshell.Osd /org/rimeshell/Osd org.rimeshell.Osd BrightnessStep i 5
```

## Brilho com DDC/CI

- **Monitores**: os barramentos são casados com as saídas (`DP-1`, `DP-2`…) pela EDID. Só
  entram barramentos de placa de vídeo (nome com `NVIDIA`, `AMDGPU` ou `i915`); os SMBus da
  placa-mãe nunca são tocados. Uma EDID igual à de outro barramento, ou um barramento
  reclamado por duas saídas, fica de fora com aviso no log.
- **Leitura**: ao iniciar, numa thread própria, o daemon lê o brilho de cada monitor. O
  OSD mostra o valor do monitor com foco no niri (ou do primeiro configurado, se o foco não
  for um deles). Monitor que não responde ao DDC/CI gera um aviso uma vez
  e é ignorado.
- **Passo por monitor**: `+5` soma 5 ao valor de **cada** monitor, sobre o próprio valor
  (DP-1 em 100 e DP-2 em 50 viram 100 e 55), e cada um para no seu limite (0 ou 100). O valor
  absoluto (`SetBrightness`) vai igual para todos.
- **Escrita**: cada monitor tem o seu alvo (porcentagem). Apertos rápidos substituem o alvo
  pendente daquele monitor: só o último é escrito, com cerca de 50 ms entre os comandos, e um
  monitor cujo valor já é o alvo não é regravado. O OSD aparece na hora com o valor do
  monitor com foco, sem esperar o monitor.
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

## Configuração

`~/.config/rime-osd/rime-osd.conf` (o padrão está em [`rime-osd.conf`](rime-osd.conf);
`rime-osd --print-default` mostra). Cores só pelo nome da paleta; a mudança de tema e de
`colors.conf` recarrega ao vivo.

| Seção | Chaves principais |
|---|---|
| `[general]` | `timeout` (1.5s), `position` (bottom, center, top), `margin` (96), `monitor` (focused ou um nome, como `DP-1`) |
| `[window]` | `width`, `padding`, `radius`, `border-width`, `background`, `border`, `foreground`, `font`, `font-size`, `font-weight`, `icon-size`, `spacing` |
| `[bar]` | `height`, `radius`, `background` (trilho), `foreground` (preenchimento), `over-foreground` (acima de 100%) |
| `[volume]` | `show`, `muted-foreground` |
| `[brightness]` | `show`, `step` (1–50), `outputs` (`all`, `none` ou `DP-1, DP-2`) |

`outputs = none` não toca em monitor nenhum: o brilho é simulado a partir de 50%, para testar
o OSD. `monitor = focused` usa o monitor com foco no niri (consultado quando o OSD aparece).

## Testes

```sh
cargo test -p rime-osd
cargo run -p rime-osd -- --check-config
```

Os testes cobrem os pacotes DDC (checksum, resposta, porcentagem e valor bruto), o casamento
de EDIDs, a seleção de saídas, o passo por monitor e o valor mostrado, a decisão de mostrar o OSD do volume e as
opções de linha de comando.
