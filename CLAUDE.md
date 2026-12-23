# CLAUDE.md

Guia para o Claude Code trabalhar neste repositório. A documentação para o usuário está
no [`README.md`](README.md) e no `README.md` de cada crate; aqui ficam o resumo, as
convenções e o que não é óbvio lendo o código.

## Como trabalhar nesse projeto

A sessão principal planeja e revisa.
A escrita de código fica com o executor.

- Quebre o pedido em tarefas pequenas.
- Tarefas independentes vão em paralelo.
- Veio errado? Mande o executor corrigir.
- Código direto só para ajueste de 1 ou 2 linhas.

## O projeto

**rime-shell**: conjunto de programas para o desktop Wayland, feitos para o
[niri](https://github.com/YaLTeR/niri), em Rust (edição 2024) com [iced](https://iced.rs) 0.14.
Workspace Cargo com todos os crates em `crates/*`, licença MIT.

| Crate | Função | Base técnica |
|---|---|---|
| `rime-core` | Biblioteca comum: formato `.conf`, caminhos XDG, paleta e temas, CLI comum, ícones | features `iced` (conversões de cor/fonte), `watch` (aviso de mudança de tema, cores e caminhos, inotify), `blur` (decodifica e desfoca o fundo: `rime_core::blur`, usada por rime-lock e rime-power), `niri` (monitor focado pelo IPC do niri: `rime_core::niri`, usada por rime-power e rime-osd) e `instance` (instância única pelo D-Bus da sessão: `rime_core::instance`, usada por rime-power e rime-calendar) |
| `rime-launcher` | Launcher de apps com modo dmenu (ex-rauncher) | iced_layershell, nucleo-matcher |
| `rime-notify` | Servidor `org.freedesktop.Notifications` + central de notificações e "não perturbe" | iced_layershell, zbus (service) |
| `rime-lock` | Bloqueio de tela (ext-session-lock-v1 + PAM) | iced_sessionlock, libpam via FFI própria (sem bindgen) |
| `rime-idle` | Daemon de inatividade (ext-idle-notify-v1 + logind), sem interface | wayland-client, zbus, tokio — **não usa iced** |
| `rime-bar` | Barra modular por monitor (workspaces, relógio, notificações) | iced_layershell, IPC do niri, zbus |
| `rime-bg` | Plano de fundo por monitor (imagem ou pasta com rodízio) | iced_layershell, IPC do niri, image |
| `rime-calendar` | Calendário mensal em layer-shell, instância única (alterna pelo D-Bus; abre pela barra ou por atalho) | iced_layershell, chrono (unstable-locales), zbus (service) |
| `rime-power` | Menu de energia em tela inteira (sair, suspender, reiniciar, desligar), instância única pelo D-Bus; abre por atalho | iced_layershell, zbus (service), IPC do niri, rime-core `blur` |
| `rime-osd` | OSD de volume e brilho (ícone, barra, porcentagem); daemon com `org.rimeshell.Osd`, a CLI `brightness` fala com ele | iced_layershell (daemon, superfície sob demanda), libpulse (sink padrão), zbus (service), DDC/CI próprio sobre `/dev/i2c-N` (libc) |

Os próximos trabalhos estão em [`TODO.md`](TODO.md) (módulos da rime-bar: áudio,
calendário, CPU/memória) e na seção "Planos por módulo" do README.

## Comandos

```sh
cargo build --release                         # todos os programas
cargo build -p rime-bar                       # um só
cargo test --workspace                        # testes (módulos #[cfg(test)] dentro dos arquivos)
cargo clippy --workspace --all-targets        # deve ficar sem avisos
cargo install --path crates/rime-bar          # instala em ~/.cargo/bin
systemctl --user restart rime-bar             # depois do install, para os que rodam como serviço
rime-bar --check-config                       # valida .conf e cores (sai 0 sem avisos)
```

Não há testes de integração; há CI no GitHub Actions (`.github/workflows/ci.yml`: testes,
clippy com `-D warnings` e `cargo audit`, em jobs paralelos, a cada push na `main` e em PR).
Antes de dar algo por pronto, rode `cargo test --workspace` e `cargo clippy --workspace --all-targets`.

## Idioma e estilo

- **Tudo em português do Brasil**: comentários, doc-comments, mensagens de erro e de
  ajuda, textos da interface, `.conf`, READMEs e mensagens de commit.
- Commits no presente, terceira pessoa, sem prefixo convencional: "Adiciona …",
  "Corrige …".
- Mensagens na saída de erro começam com o nome do programa (`rime-bar: …`); opção
  desconhecida sai com código 2.
- Ao mudar o comportamento de um programa, atualize o `README.md` do crate (e o da raiz,
  se for algo geral) e o `.conf` padrão, que também é documentação.

## Arquitetura comum (rime-core)

Todo programa começa igual (veja `crates/rime-bar/src/main.rs`):

1. `pub const DEFAULT_CONF: &str = include_str!("../<programa>.conf");`
2. `rime_core::bootstrap(PROGRAM, versão, ajuda, DEFAULT_CONF)` trata as opções comuns
   (`-c/--config`, `--check-config`, `--print-default`, `-h`, `-V`) e carrega o `.conf`
   e a paleta. Os argumentos que sobram ficam em `startup.args`.
3. `config::Config::from_conf(&startup.conf, &startup.palette, &mut startup.diagnostics)`
   converte o `.conf` em tipos do programa, acumulando avisos.
4. `startup.finish()` imprime os avisos; com `--check-config` devolve o código de saída.

Regras de configuração que o código precisa respeitar:

- **Camadas**: o `.conf` embutido vale primeiro e `~/.config/<programa>/<programa>.conf`
  por cima; por último vale o perfil selecionado (`rime_core::profile`, abaixo). Valor
  inválido gera aviso (`arquivo:linha`) e mantém a camada anterior. Na primeira
  execução, o arquivo do usuário é criado com o padrão comentado. `rime_core::load`
  grava o que falta; `rime_core::reload` (recarga com o programa de pé) não grava nada.
  `Startup` guarda `conf_path` e `conf_from_flag`; `Startup::flag_conf()` é o `custom` da recarga.
- **O `.conf` padrão é a referência de chaves**: seções e chaves que não existem nele
  geram aviso de "desconhecida". Opção nova = acrescentar no `.conf` padrão, com
  comentário explicando.
- **Cores só pela paleta**: os `.conf` dos programas não aceitam cor literal, só nomes
  da paleta. A paleta tem três camadas (`rime_core::colors`): padrão embutido
  (`config/themes/tokyonight-storm.conf`) → tema selecionado
  (`~/.config/rime-shell/themes/NOME.conf`, seleção em
  `~/.local/state/rime-shell/theme`) → ajustes do usuário
  (`~/.config/rime-shell/colors.conf`, modelo comentado em `config/colors.conf`).
  Temas embutidos: `config/themes/*.conf`, gravados em `themes/` se faltarem.
  Cor nova = entrada nova na paleta de todos os temas.
- **Temas (API pública de `rime_core::theme`)**: `list_themes() -> Vec<String>` (união
  dos embutidos e dos `.conf` da pasta, ordenada), `current_theme() -> String` (nome
  selecionado, sem validar), `set_theme(name: &str) -> Result<(), String>` (valida o
  nome, exige que o tema exista e grava o estado de forma atômica), `next_theme() -> Result<String, String>`
  (grava o tema seguinte na ordem de `list_themes`, com volta, e devolve o nome; usado por `rime-bar --next-theme`). Caminhos em
  `paths::themes_dir()` e `paths::theme_state()`. `rime_core::colors::Palette::load`
  monta a paleta completa.
- **Perfis (`rime_core::profile`)**: um perfil é `~/.config/rime-shell/profiles/NOME.conf`
  com seções `[programa.secao]` (e `[profile] description`); o selecionado fica em
  `~/.local/state/rime-shell/profile`. Embutidos em `config/profiles/` (`compacto`, `ilhas`,
  `padrao`, `vitrine`), gravados na pasta quando faltam; sem seleção vale `padrao`. Só aparência:
  a lista `RECUSADAS` em `profile.rs` (por programa, seção e chave, com `*`) recusa comando,
  segurança, hardware e comportamento com aviso; `rime-idle` não aceita perfil. Sem cor literal.
  API: `list_profiles()`, `current_profile()`, `set_profile(&str)`, `next_profile()`,
  `description(name) -> Option<String>`, `DEFAULT_PROFILE`, `BUILTIN_PROFILES`. Caminhos em
  `paths::profiles_dir()` e `paths::profile_state()`. A seleção de nome e a pasta são o módulo
  interno `named`, compartilhado com os temas.
- **Aviso de mudança (feature `watch` do rime-core)**:
  `rime_core::watch::appearance_changes(conf: Option<PathBuf>) -> UnboundedReceiver<()>`, sem
  polling (inotify via `notify`, com debounce de 150 ms). Avisa quando muda o estado do tema, a
  pasta `themes/` (um `.conf`), o `colors.conf`, a seleção de perfil, a pasta `profiles/` (um
  `.conf`) ou o `conf` dado (`None` = só a aparência compartilhada). Uso com iced:
  `iced::Subscription::run(|| rime_core::watch::appearance_changes(None))`. Cria as pastas pai se
  faltarem. Os programas que ficam de pé devem usar isso para recarregar a aparência.
  `rime_core::watch::paths_changes(Vec<Target>)` observa arquivos e pastas dados (`Target::File`
  ou `Target::Dir { path, ext }`), com o mesmo filtro e debounce; links simbólicos valem pelo
  caminho do link e pelo real, e emite um aviso logo após armar (para reconferir o estado).
- Valores comuns têm parsers em `rime_core::value` (`length`, `padding`, `sides`, `corners`,
  `offset`, `integer`, `boolean`, `duration`, `font_weight`, `list`; `Reader` tem `sides`,
  `corners` e `shadow(section)`). Cor com opacidade: `surface 85%` (em `Palette::resolve`).
  Caminhos em `rime_core::paths`
  (respeitam `$XDG_CONFIG_HOME` e `$XDG_STATE_HOME`; estado fica em
  `~/.local/state/<programa>/`).
- Exceção conhecida: no `rime-idle`, as seções `[timeout.NOME]` do usuário **substituem**
  as padrão (as chaves que faltam vêm do modelo `[timeout.*]`).

## Detalhes por programa

- **rime-bar**: um módulo = `src/modules/NOME.rs` (estado, `Message`, `KEYS`,
  `from_conf`, `update`, `view`, `actions`, `subscription` opcional) + variante em `Module` e
  `ModuleMessage`, linha em `TYPES` e braço em cada `match` de `src/modules/mod.rs` +
  seção `[module.NOME]` em `rime-bar.conf`. O módulo desenha só o conteúdo; fundo,
  padding e fonte comuns são da barra. Cliques e rolagem ficam em
  `fn actions(&self, [ctx,] element)`, que a barra aplica por fora da aparência comum: a área
  clicável é a área destacada, com o padding do destaque. O `view` não cria `mouse_area` para as
  ações do módulo (no workspaces, cada botão trata o próprio clique). Contrato: `fn selected(&self) -> bool` (padrão
  `false`, braço em `Module::selected`): `true` enquanto o painel do módulo estiver aberto;
  a barra desenha o sublinhado (`selected-underline`) sob ele, sem mexer no layout. Destaque
  ao passar o ponteiro: a barra põe o fundo (`hover-*`) atrás do módulo; `fn hover_highlight(&self)
  -> bool` (padrão `true`, `false` no workspaces, que destaca cada botão) só liga/desliga isso. O
  `view` recebe `hovered: bool` (o ponteiro está sobre ele nesta barra). O relógio
  observa o nome `org.rimeshell.Calendar` no D-Bus da sessão (`NameOwnerChanged` +
  `NameHasOwner`, sem polling), porque o rime-calendar só possui esse nome enquanto está aberto;
  o sublinhado aparece em todas as barras, não só na do monitor clicado. O estado do niri chega pelo `Context`. O cliente
  IPC (`src/niri.rs`) desserializa só os campos usados, para tolerar eventos novos do
  niri. O relógio acorda só na virada do minuto/segundo — evite timers de polling. Exceção:
  CPU e memória (`modules/usage.rs`) leem `/proc` a cada `interval` (padrão 2 s e 5 s), porque
  o kernel não avisa quando os contadores mudam; uma assinatura por instância, não por barra.
- **rime-notify ↔ rime-bar**: interface própria `org.rimeshell.Notifications` em
  `/org/rimeshell/Notifications` (métodos `ToggleCenter`, `OpenCenter`, `CloseCenter`,
  `ClearHistory`, `ToggleDnd`, `EnableDnd`, `DisableDnd`, `Status`; sinal
  `Changed(u32, bool, bool)`). A barra acompanha o sinal, sem polling.
- **rime-notify**: renderiza com wgpu; não use `ICED_BACKEND=tiny-skia` (sem alfa, cantos
  pretos). Estado do "não perturbe" em `~/.local/state/rime-notify/dnd`.
- **rime-lock**: confere `/etc/pam.d/<pam-service>` antes de bloquear (senão a tela
  nunca desbloquearia); usa só a etapa `auth`; senha num buffer fixo zerado após cada
  tentativa. `--daemonize` só retorna após o evento `locked`; `finished` faz sair com 1.
  `RIME_LOCK_DEBUG=1` registra teclas (só tipo e monitor) e redesenhos, nunca o conteúdo.
- **rime-idle**: os comandos rodam com `sh -c` e herdam o PATH da sessão, que costuma
  não ter `~/.cargo/bin` (por isso os `.conf` usam caminho completo). Segura um inibidor
  `delay` do logind para rodar `[before-sleep]` antes da suspensão.
- **rime-bg**: relê o `.conf` e as pastas de imagem pelo aviso `watch::paths_changes`
  (inotify, sem polling; duas assinaturas, a identidade inclui os caminhos); as cores
  recarregam pelo aviso `appearance_changes(None)` (tema, `colors.conf` e perfil) e a
  recarga do `.conf` usa `rime_core::reload`; decodifica imagens numa
  thread; mantém a imagem anterior desenhada por 3 s após a troca (o iced envia imagens
  grandes à GPU em segundo plano).
- **rime-power**: fundo como o do rime-lock (imagem desfocada e escurecida, `[background]`).
  A imagem é a do monitor do menu: `--output`, o monitor focado (pedido `FocusedOutput` no
  socket do niri) ou o primeiro monitor. Abre com a cor e troca pela imagem quando a task termina
  (sem a cópia `lock.rgba`, que serve só ao primeiro monitor).
- **rime-calendar**: a lógica da grade (dias, semana inicial, número ISO, mês anterior e
  seguinte) fica em `src/calendar.rs`, sem interface, com testes. O horário do painel e a
  virada da meia-noite seguem a regra do relógio da rime-bar (acorda no minuto ou no segundo,
  `src/time.rs`, sem polling). A instância única usa o
  nome `org.rimeshell.Calendar`, pedido com `DO_NOT_QUEUE` numa thread com runtime próprio
  (não pelo `Builder::name`, que entra na fila; a lógica está em `rime_core::instance`, e
  `src/dbus.rs` só tem o objeto `Control`); quem não consegue o nome chama `Toggle` e
  sai. A superfície é de tela cheia e transparente (como o menu de temas da rime-bar);
  o painel fica em `position`/`margin`. `--output` usa `StartMode::TargetScreen`.
- **rime-power**: a lógica do menu (ações, seleção com volta, confirmação de duas ativações,
  teclas) fica em `src/menu.rs`, sem interface, com testes; ativar exige segurar `hold-ms`
  (`src/hold.rs`, também sem interface, com a cor do preenchimento). Os comandos rodam com `sh -c`
  num grupo de processos próprio, sem espera, e o programa sai logo depois: o menu não
  reaparece ao voltar da suspensão. `--dry-run` imprime o comando em vez de rodar (use-o
  em qualquer teste). Ícones: `rime_core::icons::IconFinder::find_in`, que procura também
  em `actions`/`status` e nas pastas `symbolic/` (Adwaita).
- **rime-osd**: o volume tem um observador da libpulse duplicado do módulo de áudio da
  rime-bar (decisão: não extrair para o rime-core sem mudar a barra). Mostra o OSD só se o
  volume ou o mudo do mesmo sink mudou (`volume::changed`). O brilho é DDC/CI próprio
  (`ddc.rs`): o barramento de cada saída é casado pela EDID (`monitors.rs`, só barramentos
  NVIDIA/AMDGPU/i915, nunca SMBus). A resposta ao Get VCP tem checksum com seed `0x50` (o
  host), não zero. Os pedidos de brilho vão para uma thread (`brightness.rs`) por um canal
  que guarda só o **alvo mais novo de cada monitor** (apertos rápidos são coalescidos; o passo
  é só nas saídas do **alvo** — foco (padrão), nome (`--output`) ou todas (`--all`) —, sobre o
  próprio valor de cada uma; `[brightness] outputs` limita quais podem ser alvo; o OSD mostra o
  valor da saída do alvo, no monitor dela). A CLI nunca faz DDC:
  sem o daemon, sai com erro. `rime-osd --probe` só lê. Teste de escrita: só regravar o
  valor lido.

## vendor/ (dependências corrigidas)

`[patch.crates-io]` no `Cargo.toml` da raiz aponta para cópias locais, vindas de
waycrate/exwlshelleventloop (MIT, aviso em `vendor/LICENSE-exwlshelleventloop`):

- `iced_layershell` 0.19.1 e `iced_sessionlock` 0.19.1: em `src/multi_window.rs`, quando
  o `present` do wgpu devolve `SurfaceError::Outdated`/`Lost`, esquecem o tamanho
  guardado e pedem outro quadro (reconfiguram a swapchain). Sem isso as superfícies
  congelavam no primeiro quadro nos monitores reais.
- `sessionlockev` 0.19.1: expõe os eventos `locked`/`finished` do
  `ext_session_lock_v1` pelo módulo `lock_events`.
- `layershellev` 0.19.1: superfície pedida para um output pelo nome só é criada quando o
  nome já chegou (`pending_layer_shells`). Sem isso, ao religar um monitor a barra ia para
  o monitor ativo, porque o niri avisa o monitor antes de o nome chegar ao cliente.

Mudanças em `vendor/` devem ser mínimas e descritas em [`vendor/README.md`](vendor/README.md).
As cópias do iced_layershell e do iced_sessionlock também tratam `RedrawAll` e `RelayoutAll`
(pedidos pelo iced_wgpu ao terminar uma imagem grande): sem isso, a imagem só aparecia no
próximo evento.
Remover cada cópia quando a versão oficial trouxer a correção.

## Testes manuais e cuidados

- **Ambiente real do usuário**: niri com dois monitores 3440x1440, escala 1 (DP-1 e
  DP-2). Os programas de longa duração (rime-notify, rime-bar, rime-idle, rime-bg, rime-osd) rodam
  como unidades do systemd do usuário (`config/systemd/`), ligadas ao `niri.service`.
  Não os inicie em duplicata; para testar uma versão nova, prefira
  `cargo install` + `systemctl --user restart`, ou peça ao usuário.
- **Nunca rode `rime-lock` na sessão real** sem o usuário pedir: se travar, a sessão
  fica bloqueada. Teste num niri aninhado: `niri -c <config mínima.kdl>` e
  `WAYLAND_DISPLAY=wayland-2 rime-lock …`; screenshots pelo niri externo
  (`niri msg action screenshot-window --id <id> --path …`).
- Para testar senha errada, use `pam-service = other` numa configuração de teste (recusa
  tudo sem contar no `faillock`). Nunca teste senha errada contra `login`.
- O niri aninhado tem um monitor só e **não reproduz** erros de apresentação do wgpu
  (`Outdated`). Se algo atualiza no aninhado mas congela na máquina real, suspeite da
  swapchain/apresentação e peça um log do usuário (ex.: `RIME_LOCK_DEBUG=1`).
- rime-notify sem mexer no servidor atual:
  `dbus-run-session -- sh -c 'rime-notify & sleep 1; notify-send Olá Mundo; sleep 6'`.
- Logs dos serviços: `journalctl --user -u <programa> -f`.
