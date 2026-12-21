//! Lógica do calendário em funções puras: grade do mês, semana inicial, números ISO e
//! avanço/recuo de meses (com virada de ano). Sem interface, para testar direto.

use chrono::{Datelike, NaiveDate, Weekday};

/// Semanas desenhadas: sempre seis, para o painel não mudar de altura entre os meses.
pub const WEEKS: usize = 6;

/// Uma linha da grade: sete dias a partir do primeiro dia da semana configurado.
pub type Week = [NaiveDate; 7];

/// Como um dia da grade deve ser desenhado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayKind {
    /// Dia atual (tem destaque próprio, mesmo que seja de fim de semana).
    Today,
    /// Dia do mês mostrado.
    Current,
    /// Dia de um mês vizinho (preenche a primeira e a última semana).
    Other,
}

/// Mês e ano mostrados; `month` é de 1 a 12.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Month {
    pub year: i32,
    pub month: u32,
}

impl Month {
    pub fn of(date: NaiveDate) -> Self {
        Self { year: date.year(), month: date.month() }
    }

    /// Avança (ou recua, com `delta` negativo) `delta` meses.
    pub fn shift(self, delta: i32) -> Self {
        let total = self.year * 12 + (self.month as i32 - 1) + delta;
        Self { year: total.div_euclid(12), month: total.rem_euclid(12) as u32 + 1 }
    }

    /// Primeiro dia do mês (sempre existe para mês de 1 a 12).
    pub fn first_day(self) -> NaiveDate {
        NaiveDate::from_ymd_opt(self.year, self.month, 1).expect("mês entre 1 e 12")
    }

    /// Grade do mês: [`WEEKS`] semanas começando no dia `first` da semana.
    pub fn grid(self, first: Weekday) -> [Week; WEEKS] {
        // Quantos dias voltar do dia 1 até o início da semana: 0 a 6.
        let offset = (self.first_day().weekday().num_days_from_monday() as i64
            - first.num_days_from_monday() as i64)
            .rem_euclid(7);
        let start = self.first_day() - chrono::Duration::days(offset);
        let mut weeks = [[start; 7]; WEEKS];
        for (w, week) in weeks.iter_mut().enumerate() {
            for (d, day) in week.iter_mut().enumerate() {
                *day = start + chrono::Duration::days((w * 7 + d) as i64);
            }
        }
        weeks
    }

    /// Classificação de um dia da grade em relação a este mês e a `today`.
    pub fn kind_of(self, date: NaiveDate, today: NaiveDate) -> DayKind {
        if date == today {
            DayKind::Today
        } else if date.year() == self.year && date.month() == self.month {
            DayKind::Current
        } else {
            DayKind::Other
        }
    }
}

/// Mês mostrado depois da virada do dia. Se o usuário estava no mês de hoje (antes da virada),
/// o calendário acompanha o novo mês; se navegou para outro mês, fica onde está.
pub fn rolled_month(shown: Month, old_today: NaiveDate, new_today: NaiveDate) -> Month {
    if shown == Month::of(old_today) { Month::of(new_today) } else { shown }
}

/// Número da semana ISO da linha. A semana ISO é dada pela quinta-feira: a linha sempre
/// tem uma, então o número é o da semana que contém essa quinta.
pub fn iso_week(week: &Week) -> u32 {
    let thursday = week.iter().find(|d| d.weekday() == Weekday::Thu).copied().unwrap_or(week[0]);
    thursday.iso_week().week()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn shift_wraps_years() {
        let dez = Month { year: 2026, month: 12 };
        assert_eq!(dez.shift(1), Month { year: 2027, month: 1 });
        assert_eq!(Month { year: 2026, month: 1 }.shift(-1), Month { year: 2025, month: 12 });
        assert_eq!(dez.shift(-12), Month { year: 2025, month: 12 });
        assert_eq!(dez.shift(12), Month { year: 2027, month: 12 });
        assert_eq!(dez.shift(0), dez);
        assert_eq!(dez.shift(-25), Month { year: 2024, month: 11 });
    }

    #[test]
    fn grid_monday_first() {
        // 1º de dezembro de 2026 é terça-feira: a semana começa na segunda 30 de novembro.
        let dez = Month { year: 2026, month: 12 };
        assert_eq!(dez.first_day().weekday(), Weekday::Tue);
        let grid = dez.grid(Weekday::Mon);
        assert_eq!(grid[0][0], date(2026, 11, 30));
        assert_eq!(grid[0][1], date(2026, 12, 1));
        assert_eq!(grid[0][6], date(2026, 12, 6));
        // Seis semanas inteiras e contínuas.
        assert_eq!(grid[5][6], date(2027, 1, 10));
        for w in grid.windows(2) {
            assert_eq!(w[1][0], w[0][6] + chrono::Duration::days(1));
        }
    }

    #[test]
    fn grid_sunday_first() {
        // Com domingo primeiro, o dia 1 (terça) fica na terceira coluna.
        let dez = Month { year: 2026, month: 12 };
        let grid = dez.grid(Weekday::Sun);
        assert_eq!(grid[0][0], date(2026, 11, 29));
        assert_eq!(grid[0][2], date(2026, 12, 1));
        assert_eq!(grid[0][0].weekday(), Weekday::Sun);
    }

    #[test]
    fn grid_starts_on_first_weekday_for_every_offset() {
        // Mês que começa em cada dia da semana, para os dois primeiros dias.
        for month in 1..=12 {
            for year in [2025, 2026, 2028] {
                let m = Month { year, month };
                for first in [Weekday::Mon, Weekday::Sun] {
                    let grid = m.grid(first);
                    assert_eq!(grid[0][0].weekday(), first);
                    // O dia 1 aparece exatamente uma vez na grade.
                    let count = grid.iter().flatten().filter(|d| **d == m.first_day()).count();
                    assert_eq!(count, 1);
                    // Todo dia do mês aparece na grade.
                    let last = m.first_day() + chrono::Duration::days(days_in(m) as i64 - 1);
                    assert!(grid[WEEKS - 1][6] >= last, "{m:?} cabe nas {WEEKS} semanas");
                }
            }
        }
    }

    #[test]
    fn days_in_months() {
        assert_eq!(days_in(Month { year: 2024, month: 2 }), 29);
        assert_eq!(days_in(Month { year: 2026, month: 2 }), 28);
        assert_eq!(days_in(Month { year: 2026, month: 12 }), 31);
        assert_eq!(days_in(Month { year: 2026, month: 4 }), 30);
    }

    #[test]
    fn kinds() {
        let today = date(2026, 12, 20);
        let dez = Month { year: 2026, month: 12 };
        assert_eq!(dez.kind_of(today, today), DayKind::Today);
        assert_eq!(dez.kind_of(date(2026, 12, 1), today), DayKind::Current);
        assert_eq!(dez.kind_of(date(2026, 11, 30), today), DayKind::Other);
        assert_eq!(dez.kind_of(date(2027, 1, 1), today), DayKind::Other);
        // Mesmo dia e mês de outro ano não é o mês mostrado.
        assert_eq!(dez.kind_of(date(2025, 12, 5), today), DayKind::Other);
    }

    #[test]
    fn rolled_month_follows_only_when_on_today_month() {
        let before = date(2026, 12, 31);
        let after = date(2027, 1, 1);
        // Estava no mês de hoje: acompanha a virada do ano.
        assert_eq!(rolled_month(Month::of(before), before, after), Month { year: 2027, month: 1 });
        // Navegou para outro mês: fica onde está.
        let nov = Month { year: 2026, month: 11 };
        assert_eq!(rolled_month(nov, before, after), nov);
    }

    #[test]
    fn iso_weeks() {
        // 2026 tem 53 semanas ISO: 28/12/2026 a 03/01/2027 é a semana 53 de 2026.
        let dez = Month { year: 2026, month: 12 };
        let grid = dez.grid(Weekday::Mon);
        assert_eq!(iso_week(&grid[4]), 53);
        // Com domingo primeiro, a linha que começa no domingo 27/12 tem a quinta 31/12: semana 53.
        let grid = dez.grid(Weekday::Sun);
        assert_eq!(iso_week(&grid[4]), 53);
        // Semana 1 de 2027 começa na segunda 04/01/2027.
        let jan = Month { year: 2027, month: 1 };
        assert_eq!(iso_week(&jan.grid(Weekday::Mon)[0]), 53);
        assert_eq!(iso_week(&jan.grid(Weekday::Mon)[1]), 1);
    }

    fn days_in(m: Month) -> u32 {
        let next = m.shift(1).first_day();
        (next - m.first_day()).num_days() as u32
    }
}
