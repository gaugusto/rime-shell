//! Interface: um painel com o mês, numa superfície layer-shell de tela cheia e transparente.
//! Um clique fora do painel fecha; as teclas mudam o mês e fecham.

use chrono::{Datelike, Local, NaiveDate, Weekday};
use iced::font::Weight;
use iced::keyboard::{self, key::Named, Key};
use iced::widget::button::{self as btn};
use iced::widget::{button, column, container, mouse_area, row, stack, text, Space};
use iced::{alignment, event, window, Border, Color, Element, Event, Font, Length, Padding, Subscription, Task, Theme};
use iced_layershell::to_layer_message;

use crate::calendar::{self, Month, WEEKS};
use crate::config::Config;
use crate::style::{PanelPosition, Style, TodayPanelStyle};
use crate::time::{self, Precision};
use rime_core::instance::{self, Remote};

#[to_layer_message]
#[derive(Debug, Clone)]
pub enum Message {
    /// Anda `n` meses (negativo volta). As setas para cima e para baixo usam 12.
    Months(i32),
    /// Volta ao mês atual.
    Today,
    /// Mostra um mês (clique num dia de mês vizinho).
    Show(Month),
    /// Início de cada segundo ou minuto: atualiza o horário e a data de hoje.
    Tick,
    /// Fecha (Esc, q, clique fora do painel, ou pedido de outra execução).
    Close,
    /// Clique no painel: não fecha.
    Ignore,
    /// Pedido recebido pelo D-Bus (`Toggle` ou `Close`).
    Remote(Remote),
}

pub struct App {
    cfg: Config,
    style: Style,
    today: NaiveDate,
    shown: Month,
    /// Com que frequência o horário muda (segundo se o formato mostra segundos).
    precision: Precision,
}

/// Fonte padrão definida pelo `.conf` (`[window] font`; vazio = a sans-serif do fontconfig).
pub fn base_font(style: &Style) -> Font {
    style.font
}

impl App {
    pub fn new(cfg: Config, style: Style) -> (Self, Task<Message>) {
        let today = Local::now().date_naive();
        let format = style.today_panel.as_ref().and_then(|p| p.time_format.as_deref());
        let precision = Precision::for_format(format);
        (Self { cfg, style, today, shown: Month::of(today), precision }, Task::none())
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Months(n) => self.shown = self.shown.shift(n),
            Message::Today => self.shown = Month::of(self.today),
            Message::Show(month) => self.shown = month,
            Message::Tick => self.roll_day(Local::now().date_naive()),
            Message::Close | Message::Remote(Remote::Toggle | Remote::Close) => return iced::exit(),
            Message::Ignore => {}
            // Mensagens de controle da superfície são tratadas pelo iced_layershell.
            _ => {}
        }
        Task::none()
    }

    /// Depois da meia-noite, `today` passa a ser o novo dia (o destaque e o painel). O mês
    /// mostrado acompanha só se o usuário estava no mês de hoje.
    fn roll_day(&mut self, now: NaiveDate) {
        if now != self.today {
            self.shown = calendar::rolled_month(self.shown, self.today, now);
            self.today = now;
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            event::listen_with(handle_event),
            Subscription::run(instance::remote_events).map(Message::Remote),
            Subscription::run_with(self.precision, time::ticks).map(|()| Message::Tick),
        ])
    }

    /// Data formatada no idioma configurado, com a inicial maiúscula (ex.: "Dezembro 2026").
    fn localized(&self, date: NaiveDate, format: &str) -> String {
        capitalize(&date.format_localized(format, self.cfg.locale).to_string())
    }

    pub fn view(&self) -> Element<'_, Message> {
        let st = &self.style;
        let month = self.shown;
        let grid = month.grid(self.cfg.first_weekday);
        let week_numbers = self.cfg.week_numbers;
        // Colunas: sete dias, e o número da semana (se houver) com a folga que já existia.
        let columns = 7 + usize::from(week_numbers);
        let grid_width = st.days.cell_width * 7.0
            + st.days.spacing * (columns - 1) as f32
            + if week_numbers { st.week.width + st.spacing } else { 0.0 };

        let mut calendar = column![].spacing(st.spacing).width(Length::Fixed(grid_width));
        if st.header.show {
            calendar = calendar.push(self.header());
        }

        if st.weekdays.show {
            let mut weekdays = row![].spacing(st.days.spacing);
            if week_numbers {
                weekdays = weekdays.push(Space::new().width(Length::Fixed(st.week.width)));
            }
            for day in grid[0].iter() {
                let label = self.localized(*day, &st.weekdays.format);
                weekdays = weekdays.push(
                    container(text(label).size(st.weekdays.text.size).color(st.weekdays.text.color).font(st.weekdays.text.font))
                        .width(Length::Fixed(st.days.cell_width))
                        .align_x(alignment::Horizontal::Center),
                );
            }
            calendar = calendar.push(weekdays);
        }

        let mut weeks = column![].spacing(st.days.spacing);
        for week in grid.iter().take(WEEKS) {
            let mut line = row![].spacing(st.days.spacing);
            if week_numbers {
                let number = calendar::iso_week(week).to_string();
                line = line.push(
                    container(text(number).size(st.week.text.size).color(st.week.text.color).font(st.week.text.font))
                        .width(Length::Fixed(st.week.width))
                        .height(Length::Fixed(st.days.cell_height))
                        .align_x(alignment::Horizontal::Center)
                        .align_y(alignment::Vertical::Center),
                );
            }
            for date in week {
                line = line.push(self.day_cell(*date, month));
            }
            weeks = weeks.push(line);
        }
        calendar = calendar.push(weeks);

        if st.footer.show {
            let footer = row![
                button(text(st.footer.today_text.as_str()).size(st.footer.text.size).color(st.footer.text.color).font(st.footer.text.font))
                    .on_press(Message::Today)
                    .padding(st.footer.today_padding)
                    .style(self.button_style(st.header.radius)),
                Space::new().width(Length::Fill),
                text(st.footer.hint.as_str()).size(st.footer.text.size).color(st.footer.text.color).font(st.footer.text.font),
            ]
            .align_y(alignment::Vertical::Center);
            calendar = calendar.push(footer);
        }

        // Com o painel "hoje", ele fica numa das laterais da grade (ou acima dela).
        let content: Element<'_, Message> = match &st.today_panel {
            Some(panel) => self.with_today_panel(panel, calendar.into(), grid_width),
            None => calendar.into(),
        };

        let (background, border, radius, border_width) = (st.background, st.border, st.radius, st.border_width);
        let shadow = st.shadow.unwrap_or_default();
        let panel = container(content)
            .padding(st.padding)
            .style(move |_: &Theme| container::Style {
                background: Some(background.into()),
                border: Border { color: border, width: border_width, radius: radius.into() },
                shadow,
                ..container::Style::default()
            });
        // Clique dentro do painel não chega à superfície de tela cheia (que fecha).
        let panel = mouse_area(panel).on_press(Message::Ignore);

        let veil = st.veil;
        let placed = container(panel)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(self.placement())
            .align_x(self.h_align())
            .align_y(self.v_align())
            .style(move |_: &Theme| container::Style { background: Some(veil.into()), ..container::Style::default() });
        mouse_area(placed).on_press(Message::Close).into()
    }

    /// Linha do cabeçalho: ‹ (se houver botões), título (clicar volta a hoje) e › .
    fn header(&self) -> Element<'_, Message> {
        let h = &self.style.header;
        let title = button(
            text(self.localized(self.shown.first_day(), &h.month_format))
                .size(h.text.size)
                .font(h.text.font)
                .color(h.text.color)
                .width(Length::Fill)
                .align_x(h.align),
        )
        .on_press(Message::Today)
        .width(Length::Fill)
        .padding(h.title_padding)
        .style(self.button_style(h.radius));

        let mut line = row![].spacing(self.style.spacing).align_y(alignment::Vertical::Center);
        if h.show_buttons {
            line = line.push(self.nav_button(&h.prev_text, Message::Months(-1)));
        }
        line = line.push(title);
        if h.show_buttons {
            line = line.push(self.nav_button(&h.next_text, Message::Months(1)));
        }
        line.into()
    }

    /// Uma célula do dia: hoje tem fundo próprio, outros meses ficam esmaecidos. Com o cursor
    /// em cima, a célula ganha `hover-background` (no dia de hoje, um anel dessa cor). Clicar num
    /// dia de mês vizinho mostra esse mês; nos demais, o clique não faz nada (e não fecha).
    fn day_cell(&self, date: NaiveDate, month: Month) -> Element<'_, Message> {
        let st = &self.style;
        let kind = month.kind_of(date, self.today);
        let weekend = matches!(date.weekday(), Weekday::Sat | Weekday::Sun);
        let (color, background, font) = match kind {
            calendar::DayKind::Today => (st.today.foreground, Some(st.today.background), st.today.font),
            calendar::DayKind::Current if weekend => (st.days.weekend, st.days.weekend_background, st.days.font),
            calendar::DayKind::Current => (st.days.foreground, None, st.days.font),
            calendar::DayKind::Other => (st.days.muted, None, st.days.font),
        };
        let hidden = kind == calendar::DayKind::Other && !st.days.show_other_months;
        let press = match kind {
            calendar::DayKind::Other if !hidden => Message::Show(Month::of(date)),
            _ => Message::Ignore,
        };
        let label_text = if hidden { String::new() } else { date.day().to_string() };
        let label = container(text(label_text).size(st.days.size).color(color).font(font))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(alignment::Horizontal::Center)
            .align_y(alignment::Vertical::Center);
        // `on_press` faz o botão receber o cursor (status Hovered); sem ele, o status seria Disabled.
        button(label)
            .on_press(press)
            .width(Length::Fixed(st.days.cell_width))
            .height(Length::Fixed(st.days.cell_height))
            .padding(0)
            .style(self.day_style(kind, background))
            .into()
    }

    /// Fundo de uma célula: `base` no repouso; com o cursor em cima, `day-hover-background`.
    /// No dia de hoje o fundo não muda: aparece um anel da mesma cor, para não apagar a marcação.
    fn day_style(&self, kind: calendar::DayKind, base: Option<Color>) -> impl Fn(&Theme, btn::Status) -> btn::Style + use<> {
        let hover = self.style.days.hover_background;
        let today = kind == calendar::DayKind::Today;
        let radius = if today { self.style.today.radius } else { self.style.days.radius };
        let (fixed_border, fixed_width) = (self.style.today.border, self.style.today.border_width);
        let ring_width = self.style.today.ring_width;
        move |_: &Theme, status: btn::Status| {
            let hovered = matches!(status, btn::Status::Hovered | btn::Status::Pressed);
            let (background, border) = match (hovered, today) {
                (false, false) => (base, Border::default()),
                (true, false) => (Some(hover), Border::default()),
                // Sem cor, a borda não existe: uma borda transparente ainda recortaria o fundo.
                (false, true) if fixed_border.a > 0.0 => {
                    (base, Border { color: fixed_border, width: fixed_width, radius: 0.0.into() })
                }
                (false, true) => (base, Border::default()),
                (true, true) => (base, Border { color: hover, width: ring_width, radius: 0.0.into() }),
            };
            btn::Style {
                background: background.map(Into::into),
                border: Border { radius: radius.into(), ..border },
                ..btn::Style::default()
            }
        }
    }

    /// Dispõe o painel "hoje" em volta da grade. À esquerda ou à direita, o divisor vertical fica
    /// no meio do vão; acima, é horizontal. O divisor é uma camada sobreposta (stack): ela assume
    /// a altura da grade sem que a linha inteira precise de altura `Fill`, que esticaria o painel
    /// até a borda da tela.
    fn with_today_panel<'a>(
        &'a self,
        panel: &'a TodayPanelStyle,
        calendar: Element<'a, Message>,
        grid_width: f32,
    ) -> Element<'a, Message> {
        let width = panel.divider_width;
        let fill = |color: Color| move |_: &Theme| container::Style { background: Some(color.into()), ..container::Style::default() };
        match panel.position {
            PanelPosition::Top => {
                let body = self.today_panel(panel, Length::Fill);
                let half = panel.spacing / 2.0;
                let rule: Element<'_, Message> = if width > 0.0 {
                    container(Space::new().width(Length::Fill).height(Length::Fixed(width)))
                        .width(Length::Fill)
                        .style(fill(panel.divider))
                        .into()
                } else {
                    Space::new().height(Length::Fixed(0.0)).into()
                };
                // Com a largura da grade: o painel (`Fill`) não estica o conjunto até a borda da tela.
                column![body, Space::new().height(Length::Fixed(half)), rule, Space::new().height(Length::Fixed(half)), calendar]
                    .width(Length::Fixed(grid_width))
                    .align_x(alignment::Horizontal::Center)
                    .into()
            }
            PanelPosition::Left | PanelPosition::Right => {
                let left = panel.position == PanelPosition::Left;
                let body = self.today_panel(panel, Length::Fixed(panel.width));
                let gap = Space::new().width(Length::Fixed(panel.spacing));
                let base: Element<'_, Message> = if left {
                    row![body, gap, calendar]
                } else {
                    row![calendar, gap, body]
                }
                .align_y(alignment::Vertical::Center)
                .into();
                if width <= 0.0 {
                    return base;
                }
                // Meio do vão entre o painel e a grade; a linha tem a espessura do divisor.
                let edge = if left { panel.width } else { grid_width };
                let divider_x = edge + panel.spacing / 2.0 - width / 2.0;
                let line = container(Space::new().width(Length::Fixed(width)).height(Length::Fill))
                    .height(Length::Fill)
                    .style(fill(panel.divider));
                let overlay = container(line).padding(Padding { left: divider_x, ..Padding::ZERO }).height(Length::Fill);
                stack![base, overlay].into()
            }
        }
    }

    /// Painel "hoje": número do dia, dia da semana, mês de ano e horário, cada linha opcional.
    /// Fica centralizado na altura da grade (pelo alinhamento da linha). Clicar nele volta ao
    /// mês atual.
    fn today_panel(&self, panel: &TodayPanelStyle, width: Length) -> Element<'_, Message> {
        let today = self.today;
        let mut lines = column![].align_x(alignment::Horizontal::Center);
        if panel.show_day {
            let number = text(today.day().to_string()).size(panel.day.size).font(panel.day.font).color(panel.day.color);
            lines = lines.push(number);
        }
        if panel.show_weekday {
            let weekday = self.localized(today, &panel.weekday_format);
            lines = lines.push(text(weekday).size(panel.weekday.size).color(panel.weekday.color).font(panel.weekday.font));
        }
        if panel.show_month {
            let month = self.localized(today, &panel.month_format);
            lines = lines.push(text(month).size(panel.month.size).color(panel.month.color).font(panel.month.font));
        }
        // Horário logo abaixo; sem `time-format` a linha some.
        if let Some(format) = &panel.time_format {
            let now = Local::now().format_localized(format, self.cfg.locale).to_string();
            let time = text(now).size(panel.time.size).font(panel.time.font).color(panel.time.color);
            lines = lines.push(container(time).padding(Padding { top: panel.time_gap, ..Padding::ZERO }));
        }

        let clickable = mouse_area(container(lines).width(Length::Fill).align_x(alignment::Horizontal::Center))
            .on_press(Message::Today);
        let background = panel.background;
        let (radius, padding) = (panel.radius, panel.padding);
        container(clickable)
            .width(width)
            .padding(padding)
            .align_y(alignment::Vertical::Center)
            .style(move |_: &Theme| container::Style {
                background: Some(background.into()),
                border: Border { radius: radius.into(), ..Border::default() },
                ..container::Style::default()
            })
            .into()
    }

    fn nav_button(&self, label: &str, message: Message) -> Element<'_, Message> {
        let h = &self.style.header;
        // Os botões ‹ › usam o peso normal, como antes; o título é que leva `font-weight`.
        let font = Font { weight: Weight::Normal, ..h.text.font };
        button(text(label.to_string()).size(h.text.size).color(h.text.color).font(font))
            .on_press(message)
            .padding(h.nav_padding)
            .style(self.button_style(h.radius))
            .into()
    }

    /// Botão sem fundo; com o cursor em cima, usa `hover-background`.
    fn button_style(&self, radius: f32) -> impl Fn(&Theme, btn::Status) -> btn::Style + use<> {
        let hover = self.style.header.hover_background;
        let fg = self.style.header.text.color;
        move |_: &Theme, status: btn::Status| {
            let hovered = matches!(status, btn::Status::Hovered | btn::Status::Pressed);
            btn::Style {
                background: hovered.then_some(hover.into()),
                text_color: fg,
                border: Border { radius: radius.into(), ..Border::default() },
                ..btn::Style::default()
            }
        }
    }

    /// Afastamento do painel até a borda: cada lado vale só se o painel encosta nele.
    fn placement(&self) -> Padding {
        let m = self.cfg.margin;
        let p = self.cfg.position;
        Padding {
            top: if p.is_top() { m.top } else { 0.0 },
            bottom: if p.is_bottom() { m.bottom } else { 0.0 },
            left: if p.is_left() { m.left } else { 0.0 },
            right: if p.is_right() { m.right } else { 0.0 },
        }
    }

    fn h_align(&self) -> alignment::Horizontal {
        let p = self.cfg.position;
        if p.is_left() {
            alignment::Horizontal::Left
        } else if p.is_right() {
            alignment::Horizontal::Right
        } else {
            alignment::Horizontal::Center
        }
    }

    fn v_align(&self) -> alignment::Vertical {
        let p = self.cfg.position;
        if p.is_top() {
            alignment::Vertical::Top
        } else if p.is_bottom() {
            alignment::Vertical::Bottom
        } else {
            alignment::Vertical::Center
        }
    }
}

/// Teclas: ←/→, PgUp/PgDn e h/l mudam o mês; ↑/↓ mudam o ano; Home e t voltam a hoje;
/// Esc e q fecham. Com Ctrl, Alt ou Super a tecla não é usada aqui.
fn handle_event(event: Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event else {
        return None;
    };
    if modifiers.control() || modifiers.alt() || modifiers.logo() {
        return None;
    }
    match key.as_ref() {
        Key::Named(Named::Escape) => Some(Message::Close),
        Key::Named(Named::ArrowLeft | Named::PageUp) => Some(Message::Months(-1)),
        Key::Named(Named::ArrowRight | Named::PageDown) => Some(Message::Months(1)),
        Key::Named(Named::ArrowUp) => Some(Message::Months(-12)),
        Key::Named(Named::ArrowDown) => Some(Message::Months(12)),
        Key::Named(Named::Home) => Some(Message::Today),
        Key::Character("h") => Some(Message::Months(-1)),
        Key::Character("l") => Some(Message::Months(1)),
        Key::Character("t") => Some(Message::Today),
        Key::Character("q") => Some(Message::Close),
        _ => None,
    }
}

/// Primeira letra em maiúscula, o resto como está.
fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}
