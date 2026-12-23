//! Segurar para ativar: a contagem de um botão enquanto o Enter, a letra de atalho ou o botão
//! esquerdo do mouse é mantido. Lógica pura, sem interface: quem chama passa os instantes
//! (o `app.rs` usa `Instant::now()` e os quadros da janela), e a parte de cor também é função.

use std::f32::consts::FRAC_PI_2;
use std::time::{Duration, Instant};

use iced::gradient::Linear;
use iced::keyboard::key::Physical;
use iced::{Background, Color};

/// Distância mínima entre duas paradas do degradê. As posições são guardadas em f16 pelo
/// iced, que não separa valores vizinhos perto de 1; 0,002 fica acima desse passo.
const EDGE: f32 = 0.002;

/// De onde veio a pressão: o botão esquerdo do mouse ou uma tecla física. A física, e não a
/// lógica, porque Shift ou AltGr pressionados no meio mudam a tecla lógica.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Pointer,
    Key(Physical),
}

/// Uma contagem em andamento: o botão, quem a começou, quando e quanto tempo dura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hold {
    index: usize,
    source: Source,
    started: Instant,
    duration: Duration,
}

impl Hold {
    /// Posição do botão que está sendo segurado.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Parte já passada da contagem, de 0 a 1. Com duração zero, já está completa.
    pub fn progress(&self, now: Instant) -> f32 {
        let total = self.duration.as_secs_f32();
        if total <= 0.0 {
            return 1.0;
        }
        (now.saturating_duration_since(self.started).as_secs_f32() / total).clamp(0.0, 1.0)
    }
}

/// A contagem atual, se houver. Só uma por vez: uma nova pressão substitui a anterior. Também
/// guarda as teclas físicas presas: não basta o campo `repeat` do iced, porque a camada
/// layer-shell manda a repetição automática com `repeat = false`.
#[derive(Debug, Default)]
pub struct Holds {
    current: Option<Hold>,
    pressed: Vec<Physical>,
}

impl Holds {
    pub fn current(&self) -> Option<&Hold> {
        self.current.as_ref()
    }

    /// Começa a contagem do botão `index`, substituindo a que houver.
    pub fn start(&mut self, index: usize, source: Source, now: Instant, duration: Duration) {
        self.current = Some(Hold { index, source, started: now, duration });
    }

    /// Solta uma fonte: cancela a contagem só se ela veio dessa mesma fonte (a mesma tecla
    /// física, ou o ponteiro). Soltar outra tecla não cancela.
    pub fn release(&mut self, source: Source) {
        if self.current.is_some_and(|h| h.source == source) {
            self.current = None;
        }
    }

    pub fn cancel(&mut self) {
        self.current = None;
    }

    /// Registra uma tecla pressionada e diz se é repetição: a marca `repeat` do iced ou uma tecla
    /// que já estava presa. Vale para qualquer tecla, mesmo as que o menu não traduz.
    pub fn key_down(&mut self, physical: Physical, repeat: bool) -> bool {
        let held = self.pressed.contains(&physical);
        if !held {
            self.pressed.push(physical);
        }
        repeat || held
    }

    /// Tecla solta: sai do conjunto e cancela a contagem que ela começou (só a dela).
    pub fn key_up(&mut self, physical: Physical) {
        self.pressed.retain(|p| *p != physical);
        self.release(Source::Key(physical));
    }

    /// Perda do foco: esquece as teclas presas e cancela a contagem.
    pub fn unfocus(&mut self) {
        self.pressed.clear();
        self.cancel();
    }

    /// Se a contagem já completou, tira-a e devolve a posição do botão. Chamado a cada quadro:
    /// depois de devolver, não há mais contagem, e soltar ou repetir a tecla não ativa nada.
    pub fn finish(&mut self, now: Instant) -> Option<usize> {
        match self.current {
            Some(hold) if hold.progress(now) >= 1.0 => {
                self.current = None;
                Some(hold.index)
            }
            _ => None,
        }
    }
}

/// Cor de `top` (com alfa) sobre `below`: a composição comum (sobre-posição) de duas cores.
pub fn over(top: Color, below: Color) -> Color {
    let a = top.a + below.a * (1.0 - top.a);
    if a <= 0.0 {
        return Color::TRANSPARENT;
    }
    let mix = |t: f32, b: f32| (t * top.a + b * below.a * (1.0 - top.a)) / a;
    Color { r: mix(top.r, below.r), g: mix(top.g, below.g), b: mix(top.b, below.b), a }
}

/// Fundo de um botão com o preenchimento de `progress` (0 a 1), da esquerda para a direita:
/// a parte preenchida é `fill` sobre `base` e o resto é `base`, com corte seco na borda (um
/// degradê linear com duas paradas quase iguais). O fundo continua sendo um único preenchimento,
/// então os cantos arredondados e o layout não mudam.
pub fn progress_background(base: Color, fill: Color, progress: f32) -> Background {
    let p = progress.clamp(0.0, 1.0);
    let filled = over(fill, base);
    if p <= 0.0 {
        return base.into();
    }
    if p >= 1.0 - EDGE {
        return filled.into();
    }
    // 90° é da esquerda para a direita (o ângulo 0 aponta para cima).
    let gradient = Linear::new(FRAC_PI_2)
        .add_stop(0.0, filled)
        .add_stop(p, filled)
        .add_stop(p + EDGE, base)
        .add_stop(1.0, base);
    Background::Gradient(gradient.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::keyboard::key::Code;

    const KEY_S: Physical = Physical::Code(Code::KeyS);

    fn tecla(code: Code) -> Source {
        Source::Key(Physical::Code(code))
    }

    const SEC: Duration = Duration::from_secs(1);

    #[test]
    fn progresso_vai_de_zero_a_um_e_completa() {
        let t0 = Instant::now();
        let mut h = Holds::default();
        h.start(2, Source::Pointer, t0, SEC);
        let hold = *h.current().unwrap();
        assert_eq!(hold.index(), 2);
        assert_eq!(hold.progress(t0), 0.0);
        assert!((hold.progress(t0 + Duration::from_millis(250)) - 0.25).abs() < 1e-6);
        assert_eq!(h.finish(t0 + Duration::from_millis(999)), None);
        assert_eq!(h.finish(t0 + SEC), Some(2));
        assert!(h.current().is_none(), "a contagem completa sai da lista");
        assert_eq!(h.finish(t0 + SEC * 2), None, "completa uma vez só");
    }

    #[test]
    fn duracao_zero_completa_na_hora() {
        let t0 = Instant::now();
        let mut h = Holds::default();
        h.start(0, tecla(Code::Enter), t0, Duration::ZERO);
        assert_eq!(h.current().unwrap().progress(t0), 1.0);
        assert_eq!(h.finish(t0), Some(0));
    }

    #[test]
    fn nova_pressao_substitui_a_anterior() {
        let t0 = Instant::now();
        let mut h = Holds::default();
        h.start(0, Source::Pointer, t0, SEC);
        h.start(1, tecla(Code::KeyS), t0 + Duration::from_millis(400), SEC);
        let hold = h.current().unwrap();
        assert_eq!(hold.index(), 1);
        assert_eq!(hold.source, tecla(Code::KeyS));
        assert_eq!(hold.progress(t0 + Duration::from_millis(400)), 0.0, "a contagem recomeça");
    }

    #[test]
    fn soltar_a_mesma_tecla_cancela() {
        let t0 = Instant::now();
        let mut h = Holds::default();
        h.start(0, tecla(Code::Enter), t0, SEC);
        h.release(tecla(Code::Enter));
        assert!(h.current().is_none());
        assert_eq!(h.finish(t0 + SEC * 2), None);
    }

    #[test]
    fn soltar_outra_tecla_nao_cancela() {
        // A seta usada logo antes de Enter é solta depois: não pode cancelar a contagem.
        let t0 = Instant::now();
        let mut h = Holds::default();
        h.start(0, tecla(Code::Enter), t0, SEC);
        h.release(tecla(Code::ArrowRight));
        assert!(h.current().is_some());
        assert_eq!(h.finish(t0 + SEC), Some(0));
    }

    #[test]
    fn soltar_o_botao_cancela_so_a_contagem_do_ponteiro() {
        let t0 = Instant::now();
        let mut h = Holds::default();
        h.start(3, Source::Pointer, t0, SEC);
        h.release(tecla(Code::Enter));
        assert!(h.current().is_some(), "tecla solta não cancela a do ponteiro");
        h.release(Source::Pointer);
        assert!(h.current().is_none());
        h.start(1, tecla(Code::Enter), t0, SEC);
        h.release(Source::Pointer);
        assert!(h.current().is_some(), "o ponteiro solto não cancela a da tecla");
    }

    #[test]
    fn repeticao_de_tecla_presa_sem_marca_do_iced() {
        // A camada layer-shell manda a repetição com `repeat = false`: a tecla presa é que conta.
        let mut h = Holds::default();
        assert!(!h.key_down(Physical::Code(Code::Enter), false));
        assert!(h.key_down(Physical::Code(Code::Enter), false));
        assert!(h.key_down(Physical::Code(Code::Enter), false));
        h.key_up(Physical::Code(Code::Enter));
        assert!(!h.key_down(Physical::Code(Code::Enter), false), "solta e pressionada de novo é pressão nova");
        assert!(h.key_down(KEY_S, true), "a marca do iced continua valendo");
    }

    #[test]
    fn tecla_sem_traducao_nao_muda_a_repeticao_do_enter() {
        // Super+Enter: o Super é registrado mesmo sem tradução; soltá-lo não faz o Enter contar
        // como pressão nova.
        let mut h = Holds::default();
        assert!(!h.key_down(Physical::Code(Code::Enter), false));
        assert!(!h.key_down(Physical::Code(Code::SuperLeft), false));
        h.key_up(Physical::Code(Code::SuperLeft));
        assert!(h.key_down(Physical::Code(Code::Enter), false));
    }

    #[test]
    fn seta_com_enter_preso_nao_reinicia_a_contagem() {
        let t0 = Instant::now();
        let mut h = Holds::default();
        assert!(!h.key_down(Physical::Code(Code::Enter), false));
        h.start(0, tecla(Code::Enter), t0, SEC);
        // A seta cancela a contagem; o Enter continua preso e repete.
        assert!(!h.key_down(Physical::Code(Code::ArrowRight), false));
        h.cancel();
        h.key_up(Physical::Code(Code::ArrowRight));
        assert!(h.key_down(Physical::Code(Code::Enter), false), "repetição, não pressão");
        assert!(h.current().is_none());
        assert_eq!(h.finish(t0 + SEC * 2), None);
    }

    #[test]
    fn foco_perdido_esquece_as_teclas_presas() {
        let t0 = Instant::now();
        let mut h = Holds::default();
        h.key_down(Physical::Code(Code::Enter), false);
        h.start(0, tecla(Code::Enter), t0, SEC);
        h.unfocus();
        assert!(h.current().is_none());
        assert!(!h.key_down(Physical::Code(Code::Enter), false), "depois do foco, nada está preso");
    }

    #[test]
    fn cancelar_limpa_a_contagem() {
        let t0 = Instant::now();
        let mut h = Holds::default();
        h.start(0, Source::Pointer, t0, SEC);
        h.cancel();
        assert!(h.current().is_none());
        assert_eq!(h.finish(t0 + SEC), None);
    }

    #[test]
    fn fundo_sem_progresso_e_cheio() {
        let base = Color::from_rgb(0.1, 0.1, 0.1);
        let fill = Color { a: 0.5, ..Color::WHITE };
        assert_eq!(progress_background(base, fill, 0.0), Background::Color(base));
        let cheio = over(fill, base);
        assert_eq!(progress_background(base, fill, 1.0), Background::Color(cheio));
    }

    #[test]
    fn composicao_com_alfa() {
        let base = Color { a: 0.5, ..Color::BLACK };
        let fill = Color { a: 0.5, ..Color::WHITE };
        let c = over(fill, base);
        // Alfa: 0,5 + 0,5 · 0,5 = 0,75; a cor é a mistura ponderada pelo alfa de cada camada.
        assert!((c.a - 0.75).abs() < 1e-6);
        // Vermelho: a branca (0,5 de alfa) pesa 0,5; a preta, com o alfa 0,25 restante, pesa 0.
        assert!((c.r - 0.5 / 0.75).abs() < 1e-6, "{}", c.r);
        assert_eq!(over(Color::TRANSPARENT, Color::TRANSPARENT), Color::TRANSPARENT);
        assert_eq!(over(Color::WHITE, base), Color::WHITE);
    }

    #[test]
    fn degrade_corta_no_progresso() {
        let base = Color::from_rgb(0.1, 0.1, 0.1);
        let fill = Color::from_rgb(0.9, 0.2, 0.2);
        let Background::Gradient(iced::gradient::Gradient::Linear(linear)) = progress_background(base, fill, 0.4) else {
            panic!("esperava degradê");
        };
        let stops: Vec<_> = linear.stops.iter().flatten().copied().collect();
        assert_eq!(stops.len(), 4);
        assert!(stops.iter().all(|s| (0.0..=1.0).contains(&s.offset)));
        assert_eq!(stops[0].color, over(fill, base));
        assert_eq!(stops[1].offset, 0.4);
        assert_eq!(stops[1].color, over(fill, base));
        assert!((stops[2].offset - 0.402).abs() < 1e-6);
        assert_eq!(stops[2].color, base);
        assert_eq!(stops[3].color, base);
    }

    #[test]
    fn progresso_fora_do_intervalo_e_limitado() {
        let base = Color::BLACK;
        let fill = Color::WHITE;
        assert_eq!(progress_background(base, fill, -1.0), Background::Color(base));
        assert_eq!(progress_background(base, fill, 7.0), Background::Color(over(fill, base)));
    }
}
