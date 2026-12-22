# rime-core

Biblioteca comum do rime-shell: formato `.conf`, caminhos XDG, paleta e temas de cores,
ajuda de linha de comando e utilitários de ícones e fontes.

## Módulos

| Módulo | Conteúdo |
|---|---|
| `conf` | Leitura do formato `.conf` (seções, chaves, comentários), camadas e avisos com `arquivo:linha`. |
| `value` | Parsers de valores: `length`, `padding`, `sides`, `corners`, `offset`, `integer`, `boolean`, `duration`, `font_weight`, `list`, e o tipo `Shadow`. |
| `profile` | Perfis de aparência: seleção, lista e a camada do perfil sobre o `.conf` do programa. |
| `paths` | Caminhos XDG: configuração, estado, temas e o `colors.conf`. |
| `colors` | `Palette`: paleta com nomes de cor, montada em três camadas. |
| `theme` | Lista, seleção e leitura dos temas de cores. |
| `named` | (interno) o que temas e perfis têm em comum: nome válido, lista, seleção e próximo. |
| `watch` | (feature `watch`) aviso de mudança da aparência (tema, cores, perfil e `.conf`), sem polling. |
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
| `watch` | não | Módulo `watch` (`appearance_changes`, `paths_changes`), com as dependências `notify` e `futures-channel`. |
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
| `~/.config/rime-shell/profiles/NOME.conf` | Um perfil: seções `[programa.secao]` de aparência, e `[profile]` com a `description`. |
| `~/.local/state/rime-shell/profile` | Nome do perfil selecionado, uma linha, sem `.conf`. |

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
- Cor com opacidade: `surface 85%` (espaço entre o nome e a porcentagem, de 0% a 100%) multiplica o
  alfa da cor. `transparent` não aceita porcentagem.

### Perfis (`rime_core::profile`)

Camadas, a última vence: padrão embutido → `.conf` do usuário (`~/.config/<programa>/<programa>.conf`)
→ perfil selecionado. O perfil só tem aparência. Chaves de comando, segurança, hardware e
comportamento são recusadas com aviso `arquivo:linha` (lista `RECUSADAS` em `profile.rs`). Seções
de programa desconhecido, e de `rime-idle` (que não aceita perfil), geram aviso e são ignoradas.
Valor inválido no perfil cai na camada anterior, como nos demais. `rime_core::load` já aplica o
perfil; a seleção sem arquivo vale `padrao`, e a seleção de um perfil inexistente gera aviso.

```rust
pub const DEFAULT_PROFILE: &str = "padrao";
pub const BUILTIN_PROFILES: &[(&str, &str)];        // compacto, ilhas, padrao, vitrine

pub fn list_profiles() -> Vec<String>;               // ordenados; embutidos e a pasta
pub fn current_profile() -> String;                  // nome selecionado (sem validar); padrão se não houver
pub fn set_profile(name: &str) -> Result<(), String>;// valida, exige que exista, grava atomicamente
pub fn next_profile() -> Result<String, String>;     // o seguinte, com volta; devolve o nome
pub fn description(name: &str) -> Option<String>;    // `description` de [profile], se houver
```

Caminhos: `paths::profiles_dir()` (`~/.config/rime-shell/profiles`) e `paths::profile_state()`
(`~/.local/state/rime-shell/profile`).

### Carga e recarga (`rime_core::load`, `rime_core::reload`)

```rust
pub fn load(program: &str, default_conf: &str, custom: Option<&Path>) -> Loaded;   // grava o que falta
pub fn reload(program: &str, default_conf: &str, custom: Option<&Path>) -> Loaded; // não grava nada
```

`reload` é para recarregar com o programa em execução: lê o que existe e não cria nenhum arquivo.
`Startup` guarda `conf_path` (o caminho efetivo do `.conf`) e `conf_from_flag` (se veio de
`--config`); `Startup::flag_conf()` devolve o `custom` para passar a `reload`.

Sintaxes de valor novas, para todos os programas (`Reader`): `sides` (um, dois ou quatro lados,
`value::Sides`, com `horizontal()`/`vertical()` de espaço total), `corners` (`value::Corners`:
um, dois ou quatro cantos) e `shadow(section)` (`Option<value::Shadow>`, com as chaves `shadow`,
`shadow-blur` e `shadow-offset`; `Shadow::extent()` diz quanto passa de cada lado).
Os tipos têm `From` para `iced::Padding`, `iced::border::Radius` e `iced::Shadow` com a feature `iced`.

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
pub fn appearance_changes(conf: Option<PathBuf>) -> futures_channel::mpsc::UnboundedReceiver<()>;
```

Emite `()` quando muda o arquivo de estado do tema, a pasta `themes/` (um `.conf` criado,
alterado ou apagado), o `colors.conf`, a seleção de perfil, a pasta `profiles/` (um `.conf`) ou,
se `conf` for `Some`, o `.conf` do programa. Sem `conf`, o programa observa só a aparência
compartilhada (o rime-bg passa `None`, pois observa o próprio `.conf` com `paths_changes`). Escritas atômicas (rename) também disparam. Rajadas
viram um aviso só, após 150 ms sem eventos. Só criação, remoção e alteração de conteúdo ou nome
contam: abrir e ler (`Access`) e mudança só de metadados não geram aviso. Sem esse filtro, a
própria recarga (que abre os arquivos) dispararia outra recarga, em laço. Não emite nada na inicialização. Cria
`~/.config/rime-shell` e `~/.local/state/rime-shell` se faltarem, para que haja onde observar.

Uso com iced:

```rust
iced::Subscription::run(|| rime_core::watch::appearance_changes(None)).map(|()| Message::Aparencia)
```

Depois do aviso, o programa refaz `rime_core::reload` e redesenha. Hoje a rime-bar, o rime-bg,
o rime-notify e o rime-osd usam o aviso só para as cores, sem o `conf`.

## Testes

```sh
cargo test -p rime-core                  # sem a feature watch
cargo test -p rime-core --features watch # inclui o teste do inotify em diretório temporário
cargo test -p rime-core --features instance # inclui o teste da instância única num dbus-daemon próprio (pulado sem ele)
```

Os testes de camadas e de temas usam diretórios temporários próprios
(`theme::testutil::tmpdir`) e não tocam em `XDG_*` nem no HOME real.
