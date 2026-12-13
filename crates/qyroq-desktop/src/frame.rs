use crate::ui::Message;
use iced::advanced::{
    Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
    widget::{Operation, Tree},
};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector, window::Direction};

struct Frame<'a> {
    content: Element<'a, Message>,
}
pub fn wrap<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(Frame {
        content: content.into(),
    })
}
fn edge(bounds: Rectangle, cursor: mouse::Cursor) -> Option<Direction> {
    let p = cursor.position_in(bounds)?;
    let left = p.x < 4.;
    let right = p.x > bounds.width - 4.;
    let top = p.y < 4.;
    let bottom = p.y > bounds.height - 4.;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(Direction::NorthWest),
        (_, true, true, _) => Some(Direction::NorthEast),
        (true, _, _, true) => Some(Direction::SouthWest),
        (_, true, _, true) => Some(Direction::SouthEast),
        (true, _, _, _) => Some(Direction::West),
        (_, true, _, _) => Some(Direction::East),
        (_, _, true, _) => Some(Direction::North),
        (_, _, _, true) => Some(Direction::South),
        _ => None,
    }
}
impl Widget<Message, Theme, Renderer> for Frame<'_> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content]);
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
        ) && let Some(direction) = edge(layout.bounds(), cursor)
        {
            shell.publish(Message::Resize(direction));
            shell.capture_event();
            return;
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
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
        match edge(layout.bounds(), cursor) {
            Some(Direction::North | Direction::South) => mouse::Interaction::ResizingVertically,
            Some(Direction::East | Direction::West) => mouse::Interaction::ResizingHorizontally,
            Some(Direction::NorthWest | Direction::SouthEast) => {
                mouse::Interaction::ResizingDiagonallyDown
            }
            Some(_) => mouse::Interaction::ResizingDiagonallyUp,
            None => self.content.as_widget().mouse_interaction(
                &tree.children[0],
                layout,
                cursor,
                viewport,
                renderer,
            ),
        }
    }
    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut Tree,
        layout: Layout<'a>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'a, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}
