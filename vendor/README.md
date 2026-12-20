# vendor

## iced_layershell 0.19.1 (com correção)

Cópia do [iced_layershell](https://crates.io/crates/iced_layershell) 0.19.1, usada pelo
`[patch.crates-io]` do `Cargo.toml` da raiz. A única mudança está em
`src/multi_window.rs`, no tratamento do erro de `present`:

- `SurfaceError::Outdated` / `Lost`: esquece o tamanho guardado da superfície e pede
  outro quadro, para que o próximo desenho reconfigure a swapchain.

Sem isso, quando a swapchain do wgpu ficava desatualizada (no niri, por exemplo, quando o
compositor muda o formato de buffer preferido da superfície), o iced_layershell só
registrava o erro e a superfície nunca mais redesenhava: um popup do rime-notify continuava
mostrando o conteúdo antigo depois de ser substituído. O iced com winit já trata esse caso
reconfigurando a superfície.

Remover esta cópia quando uma versão nova do iced_layershell trouxer a correção.

Nas cópias do iced_layershell e do iced_sessionlock também foi removido um import não
usado (`StreamExt`). O cargo mostra os avisos de dependências locais, e esse aparecia
em toda compilação.

## iced_sessionlock 0.19.1 (com a mesma correção)

Cópia do [iced_sessionlock](https://crates.io/crates/iced_sessionlock) 0.19.1, usada pelo
rime-lock. Mesmo defeito e mesma correção do iced_layershell, em `src/multi_window.rs`
(`handle_refresh_event`): em `SurfaceError::Outdated` / `Lost`, esquece o tamanho guardado
e pede outro quadro.

Sem isso, nos monitores de verdade a tela de bloqueio ficava congelada no primeiro quadro:
as teclas chegavam e a interface era reconstruída, mas nada novo era apresentado (nem as
bolinhas da senha, nem o relógio). No niri aninhado (janela) o defeito não aparece.
Com `RIME_LOCK_DEBUG=1`, cada ocorrência é anotada na saída de erro.

Remover esta cópia quando uma versão nova do iced_sessionlock trouxer a correção.

## sessionlockev 0.19.1 (eventos do bloqueio)

Cópia do [sessionlockev](https://crates.io/crates/sessionlockev) 0.19.1, base do
iced_sessionlock. O original ignorava os eventos do `ext_session_lock_v1`. Agora, em
`src/lib.rs`, eles chamam os ganchos do novo módulo `lock_events` (reexportado pelo
iced_sessionlock como `iced_sessionlock::lock_events`):

- `locked`: o compositor confirmou o bloqueio. O rime-lock `--daemonize` só termina o
  comando aqui.
- `finished`: o compositor recusou ou encerrou o bloqueio (ex.: outro bloqueador já
  está ativo). Sem isto o rime-lock ficava parado, sem tela e sem sair.

Remover esta cópia quando uma versão nova do sessionlockev expuser esses eventos.

## layershellev 0.19.1 (superfície espera o nome do output)

Cópia do [layershellev](https://crates.io/crates/layershellev) 0.19.1, base do
iced_layershell (rime-bar, rime-bg, rime-notify, rime-launcher). Mudança em `src/lib.rs`:

- Pedido de superfície com `OutputOption::OutputName(nome)` (ex.: `NewLayerShell`): se o nome
  ainda não está no cache de outputs (`xdg_info_cache`), a superfície não é criada. O pedido
  (settings, id e info) vai para `pending_layer_shells`.
- A cada volta do laço de eventos, `release_ready_pending_shells` devolve à fila de retorno os
  pedidos cujo output já tem nome. Assim a superfície é criada quando o `zxdg_output` manda o
  evento `Name`.
- `WindowState::request_close(id)` também descarta o pendente com esse id, para o app poder
  desistir de uma superfície que nunca chegou a ser criada.

Motivo: depois que um monitor é desligado e volta (desligamento por energia), o niri avisa o
monitor pelo IPC antes de o cliente receber o nome do `wl_output`. Antes, o layershellev
achava `None` e chamava `get_layer_surface` sem output: o compositor colocava a barra do monitor
que voltou no monitor ativo.

`OutputOption::Active` e `OutputOption::Output(..)` não mudam. `NewInputPanel` mantém o
comportamento original (já ignora o pedido quando não acha o output, não cai no monitor ativo).

Remover esta cópia quando uma versão nova do layershellev trouxer a espera pelo nome do output.
A licença é a mesma MIT do exwlshelleventloop, em `vendor/LICENSE-exwlshelleventloop`.
