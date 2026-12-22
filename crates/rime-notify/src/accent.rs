//! Cartão com faixa de destaque. A faixa é um widget próprio, porque ela tem de ter a altura do
//! conteúdo: com a faixa em altura `Fill` dentro de uma pilha, o cartão colapsava a zero numa lista
//! rolável (a central), e os itens sumiam. Aqui o corpo é medido primeiro e a faixa recebe a altura
//! dele. Como o `minwidth.rs` da rime-bar, o widget só troca o layout: estado, eventos, operações e
//! sobreposições são delegados ao corpo.

use iced::advanced::layout::{self, Limits};
use iced::advanced::renderer::Quad;
use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Layout, Renderer as _, Shell, Widget};
use iced::widget::canvas;
use iced::{Background, Border, Color, Element, Event, Length, Point, Rectangle, Renderer, Shadow, Size, Theme, Vector};

/// Aparência da caixa atrás do corpo: fundo, sombra e a borda por cima.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    pub background: Color,
    pub shadow: Shadow,
    pub edge: Color,
    pub edge_width: f32,
    pub radius: iced::border::Radius,
}

/// Faixa de destaque, desenhada sobre o cartão inteiro, no lado dela. A curva externa de cada canto
/// do lado da faixa é o raio externo do cartão menos a borda; a faixa vai meio pixel por baixo da
/// borda (a borda é desenhada depois, por cima), para não sobrar um fio do fundo entre as duas.
pub struct Strip {
    pub color: Color,
    /// Espessura da borda (a faixa começa na borda e avança `accent` pixels para dentro).
    pub border: f32,
    pub accent: f32,
    /// Raios externos dos cantos do lado da faixa.
    pub top: f32,
    pub bottom: f32,
    /// `true`: a faixa está à direita.
    pub right: bool,
}

/// Altura da curva de um canto: `c` é o centro (medido da borda externa), `rr` o raio da curva, `d`
/// a distância à borda do lado da faixa. Fora do arco, a altura é a do ponto de tangência.
fn arc_y(d: f32, c: f32, rr: f32) -> f32 {
    if d >= c {
        c - rr
    } else {
        c - (rr * rr - (c - d) * (c - d)).max(0.0).sqrt()
    }
}

impl<Message> canvas::Program<Message> for Strip {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let (w, h) = (bounds.width, bounds.height);
        let bw = self.border;
        // Centro e raio da curva interna, meio pixel para fora (embaixo da borda).
        let (ct, rt) = (self.top.max(bw), (self.top - bw).max(0.0) + 0.5);
        let (cb, rb) = (self.bottom.max(bw), (self.bottom - bw).max(0.0) + 0.5);
        let (d0, d1) = (bw - 0.5, bw + self.accent);
        let steps = ((d1 - d0) * 4.0).ceil().max(16.0) as usize;
        let right = self.right;
        let x_of = move |d: f32| if right { w - d } else { d };
        let at = move |i: usize| d0 + (d1 - d0) * i as f32 / steps as f32;
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let path = canvas::Path::new(|p| {
            p.move_to(Point::new(x_of(d0), arc_y(d0, ct, rt)));
            for i in 1..=steps {
                let d = at(i);
                p.line_to(Point::new(x_of(d), arc_y(d, ct, rt)));
            }
            for i in (0..=steps).rev() {
                let d = at(i);
                p.line_to(Point::new(x_of(d), h - arc_y(d, cb, rb)));
            }
            p.close();
        });
        frame.fill(&path, self.color);
        vec![frame.into_geometry()]
    }
}

/// Cartão com faixa: `body` define o tamanho (com `width` e `height` como nos outros widgets), a
/// faixa ocupa o lado dela com a altura do corpo.
pub fn accented<'a, M: 'a>(body: Element<'a, M>, strip: Strip, style: Style, width: Length, height: Length) -> Element<'a, M> {
    Element::new(Accented {
        body,
        accent: strip.accent,
        right: strip.right,
        strip: canvas(strip).width(Length::Fill).height(Length::Fill).into(),
        style,
        width,
        height,
    })
}

struct Accented<'a, M> {
    body: Element<'a, M>,
    strip: Element<'a, M>,
    /// Largura da faixa e lado dela (`true`: direita).
    accent: f32,
    right: bool,
    style: Style,
    width: Length,
    height: Length,
}

impl<M> Widget<M, Theme, Renderer> for Accented<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> layout::Node {
        let body = self.body.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        let size = limits.resolve(self.width, self.height, body.size());
        let accent = self.accent;
        let strip_limits = Limits::new(Size::new(accent, size.height), Size::new(accent, size.height));
        let strip = self.strip.as_widget_mut().layout(&mut tree.children[1], renderer, &strip_limits);
        let x = if self.right { size.width - accent } else { 0.0 };
        layout::Node::with_children(size, vec![body, strip.move_to(Point::new(x, 0.0))])
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn state(&self) -> tree::State {
        tree::State::None
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.body), Tree::new(&self.strip)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.body, &self.strip]);
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.body.as_widget_mut().operate(&mut tree.children[0], layout.children().next().unwrap(), renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        self.body.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.children().next().unwrap(),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.body.as_widget().mouse_interaction(&tree.children[0], layout.children().next().unwrap(), cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let s = &self.style;
        // Fundo e sombra; depois a faixa, o corpo; por cima, só a borda cobre a borda da faixa.
        renderer.fill_quad(
            Quad {
                bounds,
                border: Border { radius: s.radius, ..Border::default() },
                shadow: s.shadow,
                snap: false,
            },
            Background::Color(s.background),
        );
        let mut kids = layout.children();
        let body = kids.next().unwrap();
        let strip = kids.next().unwrap();
        self.strip.as_widget().draw(&tree.children[1], renderer, theme, style, strip, cursor, viewport);
        self.body.as_widget().draw(&tree.children[0], renderer, theme, style, body, cursor, viewport);
        renderer.fill_quad(
            Quad {
                bounds,
                border: Border { color: s.edge, width: s.edge_width, radius: s.radius },
                shadow: Shadow::default(),
                snap: false,
            },
            Background::Color(Color::TRANSPARENT),
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        self.body.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), renderer, viewport, translation)
    }
}
