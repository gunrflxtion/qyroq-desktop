use crate::ui::Message;
use iced::advanced::{
    Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
    widget::{Operation, Tree},
};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector};
struct Popover<'a> {
    base: Element<'a, Message>,
    menu: Option<Element<'a, Message>>,
    align_left: bool,
    context: Option<(Message, Message, Point)>,
}
pub fn model<'a>(
    base: impl Into<Element<'a, Message>>,
    menu: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Popover {
        base: base.into(),
        menu,
        align_left: false,
        context: None,
    })
}
pub fn access<'a>(
    base: impl Into<Element<'a, Message>>,
    menu: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Popover {
        base: base.into(),
        menu,
        align_left: true,
        context: None,
    })
}
pub fn context<'a>(
    base: impl Into<Element<'a, Message>>,
    menu: Option<Element<'a, Message>>,
    open: Message,
    close: Message,
    point: Point,
) -> Element<'a, Message> {
    Element::new(Popover {
        base: base.into(),
        menu,
        align_left: true,
        context: Some((open, close, point)),
    })
}
impl Widget<Message, Theme, Renderer> for Popover<'_> {
    fn size(&self) -> Size<Length> {
        self.base.as_widget().size()
    }
    fn children(&self) -> Vec<Tree> {
        let mut result = vec![Tree::new(&self.base)];
        if let Some(menu) = &self.menu {
            result.push(Tree::new(menu));
        }
        result
    }
    fn diff(&self, tree: &mut Tree) {
        if let Some(menu) = &self.menu {
            tree.diff_children(&[&self.base, menu]);
        } else {
            tree.diff_children(&[&self.base]);
        }
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.base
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
        self.base.as_widget().draw(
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
        self.base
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
        if let Some((open, _, _)) = &self.context
            && matches!(
                event,
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))
            )
            && let Some(point) = cursor.position_over(layout.bounds())
            && viewport.contains(point)
        {
            shell.publish(Message::ContextAt(Box::new(open.clone()), point));
            shell.capture_event();
            return;
        }
        self.base.as_widget_mut().update(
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
        self.base.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut Tree,
        layout: Layout<'a>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'a, Message, Theme, Renderer>> {
        let Some(menu) = self.menu.as_mut() else {
            return self.base.as_widget_mut().overlay(
                &mut tree.children[0],
                layout,
                renderer,
                viewport,
                translation,
            );
        };
        let b = layout.bounds();
        Some(overlay::Element::new(Box::new(Menu {
            content: menu,
            tree: &mut tree.children[1],
            align_left: self.align_left,
            context: self
                .context
                .as_ref()
                .map(|(_, close, point)| (close.clone(), *point + translation)),
            anchor: Rectangle {
                x: b.x + translation.x,
                y: b.y + translation.y,
                ..b
            },
        })))
    }
}
struct Menu<'a, 'b> {
    content: &'a mut Element<'b, Message>,
    tree: &'a mut Tree,
    anchor: Rectangle,
    align_left: bool,
    context: Option<(Message, Point)>,
}
impl overlay::Overlay<Message, Theme, Renderer> for Menu<'_, '_> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let content = self.content.as_widget_mut().layout(
            self.tree,
            renderer,
            &layout::Limits::new(Size::ZERO, Size::new(260., (bounds.height - 24.).max(1.))),
        );
        let size = content.size();
        let (x, y) = if let Some((_, point)) = &self.context {
            (
                point.x,
                if point.y + size.height + 8. <= bounds.height {
                    point.y
                } else {
                    point.y - size.height
                },
            )
        } else {
            (
                if self.align_left {
                    self.anchor.x
                } else {
                    self.anchor.x + self.anchor.width - size.width
                },
                self.anchor.y - size.height - 8.,
            )
        };
        let x = x.clamp(8., (bounds.width - size.width - 8.).max(8.));
        let y = y.clamp(8., (bounds.height - size.height - 8.).max(8.));
        layout::Node::with_children(bounds, vec![content.move_to(Point::new(x, y))])
    }
    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        self.content.as_widget().draw(
            self.tree,
            renderer,
            theme,
            style,
            layout.children().next().unwrap(),
            cursor,
            &layout.bounds(),
        );
    }
    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        let child = layout.children().next().unwrap();
        let escape = matches!(
            event,
            Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                ..
            })
        );
        if escape
            || (matches!(
                event,
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            ) && !cursor.is_over(child.bounds()))
        {
            shell.publish(
                self.context
                    .as_ref()
                    .map_or(Message::ModelMenu(false), |(close, _)| close.clone()),
            );
            shell.capture_event();
            return;
        }
        self.content.as_widget_mut().update(
            self.tree,
            event,
            child,
            cursor,
            renderer,
            clipboard,
            shell,
            &layout.bounds(),
        );
    }
    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            self.tree,
            layout.children().next().unwrap(),
            cursor,
            &layout.bounds(),
            renderer,
        )
    }
    fn operate(&mut self, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.content.as_widget_mut().operate(
            self.tree,
            layout.children().next().unwrap(),
            renderer,
            operation,
        );
    }
}
