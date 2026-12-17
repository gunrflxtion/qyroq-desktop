use taffy::prelude::*;

#[derive(Clone, Copy, Debug)]
pub struct Columns {
    pub left: f32,
    pub center: f32,
    pub right: f32,
}
pub fn columns(width: f32, left_open: bool, right_open: bool, settings: bool) -> Columns {
    let mut tree = TaffyTree::<()>::new();
    let left = if settings || (left_open && (!right_open || width >= 1000.)) {
        220.
    } else {
        52.
    };
    let right = if right_open && !settings { 260. } else { 0. };
    let make = |width: Dimension, grow: f32| Style {
        size: Size {
            width,
            height: Dimension::auto(),
        },
        flex_grow: grow,
        flex_shrink: 0.,
        min_size: Size {
            width: LengthPercentageAuto::length(0.),
            height: LengthPercentageAuto::auto(),
        },
        ..Default::default()
    };
    let a = tree
        .new_leaf(make(Dimension::length(left), 0.))
        .expect("valid rail");
    let b = tree
        .new_leaf(make(Dimension::auto(), 1.))
        .expect("valid workspace");
    let c = tree
        .new_leaf(make(Dimension::length(right), 0.))
        .expect("valid inspector");
    let root = tree
        .new_with_children(
            Style {
                size: Size {
                    width: Dimension::length(width),
                    height: Dimension::length(1.),
                },
                flex_direction: FlexDirection::Row,
                ..Default::default()
            },
            &[a, b, c],
        )
        .expect("valid layout");
    tree.compute_layout(
        root,
        Size {
            width: AvailableSpace::Definite(width),
            height: AvailableSpace::Definite(1.),
        },
    )
    .expect("layout fits");
    Columns {
        left: tree.layout(a).unwrap().size.width,
        center: tree.layout(b).unwrap().size.width,
        right: tree.layout(c).unwrap().size.width,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn four_workspace_states_and_settings() {
        for (l, r) in [(true, true), (false, true), (true, false), (false, false)] {
            let c = columns(1280., l, r, false);
            assert_eq!(c.left, if l { 220. } else { 52. });
            assert_eq!(c.right, if r { 260. } else { 0. });
            assert_eq!(c.left + c.center + c.right, 1280.);
        }
        for width in [920., 999., 1000., 1024.] {
            assert!(columns(width, true, true, false).center >= 520.);
        }
        let c = columns(1280., false, true, true);
        assert_eq!(c.left, 220.);
        assert_eq!(c.right, 0.);
    }
}
