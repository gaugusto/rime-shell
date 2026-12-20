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
use iced::{event, window};
use iced_sessionlock::to_session_message;

use crate::caps;
use crate::pam::{self, Outcome, Secret};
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

/// Capacidade reservada para a senha: evita realocações, que deixariam cópias antigas
/// (não apagadas) na memória.
const PASSWORD_CAPACITY: usize = 512;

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

/// Última tecla, para a animação de resposta (brilho na borda, salto da bolinha nova).
#[derive(Debug, Clone, Copy)]
struct Feedback {
    at: Instant,
    typed: bool,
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
    password: String,
    status: Status,
    failures: u32,
    feedback: Option<Feedback>,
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
            password: String::with_capacity(PASSWORD_CAPACITY),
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
            self.clock = now.format_localized(&self.s.clock_format, self.s.locale).to_string();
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
                debug!("update: tecla {kind}; senha com {} caracteres; estado {:?}", self.password.chars().count(), self.status_name());
                return task;
            }
            Message::AuthDone(outcome) => match outcome {
                Outcome::Success => return Task::done(Message::UnLock),
                Outcome::Denied { messages } => {
                    self.failures += 1;
                    let mut msg = if messages.is_empty() { "Senha incorreta".to_string() } else { messages.join(" ") };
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
            KeyAction::Text { text: t, .. } => {
                if self.password.len() + t.len() <= PASSWORD_CAPACITY {
                    self.password.push_str(&t);
                }
                self.start_feedback(true);
                if matches!(self.status, Status::Failed(_)) {
                    self.status = Status::Idle;
                }
            }
            KeyAction::Backspace => {
                if self.password.pop().is_some() {
                    self.start_feedback(false);
                }
            }
            KeyAction::Clear => {
                if !self.password.is_empty() {
                    pam::wipe(&mut self.password);
                    self.start_feedback(false);
                }
            }
            KeyAction::Submit => {
                if self.password.is_empty() {
                    return Task::none();
                }
                let secret = Secret::new(std::mem::replace(&mut self.password, String::with_capacity(PASSWORD_CAPACITY)));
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

    fn start_feedback(&mut self, typed: bool) {
        if !self.s.input.feedback.is_zero() {
            self.feedback = Some(Feedback { at: Instant::now(), typed });
        }
    }

    /// Andamento da animação de 0 (tecla agora) a 1 (fim); `None` fora dela.
    fn feedback_progress(&self) -> Option<(f32, bool)> {
        let fb = self.feedback?;
        let t = fb.at.elapsed().as_secs_f32() / self.s.input.feedback.as_secs_f32();
        (t < 1.0).then_some((t, fb.typed))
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
        debug!("view: monitor {window:?}; {} caracteres", self.password.chars().count());
        let s = &self.s;
        let mut col = column![].spacing(s.spacing).align_x(Alignment::Center);
        if s.show_clock {
            col = col.push(text(&self.clock).size(s.clock.size).color(s.clock.color).font(s.clock.font));
        }
        if s.show_date {
            col = col.push(text(&self.date).size(s.date.size).color(s.date.color).font(s.date.font));
        }
        if s.show_clock || s.show_date {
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
            Status::Checking => ("Verificando…", s.message.color),
            Status::Failed(m) => (m.as_str(), s.message.error),
        };
        let line = |t: &'a str, c: Color| text(t).size(s.message.size).color(c).font(s.font).align_x(Alignment::Center);
        let mut lines = column![].spacing(4).align_x(Alignment::Center);
        if !msg.is_empty() {
            lines = lines.push(line(msg, color));
        }
        if s.show_caps_lock && self.caps_lock == Some(true) {
            lines = lines.push(line("Caps Lock ativado", s.message.warning));
        }
        // Altura fixa para a tela não pular quando as mensagens aparecem.
        col = col.push(
            container(lines).width(s.input.width * 1.5).height(s.message.size * 4.2).align_x(Alignment::Center),
        );

        let content = container(col).center(Length::Fill);
        let mut layers = stack![].width(Length::Fill).height(Length::Fill);
        if let Some(handle) = &self.image {
            let dim = s.dim;
            layers = layers
                .push(image(handle.clone()).content_fit(ContentFit::Cover).width(Length::Fill).height(Length::Fill))
                .push(container(Space::new()).width(Length::Fill).height(Length::Fill).style(move |_: &Theme| {
                    container::Style { background: Some(Background::Color(Color::BLACK.scale_alpha(dim))), ..Default::default() }
                }));
        }
        layers.push(content).into()
    }

    fn view_input(&self) -> Element<'_, Message> {
        let i = &self.s.input;
        let progress = self.feedback_progress();
        // Suavização: rápido no começo, lento no fim.
        let fade = |t: f32| 1.0 - (1.0 - t).powi(3);

        let content: Element<'_, Message> = if self.password.is_empty() {
            text(i.placeholder_text.as_str()).size(i.font_size).color(i.placeholder).font(self.s.font).into()
        } else {
            // Círculos desenhados (não um caractere da fonte, que pode sair minúsculo),
            // até caber no campo; o mais novo salta e encolhe até o tamanho normal.
            let d = (i.font_size * 0.6).round().max(4.0);
            let gap = (d * 0.6).round();
            let fit = ((i.width - i.height) / (d + gap)).max(1.0) as usize;
            let count = self.password.chars().count().min(fit);
            let dot = |size: f32, color: Color| {
                container(Space::new()).width(size).height(size).style(move |_: &Theme| container::Style {
                    background: Some(Background::Color(color)),
                    border: Border { radius: (size / 2.0).into(), ..Default::default() },
                    ..Default::default()
                })
            };
            let mut dots = row![].spacing(gap).align_y(Alignment::Center);
            for _ in 0..count - 1 {
                dots = dots.push(dot(d, i.foreground));
            }
            let (size, color) = match progress {
                Some((t, true)) => {
                    let k = 1.0 - fade(t);
                    ((d * (1.0 + 0.8 * k)).round(), mix(i.foreground, i.key_highlight, k))
                }
                _ => (d, i.foreground),
            };
            dots.push(dot(size, color)).into()
        };

        let base = match self.status {
            Status::Checking => i.border_checking,
            Status::Failed(_) => i.border_error,
            Status::Idle if !self.password.is_empty() => i.border_focus,
            Status::Idle => i.border,
        };
        // A borda acende na cor da tecla (digitar ou apagar) e volta à cor do estado.
        let (border_color, extra) = match progress {
            Some((t, typed)) => {
                let k = 1.0 - fade(t);
                let flash = if typed { i.key_highlight } else { i.delete_highlight };
                (mix(base, flash, k), k)
            }
            None => (base, 0.0),
        };
        let (background, radius, width) = (i.background, i.radius, i.border_width + extra);
        container(content)
            .width(i.width)
            .height(i.height)
            .center_x(i.width)
            .center_y(i.height)
            .clip(true)
            .style(move |_: &Theme| container::Style {
                background: Some(Background::Color(background)),
                border: Border { color: border_color, width, radius: radius.into() },
                ..Default::default()
            })
            .into()
    }
}

/// Mistura `a` com `b` na proporção `k` (0 = só `a`, 1 = só `b`).
fn mix(a: Color, b: Color, k: f32) -> Color {
    let k = k.clamp(0.0, 1.0);
    Color { r: a.r + (b.r - a.r) * k, g: a.g + (b.g - a.g) * k, b: a.b + (b.b - a.b) * k, a: a.a + (b.a - a.a) * k }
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

    #[test]
    fn mix_colors() {
        let (a, b) = (Color::BLACK, Color::WHITE);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, 0.5).r, 0.5);
        assert_eq!(mix(a, b, 2.0), b);
    }
}
