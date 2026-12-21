//! Notificação de troca de tema, mandada pelo `--next-theme` pelo D-Bus da sessão.
//!
//! Chamada única e curta: o programa cria um runtime tokio só para ela e sai logo depois.
//! Quem recebe é o servidor `org.freedesktop.Notifications` (o rime-notify, ou outro).

use std::collections::HashMap;
use std::time::Duration;

use zbus::Variant;

/// Tempo máximo para a notificação (conexão e chamada). Passou disso, desiste sem travar o atalho.
const LIMIT: Duration = Duration::from_secs(2);

/// Tag de empilhamento: notificações com a mesma tag do mesmo app se substituem, então apertos
/// seguidos do atalho não empilham.
const TAG: &str = "rime-shell-tema";

/// Mostra "Tema: NOME" na sessão. Erro (sem D-Bus, sem servidor, tempo esgotado) volta como texto
/// para quem chamou decidir o que fazer; a troca de tema já aconteceu nesse ponto.
pub fn notify_theme(name: &str) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        tokio::time::timeout(LIMIT, send(name))
            .await
            .map_err(|_| "tempo esgotado ao falar com o servidor de notificações".to_string())?
    })
}

/// Chamada `Notify` do freedesktop: (app, substitui, ícone, resumo, corpo, ações, hints, expira).
async fn send(name: &str) -> Result<(), String> {
    let conn = zbus::Connection::session().await.map_err(|e| e.to_string())?;
    let mut hints: HashMap<&str, Variant<'_>> = HashMap::new();
    hints.insert("x-dunst-stack-tag", Variant::from(TAG));
    hints.insert("urgency", Variant::from(1u8));
    conn.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        &(
            "rime-bar",
            0u32,
            "preferences-desktop-theme",
            "Tema",
            name,
            Vec::<&str>::new(),
            hints,
            2000i32,
        ),
    )
    .await
    .map(|_| ())
    .map_err(|e| e.to_string())
}
