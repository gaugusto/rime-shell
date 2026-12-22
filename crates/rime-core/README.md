# rime-core

Biblioteca comum do rime-shell: formato `.conf`, caminhos XDG, paleta e temas de cores,
ajuda de linha de comando e utilitários de ícones e fontes.

## Módulos

| Módulo | Conteúdo |
|---|---|
| `conf` | Leitura do formato `.conf` (seções, chaves, comentários), camadas e avisos com `arquivo:linha`. |
| `value` | Parsers de valores: `length`, `padding`, `integer`, `boolean`, `duration`, `font_weight`, `list`. |
| `paths` | Caminhos XDG: configuração, estado, temas e o `colors.conf`. |
| `colors` | `Palette`: paleta com nomes de cor, montada em três camadas. |
| `theme` | Lista, seleção e leitura dos temas de cores. |
| `watch` | (feature `watch`) aviso de mudança do tema e das cores, sem polling. |
| `blur` | (feature `blur`) decodificação e desfoque da imagem de fundo. |
| `niri` | (feature `niri`) monitor focado, pelo IPC do niri (`focused_output`). |
| `instance` | (feature `instance`) instância única pelo D-Bus da sessão: posse do nome, `Toggle` e os pedidos recebidos. |
| `cli` | Opções comuns (`-c`, `--check-config`, `--print-default`, `-h`, `-V`). |
| `icons`, `wallpaper`, `reader` | Utilitários usados pelos programas. |
| `fontconfig`, `iced_ext` | (feature `iced`) fonte padrão via fontconfig e conversões para iced. |

## Features

| Feature | Padrão | Efeito |
|---|---|---|
| `iced` | não | Conversões de cor e fonte para tipos do iced; consulta ao fontconfig. Não ligada no `rime-idle`. |
| `watch` | não | Módulo `watch` (`palette_changes`), com as dependências `notify` e `futures-channel`. |
| `blur` | não | Módulo `blur` (`blurred`, `decode_rgba`, `load_blurred`): fundo desfocado do rime-lock e do rime-power, com a crate `image`. |
| `niri` | não | Módulo `niri` (`focused_output`): consulta ao IPC do niri, com `serde_json`. Usada pelo rime-power e pelo rime-osd. |
| `instance` | não | Módulo `instance` (`claim`, `Remote`, `Claim`, `remote_events`): instância única pelo D-Bus da sessão, com `zbus`, `tokio` e o `iced` (`iced` é ligada junto). Usada pelo rime-power e pelo rime-calendar. |

## Paleta e temas

Caminhos (com `$XDG_CONFIG_HOME` e `$XDG_STATE_HOME` respeitados):

| Caminho | Conteúdo |
|---|---|
| `~/.config/rime-shell/themes/NOME.conf` | Um tema: seção `[colors]` com os nomes de cor. |
| `~/.local/state/rime-shell/theme` | Nome do tema selecionado, uma linha, sem `.conf`. |
| `~/.config/rime-shell/colors.conf` | Ajustes do usuário, por cima do tema. |

Ordem das camadas (a última vence):

1. padrão embutido: `config/themes/tokyonight-storm.conf` (`colors::DEFAULT_COLORS`);
2. tema selecionado: arquivo em `themes/`, ou o embutido com esse nome;
3. `colors.conf`.

Regras:

- Sem seleção, vale `tokyonight-storm`. Seleção inexistente gera aviso e vale o padrão.
- Nomes de tema: letras minúsculas, dígitos, `-` e `_`.
- Na primeira execução, os temas embutidos que faltam são gravados em `themes/`. Arquivos que
  já existem nunca são sobrescritos. O `colors.conf` é criado comentado
  (`colors::COLORS_CONF_TEMPLATE`).
- Nome de cor que o tema não define usa o valor do padrão embutido.

### API de temas (`rime_core::theme`)

```rust
pub const DEFAULT_THEME: &str = "tokyonight-storm";
pub const BUILTIN_THEMES: &[(&str, &str)];          // (nome, texto) dos temas embutidos

pub fn list_themes() -> Vec<String>;                 // ordenados; união dos embutidos e da pasta
pub fn current_theme() -> String;                    // nome selecionado (sem validar); padrão se não houver
pub fn set_theme(name: &str) -> Result<(), String>;  // valida, exige que exista, grava atomicamente
pub fn builtin(name: &str) -> Option<&'static str>;
pub fn is_valid_name(name: &str) -> bool;
```

Caminhos: `paths::themes_dir()` (`~/.config/rime-shell/themes`) e `paths::theme_state()`
(`~/.local/state/rime-shell/theme`).

Carga da paleta: `Palette::load(&mut Diagnostics)`; `Palette::from_conf(&Conf, &mut Diagnostics)`
para montar a partir de um `Conf` (ex.: nos testes).

Prévia de um tema: `Palette::preview(name) -> Option<Palette>` monta só padrão embutido + tema
`name` (arquivo em `themes/` ou embutido). Não lê o `colors.conf`, não grava arquivos e não
imprime avisos. Devolve `None` para nome inválido ou tema inexistente. Usada pelo menu de temas
da rime-bar.

### Aviso de mudança (`rime_core::watch`, feature `watch`)

```rust
pub fn palette_changes() -> futures_channel::mpsc::UnboundedReceiver<()>;
```

Emite `()` quando muda o arquivo de estado do tema, a pasta `themes/` (um `.conf` criado,
alterado ou apagado) ou o `colors.conf`. Escritas atômicas (rename) também disparam. Rajadas
viram um aviso só, após 150 ms sem eventos. Só criação, remoção e alteração de conteúdo ou nome
contam: abrir e ler (`Access`) e mudança só de metadados não geram aviso. Sem esse filtro, a
própria recarga (que abre os arquivos) dispararia outra recarga, em laço. Não emite nada na inicialização. Cria
`~/.config/rime-shell` e `~/.local/state/rime-shell` se faltarem, para que haja onde observar.

Uso com iced:

```rust
iced::Subscription::run(rime_core::watch::palette_changes).map(|()| Message::CoresMudaram)
```

Depois do aviso, o programa refaz `Palette::load` e redesenha. Nenhum programa usa isso ainda.

## Testes

```sh
cargo test -p rime-core                  # sem a feature watch
cargo test -p rime-core --features watch # inclui o teste do inotify em diretório temporário
cargo test -p rime-core --features instance # inclui o teste da instância única num dbus-daemon próprio (pulado sem ele)
```

Os testes de camadas e de temas usam diretórios temporários próprios
(`theme::testutil::tmpdir`) e não tocam em `XDG_*` nem no HOME real.
