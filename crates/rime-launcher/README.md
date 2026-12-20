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
