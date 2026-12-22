//! Interface: um painel com o mês, numa superfície layer-shell de tela cheia e transparente.
//! Um clique fora do painel fecha; as teclas mudam o mês e fecham.

use chrono::{Datelike, Local, NaiveDate, Weekday};
use iced::keyboard::{self, key::Named, Key};
use iced::widget::button::{self as btn};
use iced::widget::{button, column, container, mouse_area, row, stack, text, Space};
use iced::{alignment, event, window, Border, Color, Element, Event, Font, Length, Padding, Subscription, Task, Theme};
use iced_layershell::to_layer_message;

use crate::calendar::{self, Month, WEEKS};
use crate::config::Config;
use rime_core::instance::{self, Remote};
use crate::style::{Style, TodayPanelStyle};
use crate::time::{self, Precision};

/// Espessura do anel que mostra o cursor sobre o dia de hoje (ele mantém o próprio fundo).
const TODAY_RING_WIDTH: f32 = 2.0;
/// Espaço entre o mês de ano e a linha do horário no painel "hoje".
const TIME_GAP: f32 = 14.0;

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
    font: Font,
    today: NaiveDate,
    shown: Month,
    /// Com que frequência o horário muda (segundo se o formato mostra segundos).
    precision: Precision,
}

/// Fonte padrão definida pelo `.conf` (`[window] font`; vazio = a sans-serif do fontconfig).
pub fn base_font(style: &Style) -> Font {
    rime_core::iced_ext::font(style.font_family.as_deref())
}

impl App {
    pub fn new(cfg: Config, style: Style) -> (Self, Task<Message>) {
        let today = Local::now().date_naive();
        let font = base_font(&style);
        let format = style.today_panel.as_ref().and_then(|p| p.time_format.as_deref());
        let precision = Precision::for_format(format);
        (Self { cfg, style, font, today, shown: Month::of(today), precision }, Task::none())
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

    /// Mês e ano com a inicial maiúscula, no idioma configurado (ex.: "Dezembro 2026").
    fn month_name(&self, date: NaiveDate) -> String {
        capitalize(&date.format_localized("%B %Y", self.cfg.locale).to_string())
    }

    pub fn view(&self) -> Element<'_, Message> {
        let st = &self.style;
        let month = self.shown;
        let grid = month.grid(self.cfg.first_weekday);
        let grid_width = st.cell_width * 7.0
            + if self.cfg.week_numbers { st.week_width + st.spacing } else { 0.0 };

        let header = row![
            self.nav_button("‹", Message::Months(-1), st.header_size),
            button(
                text(self.month_name(month.first_day()))
                    .size(st.header_size)
                    .font(Font { weight: st.header_weight, ..self.font })
                    .color(st.header_foreground)
                    .align_x(alignment::Horizontal::Center),
            )
            .on_press(Message::Today)
            .width(Length::Fill)
            .padding([4, 8])
            .style(self.button_style(st.header_radius)),
            self.nav_button("›", Message::Months(1), st.header_size),
        ]
        .spacing(st.spacing)
        .align_y(alignment::Vertical::Center);

        let mut weekdays = row![].spacing(0);
        if self.cfg.week_numbers {
            weekdays = weekdays.push(Space::new().width(Length::Fixed(st.week_width)));
        }
        for day in grid[0].iter() {
            let label = capitalize(&day.format_localized("%a", self.cfg.locale).to_string());
            weekdays = weekdays.push(
                container(text(label).size(st.weekday.size).color(st.weekday.color).font(self.font))
                    .width(Length::Fixed(st.cell_width))
                    .align_x(alignment::Horizontal::Center),
            );
        }

        let mut weeks = column![].spacing(0);
        for week in grid.iter().take(WEEKS) {
            let mut line = row![].spacing(0);
            if self.cfg.week_numbers {
                let number = calendar::iso_week(week).to_string();
                line = line.push(
                    container(text(number).size(st.week_size).color(st.week_color).font(self.font))
                        .width(Length::Fixed(st.week_width))
                        .height(Length::Fixed(st.cell_height))
                        .align_x(alignment::Horizontal::Center)
                        .align_y(alignment::Vertical::Center),
                );
            }
            for date in week {
                line = line.push(self.day_cell(*date, month));
            }
            weeks = weeks.push(line);
        }

        let footer = row![
            button(text("Hoje").size(st.footer.size).color(st.footer.color).font(self.font))
                .on_press(Message::Today)
                .padding([2, 8])
                .style(self.button_style(st.header_radius)),
            Space::new().width(Length::Fill),
            text("←→ mês · ↑↓ ano · Esc fecha").size(st.footer.size).color(st.footer.color).font(self.font),
        ]
        .align_y(alignment::Vertical::Center);

        let calendar = column![header, weekdays, weeks, footer]
            .spacing(st.spacing)
            .width(Length::Fixed(grid_width));

        // Com o painel "hoje", ele fica à esquerda da grade e o divisor fica no meio do vão entre
        // os dois. O divisor é uma camada sobreposta (stack): ela assume a altura da grade sem que
        // a linha inteira precise de altura `Fill`, que esticaria o painel até a borda da tela.
        let content: Element<'_, Message> = match &st.today_panel {
            Some(panel) => {
                let base = row![self.today_panel(panel), Space::new().width(Length::Fixed(panel.spacing)), calendar]
                    .align_y(alignment::Vertical::Center);
                let divider_x = panel.width + panel.spacing / 2.0 - 0.5;
                let line = container(Space::new().width(Length::Fixed(1.0)).height(Length::Fill))
                    .height(Length::Fill)
                    .style(container_fill(panel.divider));
                let overlay = container(line)
                    .padding(Padding { left: divider_x, ..Padding::ZERO })
                    .height(Length::Fill);
                stack![base, overlay].into()
            }
            None => calendar.into(),
        };

        let (background, border, radius, border_width) = (st.background, st.border, st.radius, st.border_width);
        let panel = container(content)
            .padding(st.padding)
            .style(move |_: &Theme| container::Style {
                background: Some(background.into()),
                border: Border { color: border, width: border_width, radius: radius.into() },
                ..container::Style::default()
            });
        // Clique dentro do painel não chega à superfície de tela cheia (que fecha).
        let panel = mouse_area(panel).on_press(Message::Ignore);

        let placed = container(panel)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(self.placement())
            .align_x(self.h_align())
            .align_y(self.v_align());
        mouse_area(placed).on_press(Message::Close).into()
    }

    /// Uma célula do dia: hoje tem fundo próprio, outros meses ficam esmaecidos. Com o cursor
    /// em cima, a célula ganha `hover-background` (no dia de hoje, um anel dessa cor). Clicar num
    /// dia de mês vizinho mostra esse mês; nos demais, o clique não faz nada (e não fecha).
    fn day_cell(&self, date: NaiveDate, month: Month) -> Element<'_, Message> {
        let st = &self.style;
        let kind = month.kind_of(date, self.today);
        let weekend = matches!(date.weekday(), Weekday::Sat | Weekday::Sun);
        let (color, background) = match kind {
            calendar::DayKind::Today => (st.today_foreground, Some(st.today_background)),
            calendar::DayKind::Current if weekend => (st.weekend, None),
            calendar::DayKind::Current => (st.foreground, None),
            calendar::DayKind::Other => (st.muted, None),
        };
        let press = match kind {
            calendar::DayKind::Other => Message::Show(Month::of(date)),
            _ => Message::Ignore,
        };
        let label = container(text(date.day().to_string()).size(st.day_size).color(color).font(self.font))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(alignment::Horizontal::Center)
            .align_y(alignment::Vertical::Center);
        // `on_press` faz o botão receber o cursor (status Hovered); sem ele, o status seria Disabled.
        button(label)
            .on_press(press)
            .width(Length::Fixed(st.cell_width))
            .height(Length::Fixed(st.cell_height))
            .padding(0)
            .style(self.day_style(kind, background))
            .into()
    }

    /// Fundo de uma célula: `base` no repouso; com o cursor em cima, `day-hover-background`.
    /// No dia de hoje o fundo não muda: aparece um anel da mesma cor, para não apagar a marcação.
    fn day_style(&self, kind: calendar::DayKind, base: Option<Color>) -> impl Fn(&Theme, btn::Status) -> btn::Style + use<> {
        let hover = self.style.day_hover_background;
        let radius = self.style.day_radius;
        let today = kind == calendar::DayKind::Today;
        move |_: &Theme, status: btn::Status| {
            let hovered = matches!(status, btn::Status::Hovered | btn::Status::Pressed);
            let (background, border) = match (hovered, today) {
                (false, _) => (base, Border::default()),
                (true, false) => (Some(hover), Border::default()),
                (true, true) => (base, Border { color: hover, width: TODAY_RING_WIDTH, radius: 0.0.into() }),
            };
            btn::Style {
                background: background.map(Into::into),
                border: Border { radius: radius.into(), ..border },
                ..btn::Style::default()
            }
        }
    }

    /// Painel "hoje": número do dia, dia da semana por extenso, mês de ano e horário. Fica
    /// centralizado na altura da grade (pelo alinhamento da linha). Clicar nele volta ao mês atual.
    fn today_panel(&self, panel: &TodayPanelStyle) -> Element<'_, Message> {
        let today = self.today;
        let number = text(today.day().to_string())
            .size(panel.day_size)
            .font(Font { weight: panel.day_weight, ..self.font })
            .color(panel.day_color);
        let weekday = capitalize(&today.format_localized("%A", self.cfg.locale).to_string());
        let mut lines = column![
            number,
            text(weekday).size(panel.font_size).color(panel.foreground).font(self.font),
            text(self.month_name(today)).size(panel.font_size).color(panel.muted).font(self.font),
        ]
        .align_x(alignment::Horizontal::Center);
        // Horário logo abaixo de "Mês Ano"; vazio em `time-format` esconde a linha.
        if let Some(format) = &panel.time_format {
            let now = Local::now().format_localized(format, self.cfg.locale).to_string();
            let time = text(now)
                .size(panel.time_size)
                .font(Font { weight: panel.time_weight, ..self.font })
                .color(panel.time_color);
            lines = lines.push(container(time).padding(Padding { top: TIME_GAP, ..Padding::ZERO }));
        }

        let clickable = mouse_area(container(lines).width(Length::Fill).align_x(alignment::Horizontal::Center))
            .on_press(Message::Today);
        container(clickable).width(Length::Fixed(panel.width)).align_y(alignment::Vertical::Center).into()
    }

    fn nav_button(&self, label: &str, message: Message, size: f32) -> Element<'_, Message> {
        button(text(label.to_string()).size(size).color(self.style.header_foreground).font(self.font))
            .on_press(message)
            .padding([2, 10])
            .style(self.button_style(self.style.header_radius))
            .into()
    }

    /// Botão sem fundo; com o cursor em cima, usa `hover-background`.
    fn button_style(&self, radius: f32) -> impl Fn(&Theme, btn::Status) -> btn::Style + use<> {
        let hover = self.style.hover_background;
        let fg = self.style.header_foreground;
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

    /// Afastamento do painel até a borda: a margem vertical vale no topo ou na base, a
    /// horizontal na esquerda ou na direita.
    fn placement(&self) -> Padding {
        let [v, h] = self.cfg.margin;
        let p = self.cfg.position;
        Padding {
            top: if p.is_top() { v } else { 0.0 },
            bottom: if p.is_bottom() { v } else { 0.0 },
            left: if p.is_left() { h } else { 0.0 },
            right: if p.is_right() { h } else { 0.0 },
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

/// Fundo sólido de uma cor (usado no divisor).
fn container_fill(color: iced::Color) -> impl Fn(&Theme) -> container::Style {
    move |_: &Theme| container::Style { background: Some(color.into()), ..container::Style::default() }
}

/// Primeira letra em maiúscula, o resto como está.
fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}
