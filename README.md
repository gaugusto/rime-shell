# rime-shell

Conjunto de programas para o desktop Wayland (pensado para o [niri](https://github.com/YaLTeR/niri)), escritos em Rust com [iced](https://iced.rs).

| Programa | Função | Estado |
|---|---|---|
| `rime-launcher` | Launcher de aplicativos com modo dmenu | ✅ pronto (ex-rauncher) |
| `rime-notify` | Servidor de notificações (`org.freedesktop.Notifications`) | ✅ pronto, com central de notificações |
| `rime-lock` | Bloqueio de tela com senha (ext-session-lock-v1 + PAM) | ✅ pronto |
| `rime-idle` | Executa comandos após um tempo sem uso (ext-idle-notify-v1) | ✅ pronto |
| `rime-bar` | Barra modular para o niri | ✅ módulos: workspaces, áudio, relógio, notificações, temas, CPU e memória |
| `rime-bg` | Plano de fundo: imagem ou pasta de imagens em cada monitor | ✅ pronto |
| `rime-calendar` | Calendário mensal: um atalho abre e fecha (instância única pelo D-Bus) | ✅ pronto |
| `rime-power` | Menu de energia em tela inteira: sair, suspender, reiniciar, desligar (um atalho abre e fecha) | ✅ pronto |
| `rime-osd` | OSD de volume e brilho (ícone, barra e porcentagem); brilho por DDC/CI próprio | ✅ pronto |

## Estrutura

```
rime-shell/
├── Cargo.toml                 workspace (versões e dependências compartilhadas)
├── config/colors.conf         modelo dos ajustes de cores do usuário (comentado)
├── config/themes/             temas embutidos: catppuccin-mocha, dracula, gruvbox-dark, nord, tokyonight-storm
├── config/profiles/           perfis embutidos: compacto, ilhas, padrao, vitrine
├── config/systemd/            unidades do systemd do usuário (rime-notify, rime-bar, rime-idle, rime-bg, rime-osd)
└── crates/
    ├── rime-core/             biblioteca comum: formato .conf, caminhos XDG, paleta, CLI
    ├── rime-launcher/         rime-launcher.conf + src/
    ├── rime-notify/           rime-notify.conf  + src/
    ├── rime-lock/             rime-lock.conf    + src/
    ├── rime-idle/             rime-idle.conf    + src/
    ├── rime-bar/              rime-bar.conf     + src/
    ├── rime-bg/               rime-bg.conf      + src/
    ├── rime-calendar/         rime-calendar.conf + src/
    ├── rime-power/            rime-power.conf    + src/
    └── rime-osd/              rime-osd.conf      + src/
vendor/iced_layershell/        cópia com correção (veja vendor/README.md)
vendor/iced_sessionlock/       cópia com a mesma correção
vendor/sessionlockev/          cópia com os eventos locked/finished do bloqueio
vendor/layershellev/           cópia que espera o nome do output antes de criar a superfície
```

Cada programa embute o seu `.conf` padrão (`crates/<programa>/<programa>.conf`), que é ao mesmo tempo a documentação das opções e a referência para detectar chaves desconhecidas.

## Configuração

| Arquivo | Conteúdo |
|---|---|
| `~/.config/rime-shell/themes/NOME.conf` | **Temas de cores**: um arquivo por tema (criados na primeira execução: `catppuccin-mocha`, `dracula`, `gruvbox-dark`, `nord`, `tokyonight-storm`) |
| `~/.local/state/rime-shell/theme` | Nome do tema selecionado (uma linha, sem `.conf`) |
| `~/.config/rime-shell/profiles/NOME.conf` | **Perfis de aparência**: um arquivo por perfil (criados na primeira execução: `compacto`, `ilhas`, `padrao`, `vitrine`) |
| `~/.local/state/rime-shell/profile` | Nome do perfil selecionado (uma linha, sem `.conf`) |
| `~/.config/rime-shell/colors.conf` | **Ajustes** de cores do usuário, por cima do tema, compartilhados por todos os programas |
| `~/.config/<programa>/<programa>.conf` | Opções de cada programa (tamanhos, fontes, comportamento) |

Regras comuns:

- **Cores num lugar só.** Os `.conf` dos programas não aceitam cores literais: só nomes da paleta (`background = surface`). Trocar o tema de todo o conjunto é trocar o tema selecionado; ajustes finos vão no `colors.conf`. Para uma cor nova, acrescente-a à paleta (`purple = #9d7cd8`) e use o nome.
- **Camadas.** O padrão embutido vale primeiro e o arquivo do usuário por cima, então basta escrever o que muda. Um valor inválido gera aviso e o padrão é mantido.
- **Fonte.** Com `font = ""` (o padrão), os programas usam a família que o fontconfig escolhe para "sans-serif" (a mesma de `fc-match sans-serif`).
- **Primeira execução.** Os arquivos que não existirem são criados com o conteúdo padrão, comentado.
- **Avisos.** Seções ou chaves desconhecidas e valores inválidos aparecem na saída de erro com `arquivo:linha`.

Formato:

```conf
# comentário (ou ; no início da linha)
[seção]
chave = valor          # comentário no fim da linha precisa de espaço antes e depois do #
texto = "com # dentro" # aspas são opcionais e removidas

[seção.subseção]       # nomes podem ter pontos, ex.: [row.selected], [timeout.lock]
```

Valores comuns: tamanhos em pixels (`12` ou `12px`), `padding` com um ou dois valores (vertical horizontal), booleanos (`true`/`false`), durações (`500ms`, `30s`, `5m`, `1h30m`), listas separadas por vírgula.

### Temas de cores

A paleta é montada em três camadas, da menor para a maior prioridade:

1. **padrão embutido**: o tema `tokyonight-storm` do binário;
2. **tema selecionado**: `~/.config/rime-shell/themes/NOME.conf`;
3. **ajustes**: `~/.config/rime-shell/colors.conf`, que sobrepõe o tema.

Um tema é um `.conf` com a seção `[colors]`. Os temas embutidos são gravados em `themes/` na primeira execução (um arquivo que já existe nunca é alterado); para criar outro, copie um deles e ajuste as cores. O tema selecionado fica em `~/.local/state/rime-shell/theme`. Sem seleção, vale `tokyonight-storm`; se o selecionado não existir, aparece um aviso e vale o padrão.

Nomes de cores de todo tema: `background`, `surface`, `surface-alt`, `selection`, `overlay`, `foreground`, `foreground-dim`, `muted`, `subtle`, `border`, `border-focus`, `accent`, `accent-alt`, `info`, `success`, `warning`, `error`. Uma cor pode apontar para outra (`border-focus = accent`). Um nome que o tema não define usa o valor do padrão embutido.

O `rime-core` oferece o aviso de mudança de aparência (tema, cores, perfil e os `.conf` das pastas; feature `watch`, sem polling). A rime-bar, o rime-bg, o rime-notify e o rime-osd usam esse aviso e recarregam as cores ao vivo; os demais programas leem as cores ao iniciar.

### Perfis

Um perfil muda a aparência dos programas (formatos, textos, posição, tamanhos, fontes, ordem de módulos e tempos de animação) sem tocar nos seus `.conf`. Ele é um arquivo `~/.config/rime-shell/profiles/NOME.conf` com seções `[programa.secao]`:

```conf
[profile]
description = "Barra flutuante com módulos em pílulas"

[rime-bar.bar]
height = 40

[rime-notify.popup]
radius = 18
```

As camadas são: padrão embutido → `.conf` do usuário → perfil selecionado, que vale por cima. O selecionado fica em `~/.local/state/rime-shell/profile`; sem seleção, vale `padrao`, que só tem a descrição e não muda nada. Se o selecionado não existir, aparece um aviso e vale `padrao`.

Perfil não tem cores: chaves de cor aceitam só nomes da paleta, então qualquer tema serve em qualquer perfil. Chaves de comando, segurança, hardware e comportamento (por exemplo `left-click`, `pam-service` ou `timeout`) não valem no perfil: geram um aviso com `arquivo:linha` e são ignoradas. O `rime-idle` não aceita perfil. Um perfil com o mesmo nome em `profiles/` substitui o embutido; arquivos existentes nunca são sobrescritos.

### Opções comuns de linha de comando

| Opção | Descrição |
|---|---|
| `-c`, `--config ARQUIVO` | Usa outro `.conf` |
| `--check-config` | Valida configuração e cores e sai (código 0 sem avisos) |
| `--print-default` | Mostra o `.conf` padrão do programa |
| `-h`, `--help` / `-V`, `--version` | Ajuda / versão |

## Compilar e instalar

```sh
cargo build --release                       # todos os programas
cargo install --path crates/rime-launcher   # um programa em ~/.cargo/bin
cargo test --workspace && cargo clippy --workspace --all-targets
```

O GitHub Actions (`.github/workflows/ci.yml`) roda testes, clippy (com `-D warnings`) e `cargo audit`
em jobs separados, a cada push na `main` e a cada pull request.

## Iniciar com a sessão

Os programas que ficam rodando (rime-notify, rime-bar, rime-idle, rime-bg e rime-osd) têm unidades
do systemd do usuário em [`config/systemd/`](config/systemd/), ligadas ao `niri.service`:
sobem com o niri, param com ele (`PartOf=graphical-session.target`) e são reiniciadas se
caírem. Precisa do niri iniciado como serviço (`niri-session`, o padrão dos gerenciadores
de login), que passa `WAYLAND_DISPLAY` e `NIRI_SOCKET` para o systemd.

```sh
cargo install --path crates/rime-notify     # e os demais
cp config/systemd/*.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user add-wants niri.service rime-notify.service
systemctl --user add-wants niri.service rime-bar.service
systemctl --user add-wants niri.service rime-idle.service
systemctl --user add-wants niri.service rime-bg.service
systemctl --user add-wants niri.service rime-osd.service
```

As unidades chamam `%h/.cargo/bin/<programa>`. Não use também `spawn-at-startup` para
eles no niri (rodariam duas vezes). No dia a dia:

```sh
systemctl --user restart rime-bar           # depois de um cargo install, por exemplo
systemctl --user status rime-notify
journalctl --user -u rime-idle -f           # avisos e erros
```

- `rime-notify` é `Type=dbus`: o systemd o considera pronto quando ele ocupa
  `org.freedesktop.Notifications`.
- `rime-idle` usa `KillMode=process`: a tela de bloqueio que ele abre (`rime-lock
  --daemonize`) nasce dentro da unidade e assim não é encerrada se o rime-idle for
  reiniciado ou parado.
- O rime-lock não tem unidade: é aberto pelo rime-idle ou por um atalho.

## Planos por módulo

- **rime-notify**: feito (veja [`crates/rime-notify/README.md`](crates/rime-notify/README.md)). Central de notificações com histórico e "não perturbe" feitos.
- **rime-lock**: feito (veja [`crates/rime-lock/README.md`](crates/rime-lock/README.md)). Próximos passos: nenhum pendente.
- **rime-idle**: feito (veja [`crates/rime-idle/README.md`](crates/rime-idle/README.md)). As etapas `[timeout.*]` do arquivo do usuário substituem as padrão.
- **rime-bar**: feito (veja [`crates/rime-bar/README.md`](crates/rime-bar/README.md)). Módulos prontos: workspaces, áudio (volume e mudo da saída padrão), relógio (o clique abre o rime-calendar), notificações (contador da central), temas (menu que troca o tema de cores de todo o rime-shell) e CPU/memória (porcentagem de uso, lida por intervalo). Próximos: janela ativa, rede, bateria, bandeja e comandos próprios.
- **rime-osd**: feito (veja [`crates/rime-osd/README.md`](crates/rime-osd/README.md)). OSD de volume (acompanha o sink padrão, sem atalho novo) e de brilho (DDC/CI próprio, `rime-osd brightness up|down|N`, nome `org.rimeshell.Osd`).
- **rime-bg**: feito (veja [`crates/rime-bg/README.md`](crates/rime-bg/README.md)). Próximos passos possíveis: transição suave entre imagens e um comando para pular para a próxima imagem da pasta.

## Licença

MIT (veja [`LICENSE`](LICENSE)).

As cópias em `vendor/` (iced_layershell, iced_sessionlock, sessionlockev e layershellev) vêm do
projeto [waycrate/exwlshelleventloop](https://github.com/waycrate/exwlshelleventloop),
também MIT, com o aviso de copyright original em
[`vendor/LICENSE-exwlshelleventloop`](vendor/LICENSE-exwlshelleventloop). As correções
feitas aqui estão descritas em [`vendor/README.md`](vendor/README.md).
