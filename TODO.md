# TODO

## rime-bar

- [x] Módulo de áudio: volume e mudo da saída padrão; rolar muda o volume, clique
      alterna o mudo.
- [x] Calendário: programa próprio (rime-calendar), aberto pelo clique esquerdo na data
      da barra ou pelo atalho do niri (Mod+Alt+C).
- [x] Módulo de uso de CPU/memória: porcentagem de uso da CPU e da memória,
      atualizada de tempos em tempos (`cpu` e `memory`, com `interval`).
- [x] OSD: indicador visual temporário (ícone + barra de nível) ao alterar o volume e o
      brilho da tela, inclusive pelas teclas de mídia. Virou o programa próprio rime-osd
      (volume pelo sink padrão; brilho por DDC/CI com `rime-osd brightness`).
- [x] Módulo de temas: ícone de paleta que abre um menu com os temas, cada um com seis
      quadradinhos de prévia das cores; clicar aplica o tema em todo o rime-shell.
- [x] Recarga das cores ao vivo ao trocar o tema, preservando o estado dos módulos
      (relógio, workspaces, notificações).
- [x] Barras no monitor certo depois que um monitor desliga e volta (cópia corrigida do
      `layershellev` em `vendor/` e recriação das superfícies fechadas pelo compositor).

## Temas de cores

- [x] Temas em `~/.config/rime-shell/themes/`, tema escolhido em
      `~/.local/state/rime-shell/theme`; paleta em camadas: padrão → tema → `colors.conf`
      (só ajustes).
- [x] Temas embutidos: tokyonight-storm (padrão), catppuccin-mocha, gruvbox-dark, nord e
      dracula.
- [x] Aviso de mudança por inotify no rime-core (feature `watch`), ignorando arquivos
      só abertos ou lidos; usado pela rime-bar, pelo rime-bg e pelo rime-notify.
- [ ] Rever o traço solto no canto superior direito da borda do menu de temas, se
      voltar a aparecer (causa não encontrada).

## Novos programas

- [x] Menu de energia (rime-power): menu em tela inteira com as opções de sair da
      sessão (logout), suspender, reiniciar e desligar o sistema.
