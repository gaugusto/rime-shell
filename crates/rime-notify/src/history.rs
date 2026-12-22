//! Histórico das notificações recebidas, mostrado na central (da mais nova para a mais
//! antiga). Fica só na memória: some quando o rime-notify é reiniciado.

use std::collections::VecDeque;

use chrono::{DateTime, Local};

use crate::notification::Notification;

#[derive(Debug, Clone)]
pub struct Entry<I> {
    pub n: Notification,
    pub received: DateTime<Local>,
    /// Ícone já carregado (o mesmo tipo que os popups usam).
    pub icon: Option<I>,
}

#[derive(Debug)]
pub struct History<I> {
    entries: VecDeque<Entry<I>>,
    limit: usize,
}

impl<I> History<I> {
    pub fn new(limit: usize) -> Self {
        Self { entries: VecDeque::new(), limit }
    }

    /// Novo limite (da configuração recarregada). Os itens além dele saem na próxima gravação.
    pub fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Entry<I>> {
        self.entries.iter()
    }

    pub fn get(&self, id: u32) -> Option<&Entry<I>> {
        self.entries.iter().find(|e| e.n.id == id)
    }

    /// Guarda uma notificação. Uma substituição (mesmo id, ou mesma tag do mesmo app)
    /// atualiza a entrada existente e a traz para o topo. Notificações `transient` não
    /// entram (e uma substituição transient tira a anterior). Devolve os ids que saíram
    /// do histórico (substituídos ou além do limite), menos o da própria notificação.
    pub fn record(&mut self, n: Notification, received: DateTime<Local>, icon: Option<I>) -> Vec<u32> {
        let same = |o: &Notification| {
            o.id == n.id || (n.stack_tag.is_some() && o.stack_tag == n.stack_tag && o.app_name == n.app_name)
        };
        let mut removed: Vec<u32> = self.entries.iter().filter(|e| same(&e.n)).map(|e| e.n.id).collect();
        self.entries.retain(|e| !same(&e.n));
        let id = n.id;
        if !n.transient {
            self.entries.push_front(Entry { n, received, icon });
            while self.entries.len() > self.limit.max(1) {
                removed.extend(self.entries.pop_back().map(|e| e.n.id));
            }
        }
        removed.retain(|r| *r != id);
        removed
    }

    pub fn remove(&mut self, id: u32) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.n.id != id);
        self.entries.len() != before
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Hora para a central: "agora", "há 5 min", "14:32" (hoje), "ontem 09:10" ou "18/12 09:10".
pub fn when(received: DateTime<Local>, now: DateTime<Local>) -> String {
    let secs = (now - received).num_seconds().max(0);
    if secs < 60 {
        return "agora".into();
    }
    if secs < 3600 {
        return format!("há {} min", secs / 60);
    }
    let (day, today) = (received.date_naive(), now.date_naive());
    if day == today {
        received.format("%H:%M").to_string()
    } else if today.pred_opt() == Some(day) {
        received.format("ontem %H:%M").to_string()
    } else {
        received.format("%d/%m %H:%M").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notification::Urgency;
    use chrono::TimeZone;

    fn n(id: u32, app: &str, tag: Option<&str>, transient: bool) -> Notification {
        Notification {
            id,
            app_name: app.into(),
            summary: format!("n{id}"),
            body: String::new(),
            icon: None,
            actions: Vec::new(),
            urgency: Urgency::Normal,
            expire_ms: None,
            stack_tag: tag.map(String::from),
            resident: false,
            transient,
        }
    }

    fn ids(h: &History<()>) -> Vec<u32> {
        h.iter().map(|e| e.n.id).collect()
    }

    #[test]
    fn record_replace_limit() {
        let now = Local::now();
        let mut h: History<()> = History::new(3);
        h.record(n(1, "a", None, false), now, None);
        h.record(n(2, "a", Some("vol"), false), now, None);
        h.record(n(3, "b", None, false), now, None);
        assert_eq!(ids(&h), [3, 2, 1]);
        // Mesma tag do mesmo app substitui e sobe.
        h.record(n(4, "a", Some("vol"), false), now, None);
        assert_eq!(ids(&h), [4, 3, 1]);
        // Mesmo id substitui.
        h.record(n(1, "a", None, false), now, None);
        assert_eq!(ids(&h), [1, 4, 3]);
        // Limite.
        h.record(n(5, "c", None, false), now, None);
        assert_eq!(ids(&h), [5, 1, 4]);
        // Transient não entra.
        h.record(n(6, "c", None, true), now, None);
        assert_eq!(ids(&h), [5, 1, 4]);
        assert!(h.remove(1));
        assert!(!h.remove(99));
        assert_eq!(ids(&h), [5, 4]);
        h.clear();
        assert!(h.is_empty());
    }

    #[test]
    fn removed_ids() {
        let now = Local::now();
        let mut h: History<()> = History::new(2);
        assert!(h.record(n(1, "a", Some("vol"), false), now, None).is_empty());
        assert_eq!(h.record(n(2, "a", Some("vol"), false), now, None), [1]);
        assert!(h.record(n(3, "b", None, false), now, None).is_empty());
        assert_eq!(h.record(n(4, "b", None, false), now, None), [2]);
        assert!(h.record(n(4, "b", None, false), now, None).is_empty());
    }

    #[test]
    fn times() {
        let now = Local.with_ymd_and_hms(2026, 12, 20, 15, 0, 0).unwrap();
        let at = |d, h, m| Local.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap();
        assert_eq!(when(Local.with_ymd_and_hms(2026, 12, 20, 14, 59, 30).unwrap(), now), "agora");
        assert_eq!(when(at(20, 14, 59), now), "há 1 min");
        assert_eq!(when(at(20, 14, 55), now), "há 5 min");
        assert_eq!(when(at(20, 9, 5), now), "09:05");
        assert_eq!(when(at(19, 9, 10), now), "ontem 09:10");
        assert_eq!(when(at(18, 9, 10), now), "18/12 09:10");
    }
}
