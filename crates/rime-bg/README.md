# rime-bg

Plano de fundo do rime-shell para o niri. Mostra uma imagem na camada de fundo
(layer-shell `background`) de cada monitor, ou as imagens de uma pasta, trocando de
tempos em tempos. Os monitores vêm do IPC do niri, como no rime-bar: um monitor novo
ganha plano de fundo sozinho.

## Uso

```sh
rime-bg                   # roda em primeiro plano (a unidade do systemd usa assim)
rime-bg --check-config    # confere a configuração
```

Com a sessão, pela unidade do systemd `rime-bg.service` (veja [Iniciar com a sessão](../../README.md#iniciar-com-a-sessão)).

No niri:

```kdl
// Opcional: o plano de fundo também aparece atrás da visão geral (overview).
layer-rule {
    match namespace="^rime-bg$"
    place-within-backdrop true
}
```

## Trocar o plano de fundo

Edite `~/.config/rime-bg/rime-bg.conf` e salve: o arquivo é observado pelo inotify (sem
polling) e relido quando muda. Se ele for um link simbólico (dotfiles), o destino real
também é observado. A imagem atual fica na tela até a nova estar pronta, sem
piscar.

As cores vêm da paleta (tema selecionado e `colors.conf`) e recarregam ao vivo: trocar o
tema ou editar o `colors.conf` atualiza o fundo sem reiniciar. A sequência de imagens de
uma pasta não recomeça por isso; só muda se a imagem, o intervalo ou a ordem mudarem.

```conf
[background]
image = ~/.config/backgrounds/dunes2.png   # arquivo ou pasta
mode = fill                               # fill, fit, stretch ou center
color = background                        # cor da paleta atrás da imagem
interval = 30m                            # com uma pasta: troca nesse intervalo (0 não troca)
order = random                            # com uma pasta: sequential ou random

[output.DP-1]                             # opcional: outro plano de fundo num monitor
image = ~/.config/backgrounds/barco.jpg
```

- `fill` cobre a tela inteira e corta o que sobra; `fit` mostra a imagem inteira, com
  faixas na `color`; `stretch` estica sem manter a proporção; `center` usa o tamanho
  original, centralizada.
- Em `[output.NOME]`, o que não for escrito vem de `[background]`. Os nomes dos
  monitores aparecem em `niri msg outputs`.
- Pastas: só os arquivos de imagem da própria pasta (sem subpastas), em ordem
  alfabética ou ao acaso. Formatos: PNG, JPEG, WebP, GIF (o primeiro quadro), BMP,
  TIFF, TGA e QOI. Imagens novas entram na lista sem interromper a atual; se a atual
  for removida, passa para a seguinte. Pasta que fica vazia mostra só a cor até chegar
  uma imagem.
- Um arquivo de imagem trocado no mesmo caminho (por exemplo, copiado por cima) é
  mostrado de novo, com a mesma transição suave. Se ele ainda estiver sendo copiado e
  não abrir, o aviso vai para a saída de erro e a próxima mudança tenta de novo.
- Imagem configurada que não existe quando o programa inicia é ignorada, como sempre;
  ela passa a valer quando o `.conf` for salvo de novo.
- Um arquivo que não abre gera um aviso na saída de erro e o plano de fundo anterior
  continua.

## Detalhes

- O fundo ignora as zonas reservadas (`exclusive_zone = -1`): fica atrás da barra, na
  tela inteira. É também o que o niri exige para `place-within-backdrop`.
- Cliques e rolagem passam direto: o fundo não captura nada.
- As imagens são decodificadas numa thread. Monitores com a mesma imagem compartilham
  a decodificação.
- O iced envia imagens grandes à GPU em segundo plano e não as desenha até lá. Por
  isso, por 3 s depois de cada troca, a imagem anterior continua desenhada por baixo
  da nova.
- A imagem de cada monitor fica registrada em `~/.local/state/rime-bg/current`, uma
  linha por monitor (`NOME<tab>/caminho/da/imagem`, em ordem de nome). O rime-lock lê
  esse arquivo para usar o mesmo plano de fundo (chave `[background] rime-bg`).
- Para o rime-lock mostrar o fundo sem atraso, a imagem do primeiro monitor (em ordem de
  nome) também é gravada em `~/.local/state/rime-bg/lock.rgba`, já decodificada e no
  tamanho do maior monitor (RGBA cru, cobrindo a tela e cortada ao centro). A cópia é
  gerada numa thread à parte quando a imagem ou os monitores mudam, e é descartada pelo
  rime-lock se o arquivo de origem mudar depois (caminho, data ou tamanho diferentes).
