use desktop_shared::Sizes;
use desktop_shared::apps::Entries;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, pango};
use solanum_common::words::t;

use crate::desk::{Area, Win};

const NARROW: i32 = 96;
const LOW: i32 = 36;
const BANDS: [i32; 2] = [44, 28];
const BESIDE: i32 = 144;
const GAP: i32 = 4;
const EDGE: i32 = 8;
const PAD: i32 = 8;

pub struct Told {
    pub app: String,
    pub title: String,
}

#[derive(Default)]
pub struct Names(Entries);

impl Names {
    pub fn of(&mut self, win: &Win) -> Told {
        let title = win.title.trim();
        let entry = self.0.find(&win.app).map(|entry| entry.name);
        let given = [win.app.as_str(), title];
        let given = given.into_iter().find(|name| !name.is_empty());
        let app = entry.or_else(|| given.map(String::from));
        let app = app.unwrap_or_else(|| t("Window", &[]));
        let same = |name: &str| name.to_lowercase() == title.to_lowercase();
        let says = title.chars().any(char::is_alphanumeric) && !same(&app) && !same(&win.app);
        let title = if says { title } else { "" }.to_string();
        Told { app, title }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Letters {
    One,
    Small,
    Usual,
    Large,
}

use Letters::{Large, One, Small, Usual};

impl Letters {
    fn classes(self, text: &str) -> &'static [&'static str] {
        match self {
            Large => &["name", "title", "large"],
            Usual | One => &["name", "title"],
            Small if caseless(text) => &["name"],
            Small => &["name", "word"],
        }
    }

    fn room(self, (width, height): (i32, i32), narrow: bool) -> (i32, i32, i32) {
        match self {
            Large => (width / 2, height / 2, 1),
            Usual => (width - 2 * (EDGE + PAD), height - 2 * EDGE, 2),
            Small | One if narrow => (width - PAD, height - 2, 3),
            Small | One => (width - 2 * EDGE - PAD, height - 2, 3),
        }
    }
}

fn caseless(text: &str) -> bool {
    let mut letters = text.chars().filter(|c| c.is_alphabetic());
    letters.any(|c| !c.is_lowercase() && !c.is_uppercase())
}

fn clear(own: Area, over: &[Area]) -> Area {
    let mut free = own;
    for each in over {
        let (right, foot) = (free.x + free.width, free.y + free.height);
        let (across, down) = (each.x + each.width, each.y + each.height);
        let edge = free.height / 4;
        let beside = each.x >= right || across <= free.x;
        if beside || each.y >= foot - edge || down <= free.y + edge {
            continue;
        }
        let band = |x: i32, y: i32, width: i32, height: i32| Area {
            x,
            y,
            width: width.max(0),
            height: height.max(0),
        };
        let above = band(free.x, free.y, free.width, each.y - free.y);
        let below = band(free.x, down, free.width, foot - down);
        let before = band(free.x, free.y, each.x - free.x, free.height);
        let after = band(across, free.y, right - across, free.height);
        let level = if below.height > above.height {
            below
        } else {
            above
        };
        let side = if after.width > before.width {
            after
        } else {
            before
        };
        let more = level.width * level.height >= side.width * side.height;
        let [usual, small] = BANDS.map(|least| level.height >= least);
        let wide = side.width >= BESIDE;
        let leveled = usual || !wide && (small || more);
        free = if leveled { level } else { side };
    }
    free
}

fn lines(layout: &pango::Layout) -> String {
    let text = layout.text();
    let lines = (0..layout.line_count()).filter_map(|at| layout.line_readonly(at));
    let lines = lines.filter_map(|line| {
        let from = line.start_index() as usize;
        text.get(from..from + line.length() as usize)
    });
    lines.map(str::trim).collect::<Vec<_>>().join("\n")
}

pub struct Card {
    pub root: gtk::Box,
    pub told: Told,
    size: (i32, i32),
    name: gtk::Label,
    title: gtk::Label,
}

impl Card {
    pub fn new(told: Told, own: Area, over: &[Area]) -> Card {
        let free = clear(own, over);
        let name = gtk::Label::new(None);
        name.set_halign(gtk::Align::Center);
        name.set_justify(gtk::Justification::Center);
        let title = gtk::Label::new(Some(&told.title));
        title.add_css_class("detail");
        title.set_ellipsize(pango::EllipsizeMode::End);
        let root = gtk::Box::new(gtk::Orientation::Vertical, GAP);
        root.add_css_class("card");
        root.set_halign(gtk::Align::Center);
        root.set_valign(gtk::Align::Center);
        root.append(&name);
        root.append(&title);
        let (left, top) = (free.x - own.x, free.y - own.y);
        let right = own.width - free.width - left;
        let (start, end) = match gtk::Widget::default_direction() {
            gtk::TextDirection::Rtl => (right, left),
            _ => (left, right),
        };
        root.set_margin_start(start);
        root.set_margin_end(end);
        root.set_margin_top(top);
        root.set_margin_bottom(own.height - free.height - top);
        Card {
            root,
            told,
            size: (free.width, free.height),
            name,
            title,
        }
    }

    fn alike(&self, other: &Card) -> bool {
        let near = |one: i32, two: i32| one.abs_diff(two) <= 2;
        near(self.size.0, other.size.0) && near(self.size.1, other.size.1)
    }

    fn first(&self) -> String {
        let mut letters = self.told.app.chars();
        let first = letters.clone().find(|c| c.is_alphanumeric());
        let first = first.or_else(|| letters.next()).into_iter();
        first.flat_map(char::to_uppercase).collect()
    }
}

pub struct Faces {
    sizes: Sizes,
    said: gtk::Label,
    drawn: [gtk::Label; 4],
}

impl Faces {
    pub fn new(sizes: Sizes, said: &gtk::Label) -> Faces {
        let drawn = [One, Small, Usual, Large].map(|letters| {
            let label = gtk::Label::new(None);
            label.set_css_classes(letters.classes(""));
            label
        });
        Faces {
            sizes,
            said: said.clone(),
            drawn,
        }
    }

    fn narrow(&self, (width, _): (i32, i32)) -> bool {
        width < self.sizes.text(NARROW)
    }

    pub fn whole(&self, size: (i32, i32)) -> bool {
        size.1 < self.sizes.text(LOW) || self.narrow(size) && size.1 < self.sizes.text(NARROW)
    }

    fn name(&self, card: &Card, letters: Letters) -> Option<(i32, String)> {
        let (width, height, most) = letters.room(card.size, self.narrow(card.size));
        let app = &card.told.app;
        let small = letters == Small && !caseless(app);
        let label = match letters {
            Small if !small => &self.said,
            _ => &self.drawn[letters as usize],
        };
        let layout = label.create_pango_layout(Some(app));
        if small {
            layout.set_text(&app.to_uppercase());
            let list = pango::AttrList::new();
            list.insert(pango::AttrInt::new_letter_spacing(pango::SCALE));
            layout.set_attributes(Some(&list));
        }
        layout.set_wrap(pango::WrapMode::Word);
        layout.set_width(width.max(0) * pango::SCALE);
        let (wide, high) = layout.pixel_size();
        let fits = wide <= width && high <= height && layout.line_count() <= most;
        fits.then(|| (height - high, lines(&layout)))
    }

    fn title(&self, card: &Card) -> Option<i32> {
        let layout = self.said.create_pango_layout(Some(&card.told.title));
        let told = !card.told.title.is_empty() && !self.narrow(card.size);
        told.then(|| layout.pixel_size().1 + GAP + EDGE)
    }

    fn best(&self, card: &Card) -> (Letters, bool) {
        let fitting = |under: i32| {
            let all = [Large, Usual, Small].into_iter();
            all.into_iter().find(|letters| {
                let name = self.name(card, *letters);
                name.is_some_and(|(left, _)| left >= under)
            })
        };
        let whole = self.title(card).and_then(fitting);
        let least = if self.narrow(card.size) { One } else { Small };
        let letters = whole.or_else(|| fitting(0)).unwrap_or(least);
        (letters, whole.is_some())
    }

    pub fn fit(&self, groups: &[Vec<&Card>]) {
        let best = |card: &&Card| self.best(card);
        let best = |group: &Vec<&Card>| group.iter().map(best).collect();
        let found: Vec<Vec<(Letters, bool)>> = groups.iter().map(best).collect();
        let least = |at: usize, card: &Card| {
            let all = groups[at].iter().zip(&found[at]);
            let alike = all.filter(|(other, _)| card.alike(other));
            alike.map(|(_, (letters, _))| *letters).min()
        };
        for (at, group) in groups.iter().enumerate() {
            for (card, (_, titled)) in group.iter().zip(&found[at]) {
                let anywhere = (0..groups.len()).filter_map(|at| least(at, card)).min();
                let most = if anywhere == Some(Large) {
                    Large
                } else {
                    Usual
                };
                let letters = least(at, card).unwrap_or(One).min(most);
                self.draw(card, letters, *titled);
            }
        }
    }

    fn draw(&self, card: &Card, letters: Letters, titled: bool) {
        let fitting = self.name(card, letters).filter(|_| letters != One);
        let text = match fitting {
            Some((_, text)) => text,
            None if letters == One => card.first(),
            None => {
                card.name.set_ellipsize(pango::EllipsizeMode::End);
                card.told.app.clone()
            }
        };
        card.name.set_text(&text);
        let said = gtk::accessible::Property::Label(&card.told.app);
        card.name.update_property(&[said]);
        card.name.set_css_classes(letters.classes(&card.told.app));
        card.title.set_visible(titled);
        if !self.narrow(card.size) {
            card.root.set_margin_start(card.root.margin_start() + EDGE);
            card.root.set_margin_end(card.root.margin_end() + EDGE);
        }
    }
}
