//! Filtro e ordenação por busca aproximada (fuzzy), com nucleo-matcher.

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

pub struct Item {
    /// Texto principal (nome do app ou linha do dmenu).
    pub primary: String,
    /// Texto secundário, com peso menor (comentário, palavras-chave…).
    pub extra: String,
    /// Bônus de ordenação (uso frequente).
    pub boost: u32,
}

pub struct Searcher {
    matcher: Matcher,
    case: CaseMatching,
    buf: Vec<char>,
}

impl Searcher {
    pub fn new(ignore_case: bool) -> Self {
        Self {
            matcher: Matcher::new(Config::DEFAULT),
            case: if ignore_case { CaseMatching::Ignore } else { CaseMatching::Smart },
            buf: Vec::new(),
        }
    }

    /// Devolve os índices dos itens que combinam com `query`, do melhor para o pior.
    /// Com a busca vazia, mantém a ordem original.
    pub fn filter(&mut self, items: &[Item], query: &str) -> Vec<usize> {
        if query.trim().is_empty() {
            return (0..items.len()).collect();
        }
        let pattern = Pattern::parse(query, self.case, Normalization::Smart);
        let mut scored: Vec<(u32, usize)> = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let primary = pattern
                .score(Utf32Str::new(&item.primary, &mut self.buf), &mut self.matcher)
                .map(|s| s.saturating_mul(2));
            let extra = if item.extra.is_empty() {
                None
            } else {
                pattern.score(Utf32Str::new(&item.extra, &mut self.buf), &mut self.matcher)
            };
            if let Some(score) = primary.max(extra) {
                scored.push((score.saturating_add(item.boost), i));
            }
        }
        // Maior pontuação primeiro; no empate, o texto mais curto (mais específico).
        // A ordenação é estável, então empates restantes mantêm a ordem original.
        scored.sort_by_key(|&(score, i)| (std::cmp::Reverse(score), items[i].primary.chars().count()));
        scored.into_iter().map(|(_, i)| i).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(names: &[&str]) -> Vec<Item> {
        names
            .iter()
            .map(|n| Item { primary: n.to_string(), extra: String::new(), boost: 0 })
            .collect()
    }

    #[test]
    fn empty_keeps_order() {
        let mut s = Searcher::new(false);
        assert_eq!(s.filter(&items(&["b", "a", "c"]), ""), vec![0, 1, 2]);
    }

    #[test]
    fn fuzzy_ranks_best_first() {
        let mut s = Searcher::new(false);
        let list = items(&["Calculator", "Firefox", "File Roller", "Files"]);
        let r = s.filter(&list, "fil");
        assert_eq!(list[r[0]].primary, "Files");
        assert!(!r.contains(&0));
    }

    #[test]
    fn extra_text_matches_with_lower_weight() {
        let mut s = Searcher::new(false);
        let list = vec![
            Item { primary: "Nautilus".into(), extra: "file manager".into(), boost: 0 },
            Item { primary: "Filezilla".into(), extra: String::new(), boost: 0 },
        ];
        let r = s.filter(&list, "file");
        assert_eq!(r, vec![1, 0]);
    }

    #[test]
    fn smart_case() {
        let mut s = Searcher::new(false);
        let list = items(&["firefox", "Firefox"]);
        assert_eq!(s.filter(&list, "Fire"), vec![1]);
        let mut s = Searcher::new(true);
        assert_eq!(s.filter(&list, "Fire").len(), 2);
    }
}
