use solanum_common::look::gtk;

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

mod imp {
    use std::cell::Cell;

    use desktop_shared::Sizes;
    use solanum_common::look::gtk;

    use gtk::prelude::*;
    use gtk::subclass::prelude::*;
    use gtk::{cairo, gdk, glib};

    const GRID: i32 = 4;
    const ABOVE: i32 = 4;
    const NAME: i32 = 40;

    #[derive(Default)]
    pub struct Middle {
        pub(super) spot: Cell<Option<i32>>,
        tallest: Cell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Middle {
        const NAME: &'static str = "SolanumDockMiddle";
        type Type = super::Middle;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for Middle {}

    impl LayoutManagerImpl for Middle {
        fn request_mode(&self, _: &gtk::Widget) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::ConstantSize
        }

        fn measure(
            &self,
            widget: &gtk::Widget,
            way: gtk::Orientation,
            _: i32,
        ) -> (i32, i32, i32, i32) {
            let Some(child) = widget.first_child() else {
                return (0, 0, -1, -1);
            };
            let (least, usual, ..) = child.measure(way, -1);
            if way == gtk::Orientation::Horizontal || child.next_sibling().is_none() {
                return (least, usual, -1, -1);
            }
            let tall = usual + ABOVE + Sizes::on(0).text(NAME);
            let tall = tall.max(self.tallest.get());
            self.tallest.set(tall);
            (tall, tall, -1, -1)
        }

        fn allocate(&self, widget: &gtk::Widget, width: i32, height: i32, _: i32) {
            let Some(child) = widget.first_child() else {
                return;
            };
            let surface = widget.native().and_then(|native| native.surface());
            let scale = surface.as_ref().map_or(1.0, |surface| surface.scale());
            let grid = if scale.fract() > 0.0 { GRID } else { 1 };
            let usual = |child: &gtk::Widget, way| child.measure(way, -1).1;
            let name = child.next_sibling();
            let wide = usual(&child, gtk::Orientation::Horizontal).min(width);
            let tall = match name {
                Some(_) => usual(&child, gtk::Orientation::Vertical).min(height),
                None => height,
            };
            let (left, top) = ((width - wide) / 2 / grid * grid, height - tall);
            child.size_allocate(&gdk::Rectangle::new(left, top, wide, tall), -1);
            if let Some(surface) = surface {
                let place = cairo::RectangleInt::new(left, top, wide, tall);
                surface.set_input_region(&cairo::Region::create_rectangle(&place));
            }
            let Some(name) = name else {
                return;
            };
            name.set_child_visible(self.spot.get().is_some());
            let Some(spot) = self.spot.get() else {
                return;
            };
            let wide = usual(&name, gtk::Orientation::Horizontal).min(width);
            let tall = usual(&name, gtk::Orientation::Vertical);
            let left = (left + spot - wide / 2).clamp(0, width - wide);
            let foot = top - ABOVE;
            name.size_allocate(&gdk::Rectangle::new(left, foot - tall, wide, tall), -1);
        }
    }
}

glib::wrapper! {
    pub struct Middle(ObjectSubclass<imp::Middle>) @extends gtk::LayoutManager;
}

impl Middle {
    pub fn holding(children: &[&gtk::Widget]) -> (gtk::Box, Middle) {
        let across = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let middle: Middle = glib::Object::new();
        across.set_layout_manager(Some(middle.clone()));
        for child in children {
            across.append(*child);
        }
        across.connect_realize(|across| {
            let surface = across.native().and_then(|native| native.surface());
            let weak = across.downgrade();
            if let Some(surface) = surface {
                surface.connect_scale_notify(move |_| {
                    if let Some(across) = weak.upgrade() {
                        across.queue_allocate();
                    }
                });
            }
        });
        (across, middle)
    }

    pub fn name_at(&self, spot: Option<i32>) {
        self.imp().spot.set(spot);
        self.layout_changed();
    }
}
