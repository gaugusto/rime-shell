//! Largura mínima de um conteúdo: o conteúdo centra-se numa largura de pelo menos `min` e cresce
//! quando é mais largo (`min-width` é mínimo, não largura fixa).
//!
//! Um widget próprio, porque o `Stack` do iced dimensiona-se pelo primeiro filho: com um espaço
//! invisível de altura zero na base, o conteúdo era esmagado. Este widget só troca o layout; o
//! resto (árvore de estado, desenho, eventos, sobreposições) é delegado ao conteúdo, como o
//! `Container` do iced faz.

use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Layout, Shell, Widget};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector};

/// Envolve `content` com a largura mínima `min` (zero ou menos = o próprio conteúdo).
pub fn min_box<'a, M: 'a>(min: f32, content: Element<'a, M>) -> Element<'a, M> {
    if min <= 0.0 {
        return content;
    }
    Element::new(MinWidth { content, min })
}

struct MinWidth<'a, M> {
    content: Element<'a, M>,
    min: f32,
}

impl<M> Widget<M, Theme, Renderer> for MinWidth<'_, M> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.content.as_widget_mut().layout(tree, renderer, limits);
        let (left, right) = margins(child.size().width, self.min, limits.max().width);
        let padding = iced::Padding { top: 0.0, right, bottom: 0.0, left };
        layout::Node::container(child, padding)
    }

    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.content.as_widget_mut().operate(tree, layout.children().next().unwrap(), renderer, operation);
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
        self.content.as_widget_mut().update(
            tree,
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
        self.content.as_widget().mouse_interaction(tree, layout.children().next().unwrap(), cursor, viewport, renderer)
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
        self.content.as_widget().draw(tree, renderer, theme, style, layout.children().next().unwrap(), cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(tree, layout.children().next().unwrap(), renderer, viewport, translation)
    }
}

impl<'a, M: 'a> From<MinWidth<'a, M>> for Element<'a, M> {
    fn from(widget: MinWidth<'a, M>) -> Self {
        Element::new(widget)
    }
}

/// Folgas à esquerda e à direita para centrar um conteúdo de `width` numa largura de `min`, sem
/// passar de `max`. Devolve `(esquerda, direita)`; a soma é a diferença para a largura final.
pub fn margins(width: f32, min: f32, max: f32) -> (f32, f32) {
    let target = min.min(max).max(width);
    let extra = target - width;
    let left = extra / 2.0;
    (left, extra - left)
}

#[cfg(test)]
mod tests {
    use super::margins;

    #[test]
    fn minimo_cresce_mas_nao_encolhe() {
        // Conteúdo menor que o mínimo: centrado na largura mínima.
        assert_eq!(margins(60.0, 90.0, f32::INFINITY), (15.0, 15.0));
        // Conteúdo maior que o mínimo: sem folga, o conteúdo inteiro.
        assert_eq!(margins(120.0, 90.0, f32::INFINITY), (0.0, 0.0));
        // Não passa do máximo que o pai aceita.
        assert_eq!(margins(20.0, 90.0, 50.0), (15.0, 15.0));
    }
}
