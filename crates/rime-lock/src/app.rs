//! Interface da tela de bloqueio. A mesma tela aparece em todos os monitores.
//!
//! A senha não usa um `text_input`: o teclado é lido direto dos eventos, porque o
//! foco vai para a superfície do monitor ativo e um campo de texto em cada monitor
//! teria foco só num deles. Assim qualquer monitor recebe a digitação.

use std::time::{Duration, Instant};

use chrono::Local;
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, column, container, image, row, stack, text};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Event, Length, Padding, Subscription, Task, Theme};
use iced::{alignment, event, window};
use iced_sessionlock::to_session_message;

use crate::caps;
use crate::style::clock_lines;
use crate::pam::{self, Outcome};
use crate::secret::{self, Secret};
use crate::style::Settings;

/// Diagnóstico com `RIME_LOCK_DEBUG=1`: registra o tipo de tecla, o tamanho da senha e
/// os desenhos por monitor na saída de erro. Nunca registra o que foi digitado.
pub(crate) fn debug_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RIME_LOCK_DEBUG").is_some_and(|v| !v.is_empty() && v != "0"))
}

macro_rules! debug {
    ($($arg:tt)*) => {
        if $crate::app::debug_enabled() {
            // Sem eprintln!: ele entra em pânico se a saída de erro fechou (--daemonize).
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "rime-lock[debug] {}", format_args!($($arg)*));
        }
    };
}
pub(crate) use debug;

#[to_session_message]
#[derive(Debug, Clone)]
pub enum Message {
    Tick,
    /// Quadro da animação de resposta às teclas.
    Frame,
    Key(KeyAction),
    AuthDone(Outcome),
    /// LED do Caps Lock relido logo depois da tecla Caps Lock.
    CapsLed(Option<bool>),
    /// Imagem de fundo decodificada (e desfocada) numa thread; `None` se falhou.
    Background(Option<image::Handle>),
}

#[derive(Debug, Clone)]
pub enum KeyAction {
    Text { text: String, shift: bool },
    CapsLock,
    Backspace,
    Clear,
    Submit,
}

#[derive(Debug, Clone, PartialEq)]
enum Status {
    Idle,
    Checking,
    Failed(String),
}

pub struct App {
    s: Settings,
    user: String,
    display_name: String,
    password: Secret,
    status: Status,
    failures: u32,
    /// Última tecla digitada, para o salto da bolinha nova.
    feedback: Option<Instant>,
    /// Início do tremor do campo (senha errada).
    shake: Option<Instant>,
    /// Estado do Caps Lock, se conhecido.
    caps_lock: Option<bool>,
    /// Última leitura do LED. O LED só vale quando muda: um LED parado (teclado sem
    /// luz, compositor que não o atualiza) não desmente o que as letras digitadas mostram.
    caps_led: Option<bool>,
    clock: String,
    date: String,
    image: Option<image::Handle>,
}

impl App {
    pub fn new(s: Settings, user: String, full_name: Option<String>, image: Option<image::Handle>) -> Self {
        let mut app = Self {
            display_name: full_name.unwrap_or_else(|| user.clone()),
            user,
            password: Secret::new(),
            status: Status::Idle,
            failures: 0,
            feedback: None,
            shake: None,
            caps_lock: None,
            caps_led: None,
            clock: String::new(),
            date: String::new(),
            image,
            s,
        };
        app.refresh_time();
        if app.s.show_caps_lock {
            app.caps_led = caps::led_state();
            app.caps_lock = app.caps_led;
        }
        app
    }

    fn refresh_time(&mut self) {
        let now = Local::now();
        if self.s.show_clock {
            // `\n` no formato (dois caracteres no .conf) quebra a linha: horas em cima dos minutos.
            self.clock = clock_lines(&now.format_localized(&self.s.clock_format, self.s.locale).to_string());
        }
        if self.s.show_date {
            self.date = now.format_localized(&self.s.date_format, self.s.locale).to_string();
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => {
                self.refresh_time();
                // O Caps Lock pode mudar por outro teclado; o LED diz o estado atual.
                if self.s.show_caps_lock {
                    self.apply_led(caps::led_state());
                }
            }
            Message::Frame => {
                if self.feedback_progress().is_none() {
                    self.feedback = None;
                }
                if self.shake_progress().is_none() {
                    self.shake = None;
                }
            }
            Message::CapsLed(state) => self.apply_led(state),
            Message::Background(handle) => {
                if handle.is_some() {
                    self.image = handle;
                }
            }
            Message::Key(action) => {
                let kind = match &action {
                    KeyAction::Text { .. } => "texto",
                    KeyAction::CapsLock => "caps lock",
                    KeyAction::Backspace => "backspace",
                    KeyAction::Clear => "limpar",
                    KeyAction::Submit => "enter",
                };
                let task = self.on_key(action);
                debug!("update: tecla {kind}; senha com {} caracteres; estado {:?}", self.password.char_count(), self.status_name());
                return task;
            }
            Message::AuthDone(outcome) => match outcome {
                Outcome::Success => return Task::done(Message::UnLock),
                Outcome::Denied { messages } => {
                    self.failures += 1;
                    let mut msg = if messages.is_empty() { self.s.message.wrong_text.clone() } else { messages.join(" ") };
                    if self.failures > 1 {
                        msg.push_str(&format!(" ({} tentativas)", self.failures));
                    }
                    self.status = Status::Failed(msg);
                    self.start_shake();
                }
                Outcome::Error(e) => {
                    self.status = Status::Failed(format!("Erro do PAM: {e}"));
                    self.start_shake();
                }
            },
            Message::UnLock => {}
        }
        Task::none()
    }

    fn on_key(&mut self, action: KeyAction) -> Task<Message> {
        // O Caps Lock é acompanhado mesmo durante a conferência.
        if let KeyAction::CapsLock = action {
            return self.on_caps_lock();
        }
        if let KeyAction::Text { text, shift } = &action
            && self.s.show_caps_lock
            && let Some(on) = caps::infer(text, *shift)
        {
            self.caps_lock = Some(on);
        }
        if self.status == Status::Checking {
            return Task::none();
        }
        match action {
            KeyAction::CapsLock => {}
            KeyAction::Text { mut text, .. } => {
                // Tudo ou nada: se não couber (ou tiver nulo), a tecla é ignorada.
                self.password.push_str(&text);
                // A cópia desta tecla também sai da memória.
                // SAFETY: os bytes são da própria String, que não é mais usada depois.
                unsafe { secret::zero_bytes(text.as_mut_ptr(), text.len()) };
                self.start_feedback();
                if matches!(self.status, Status::Failed(_)) {
                    self.status = Status::Idle;
                }
            }
            KeyAction::Backspace => {
                self.password.pop_char();
            }
            KeyAction::Clear => self.password.clear(),
            KeyAction::Submit => {
                if self.password.is_empty() {
                    return Task::none();
                }
                let secret = std::mem::take(&mut self.password);
                self.status = Status::Checking;
                self.feedback = None;
                let service = self.s.pam_service.clone();
                let user = self.user.clone();
                return Task::perform(
                    async move {
                        let (tx, rx) = iced::futures::channel::oneshot::channel();
                        std::thread::spawn(move || {
                            let _ = tx.send(pam::authenticate(&service, &user, &secret));
                        });
                        rx.await.unwrap_or_else(|_| Outcome::Error("a conferência da senha falhou".into()))
                    },
                    Message::AuthDone,
                );
            }
        }
        Task::none()
    }

    fn on_caps_lock(&mut self) -> Task<Message> {
        if !self.s.show_caps_lock {
            return Task::none();
        }
        // Palpite imediato; o LED (atualizado pelo compositor logo depois) confirma.
        self.caps_lock = self.caps_lock.map(|on| !on);
        Task::perform(
            async {
                let (tx, rx) = iced::futures::channel::oneshot::channel();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(80));
                    let _ = tx.send(caps::led_state());
                });
                rx.await.ok().flatten()
            },
            Message::CapsLed,
        )
    }

    fn apply_led(&mut self, led: Option<bool>) {
        if led != self.caps_led {
            self.caps_led = led;
            if led.is_some() {
                self.caps_lock = led;
            }
        }
    }

    fn start_shake(&mut self) {
        if !self.s.input.shake.is_zero() && self.s.input.shake_distance > 0.0 {
            self.shake = Some(Instant::now());
        }
    }

    /// Andamento do tremor de 0 a 1; `None` fora dele.
    fn shake_progress(&self) -> Option<f32> {
        let t = self.shake?.elapsed().as_secs_f32() / self.s.input.shake.as_secs_f32();
        (t < 1.0).then_some(t)
    }

    /// Deslocamento horizontal do campo: oscila quatro vezes e vai parando.
    fn shake_offset(&self) -> f32 {
        self.shake_progress()
            .map(|t| self.s.input.shake_distance * (t * std::f32::consts::TAU * 4.0).sin() * (1.0 - t))
            .unwrap_or(0.0)
    }

    fn start_feedback(&mut self) {
        if !self.s.input.feedback.is_zero() {
            self.feedback = Some(Instant::now());
        }
    }

    /// Andamento da animação do salto da bolinha, de 0 (tecla agora) a 1 (fim); `None` fora dela.
    fn feedback_progress(&self) -> Option<f32> {
        let at = self.feedback?;
        let t = at.elapsed().as_secs_f32() / self.s.input.feedback.as_secs_f32();
        (t < 1.0).then_some(t)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![event::listen_with(on_event)];
        if self.s.show_clock || self.s.show_date {
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick));
        }
        // ~60 quadros por segundo só enquanto a animação dura.
        if self.feedback.is_some() || self.shake.is_some() {
            subs.push(iced::time::every(Duration::from_millis(16)).map(|_| Message::Frame));
        }
        Subscription::batch(subs)
    }

    fn status_name(&self) -> &'static str {
        match self.status {
            Status::Idle => "ocioso",
            Status::Checking => "conferindo",
            Status::Failed(_) => "falhou",
        }
    }

    pub fn view<'a>(&'a self, window: window::Id) -> Element<'a, Message> {
        debug!("view: monitor {window:?}; {} caracteres", self.password.char_count());
        let s = &self.s;
        // Relógio e data formam um bloco; o espaço entre eles é `clock-date-spacing`.
        let mut head = column![].spacing(s.clock_date_spacing).align_x(Alignment::Center);
        if s.show_clock {
            let mut clock = text(&self.clock).size(s.clock.size).color(s.clock.color).font(s.clock.font);
            if let Some(factor) = s.clock_line_height {
                clock = clock.line_height(factor);
            }
            head = head.push(clock);
        }
        if s.show_date {
            head = head.push(text(&self.date).size(s.date.size).color(s.date.color).font(s.date.font));
        }
        let mut col = column![].spacing(s.spacing).align_x(Alignment::Center);
        if s.show_clock || s.show_date {
            col = col.push(head);
            col = col.push(Space::new().height(s.spacing));
        }
        if s.show_user {
            col = col.push(text(&self.display_name).size(s.user.size).color(s.user.color).font(s.user.font));
        }
        // O campo fica entre margens que somam sempre o mesmo: o tremor só troca
        // espaço de um lado para o outro, sem mexer no resto da tela.
        let dist = s.input.shake_distance;
        let off = self.shake_offset();
        col = col.push(container(self.view_input()).padding(Padding {
            left: dist + off,
            right: dist - off,
            ..Padding::ZERO
        }));

        let (msg, color) = match &self.status {
            Status::Idle => ("", s.message.color),
            Status::Checking => (s.message.checking_text.as_str(), s.message.color),
            Status::Failed(m) => (m.as_str(), s.message.error),
        };
        let line = |t: &'a str, c: Color| {
            text(t).size(s.message.size).color(c).font(s.message.font).align_x(Alignment::Center)
        };
        let mut lines = column![].spacing(s.message.line_gap).align_x(Alignment::Center);
        if !msg.is_empty() {
            lines = lines.push(line(msg, color));
        }
        if s.show_caps_lock && self.caps_lock == Some(true) {
            lines = lines.push(line(s.message.caps_lock_text.as_str(), s.message.warning));
        }
        // Caixa de tamanho reservado: a tela não pula quando as mensagens aparecem. Sem
        // recorte: se a mensagem for maior que a caixa, ela sobra para fora, mas aparece.
        let box_width = s.message.box_width.unwrap_or(s.input.width * 1.5);
        let box_height = s.message.box_height.unwrap_or(s.message.size * 4.2);
        // Linha com espaçadores de altura reservada: a altura da linha é a do maior filho, então
        // a caixa tem pelo menos box_height e cresce se a mensagem for mais alta (nada é cortado).
        // O texto fica centralizado, com quebra dentro de box_width.
        let reserved = |w: Length| Space::new().width(w).height(box_height);
        let message_row = row![
            reserved(Length::Fill),
            container(lines),
            reserved(Length::Fill),
        ]
        .width(box_width)
        .align_y(Alignment::Center);
        col = col.push(message_row);

        // Cartão opcional atrás do conteúdo; no padrão é transparente e sem espaço.
        let p = &s.panel;
        let (bg, border, border_width, radius) = (p.background, p.border, p.border_width, p.radius);
        let shadow = p.shadow.unwrap_or_default();
        let card = container(col).padding(p.padding).style(move |_: &Theme| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { color: border, width: border_width, radius: radius.into() },
            shadow,
            ..Default::default()
        });

        let content = container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(self.placement())
            .align_x(self.h_align())
            .align_y(self.v_align());
        let mut layers = stack![].width(Length::Fill).height(Length::Fill);
        if let Some(handle) = &self.image {
            let (dim, dim_color) = (s.dim, s.dim_color);
            layers = layers
                .push(image(handle.clone()).content_fit(ContentFit::Cover).width(Length::Fill).height(Length::Fill))
                .push(container(Space::new()).width(Length::Fill).height(Length::Fill).style(move |_: &Theme| {
                    container::Style { background: Some(Background::Color(dim_color.scale_alpha(dim))), ..Default::default() }
                }));
        }
        layers.push(content).into()
    }

    /// Afastamento do conjunto até a borda: cada lado vale só se o conjunto encosta nele.
    fn placement(&self) -> Padding {
        let m = self.s.margin;
        let (h, v) = (self.s.position.horizontal(), self.s.position.vertical());
        Padding {
            top: if v == alignment::Vertical::Top { m.top } else { 0.0 },
            bottom: if v == alignment::Vertical::Bottom { m.bottom } else { 0.0 },
            left: if h == alignment::Horizontal::Left { m.left } else { 0.0 },
            right: if h == alignment::Horizontal::Right { m.right } else { 0.0 },
        }
    }

    fn h_align(&self) -> alignment::Horizontal {
        self.s.position.horizontal()
    }

    fn v_align(&self) -> alignment::Vertical {
        self.s.position.vertical()
    }

    fn view_input(&self) -> Element<'_, Message> {
        let i = &self.s.input;
        let progress = self.feedback_progress();
        // Suavização: rápido no começo, lento no fim.
        let fade = |t: f32| 1.0 - (1.0 - t).powi(3);
        // Campo vazio e ocioso com `show-input-when-empty = false`: some, mas o espaço fica.
        let hidden = !i.show_when_empty && self.password.is_empty() && self.status == Status::Idle;
        // Espaço interno dos lados (padrão: metade da altura, como antes).
        let pad = i.padding.unwrap_or(i.height / 2.0);

        let content: Element<'_, Message> = if hidden {
            Space::new().into()
        } else if self.password.is_empty() {
            text(i.placeholder_text.as_str()).size(i.font_size).color(i.placeholder).font(self.s.font).into()
        } else {
            // Círculos desenhados (não um caractere da fonte, que pode sair minúsculo),
            // até caber no campo; o mais novo salta e encolhe até o tamanho normal.
            let d = i.dot_size.unwrap_or((i.font_size * 0.6).round().max(4.0));
            let gap = i.dot_spacing.unwrap_or((d * 0.6).round());
            let color = i.dot_color.unwrap_or(i.foreground);
            let round = i.dot_radius;
            let fit = ((i.width - 2.0 * pad) / (d + gap)).max(1.0) as usize;
            let count = self.password.char_count().min(fit);
            let dot = move |size: f32| {
                let corner = round.map(|r| r.min(size / 2.0)).unwrap_or(size / 2.0);
                container(Space::new()).width(size).height(size).style(move |_: &Theme| container::Style {
                    background: Some(Background::Color(color)),
                    border: Border { radius: corner.into(), ..Default::default() },
                    ..Default::default()
                })
            };
            let mut dots = row![].spacing(gap).align_y(Alignment::Center);
            for _ in 0..count - 1 {
                dots = dots.push(dot(d));
            }
            let size = match progress {
                Some(t) => d * (1.0 + i.feedback_scale * (1.0 - fade(t))),
                None => d,
            }
            .round();
            dots.push(dot(size)).into()
        };

        let base = match self.status {
            Status::Checking => i.border_checking,
            Status::Failed(_) => i.border_error,
            Status::Idle if !self.password.is_empty() => i.border_focus,
            Status::Idle => i.border,
        };
        let (background, radius) = (i.background, i.radius);
        let shadow = if hidden { iced::Shadow::default() } else { i.shadow.unwrap_or_default() };
        let (fill, border_width) = if hidden { (None, 0.0) } else { (Some(Background::Color(background)), i.border_width) };
        // O conteúdo fica entre as margens laterais e alinhado como `alignment` manda.
        let inner = container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(Padding { left: pad, right: pad, ..Padding::ZERO })
            .align_x(i.align)
            .align_y(alignment::Vertical::Center);
        container(inner)
            .width(i.width)
            .height(i.height)
            .clip(true)
            .style(move |_: &Theme| container::Style {
                background: fill,
                border: Border { color: base, width: border_width, radius: radius.into() },
                shadow,
                ..Default::default()
            })
            .into()
    }
}

/// Teclas de qualquer monitor viram ações sobre a senha.
fn on_event(event: Event, _status: event::Status, window: window::Id) -> Option<Message> {
    let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, text, .. }) = event else {
        return None;
    };
    debug!(
        "evento: tecla no monitor {window:?}; nomeada={}; com texto={}; modificadores={modifiers:?}",
        matches!(key, Key::Named(_)),
        text.as_ref().is_some_and(|t| !t.is_empty())
    );
    let action = match key.as_ref() {
        Key::Named(Named::CapsLock) => KeyAction::CapsLock,
        Key::Named(Named::Enter) => KeyAction::Submit,
        Key::Named(Named::Escape) => KeyAction::Clear,
        Key::Named(Named::Backspace) if modifiers.control() => KeyAction::Clear,
        Key::Named(Named::Backspace) => KeyAction::Backspace,
        Key::Character("u") if modifiers.control() => KeyAction::Clear,
        _ if modifiers.control() || modifiers.alt() || modifiers.logo() => return None,
        _ => {
            let t = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control))?;
            KeyAction::Text { text: t.to_string(), shift: modifiers.shift() }
        }
    };
    Some(Message::Key(action))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rime_core::colors::DEFAULT_COLORS;
    use rime_core::{Conf, Diagnostics, Palette};
    use crate::secret::CAPACITY;

    fn app() -> App {
        let mut d = Diagnostics::new("teste");
        let cconf = Conf::parse(DEFAULT_COLORS, "colors", &mut d);
        let palette = Palette::from_conf(&cconf, &mut d);
        let conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        let mut s = Settings::from_conf(&conf, &palette, &mut d);
        // Sem o LED do Caps Lock: o teste não depende do teclado de quem roda.
        s.show_caps_lock = false;
        App::new(s, "usuario".into(), None, None)
    }

    fn type_text(app: &mut App, t: &str, shift: bool) {
        let _ = app.update(Message::Key(KeyAction::Text { text: t.into(), shift }));
    }

    fn press(app: &mut App, action: KeyAction) {
        let _ = app.update(Message::Key(action));
    }

    #[test]
    fn typing_backspace_and_clear_work_through_update() {
        let mut app = app();
        type_text(&mut app, "a", false);
        type_text(&mut app, "ç", false);
        type_text(&mut app, "😀", false);
        assert_eq!(app.password.char_count(), 3);
        assert_eq!(&app.password.bytes()[..7], "aç😀".as_bytes());

        press(&mut app, KeyAction::Backspace);
        assert_eq!(app.password.char_count(), 2);
        assert!(app.password.bytes()[3..].iter().all(|&b| b == 0), "o emoji saiu sem zerar os bytes");

        press(&mut app, KeyAction::Backspace);
        press(&mut app, KeyAction::Backspace);
        press(&mut app, KeyAction::Backspace);
        assert!(app.password.is_empty());
        assert!(app.password.bytes().iter().all(|&b| b == 0));

        type_text(&mut app, "senha", false);
        press(&mut app, KeyAction::Clear);
        assert!(app.password.is_empty());
        assert!(app.password.bytes().iter().all(|&b| b == 0), "limpar deixou bytes da senha");
    }

    #[test]
    fn input_beyond_capacity_is_ignored_whole() {
        let mut app = app();
        type_text(&mut app, &"x".repeat(CAPACITY), false);
        type_text(&mut app, "y", false);
        assert_eq!(app.password.char_count(), CAPACITY);
        assert!(!app.password.bytes().contains(&b'y'));
    }

    #[test]
    fn backspace_on_empty_password_is_harmless() {
        let mut app = app();
        press(&mut app, KeyAction::Backspace);
        press(&mut app, KeyAction::Clear);
        assert!(app.password.is_empty());
    }
}
