use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use solanum_common::log;
use solanum_common::pixels::{
    self, Act, Canvas, Edge, Input, Layer, Place, Program, Screen, Surface,
};
use solanum_common::sway::Rect;
use solanum_common::theme::{Colour, Theme};
use solanum_common::words::{self, t};

const RADII: [i32; 6] = [176, 144, 112, 80, 56, 40];
const DOT: i32 = 8;
const LINE: i32 = 2;
const STEP: Duration = Duration::from_millis(70);
const HOLD: Duration = Duration::from_millis(900);
const NOWHERE: Duration = Duration::from_secs(1);

struct Ring {
    at: Option<(Place, i32, i32)>,
    step: usize,
    fg: Colour,
    bg: Colour,
    found: Arc<AtomicBool>,
}

fn dots(radius: i32) -> Vec<(i32, i32)> {
    let most = radius / DOT + 1;
    let cells = -most..=most;
    let on = |(x, y): &(i32, i32)| {
        let far = f64::from(x * x + y * y).sqrt() * f64::from(DOT);
        (far - f64::from(radius)).abs() <= f64::from(DOT) / 2.0
    };
    cells
        .clone()
        .flat_map(|y| cells.clone().map(move |x| (x, y)))
        .filter(on)
        .collect()
}

fn dot(x: i32, y: i32, more: i32) -> Rect {
    Rect {
        x: x - DOT / 2 - more,
        y: y - DOT / 2 - more,
        width: DOT + 2 * more,
        height: DOT + 2 * more,
    }
}

impl Program for Ring {
    type Message = ();

    fn draw(&mut self, place: &Place, canvas: &mut Canvas<'_>) {
        canvas.clear();
        let Some((_, x, y)) = self.at.as_ref().filter(|(here, ..)| here == place) else {
            return;
        };
        let dots = dots(RADII[self.step]);
        for (more, colour) in [(LINE, self.bg), (0, self.fg)] {
            for (column, row) in &dots {
                canvas.rect(dot(x + column * DOT, y + row * DOT, more), colour);
            }
        }
    }

    fn start(&mut self, _: pixels::Sender<()>) -> Act {
        Act::NONE.after(NOWHERE)
    }

    fn surfaces(&mut self, _: &Screen, _: &[Screen]) -> Vec<Surface> {
        let edges = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right];
        vec![Surface::new(Layer::Overlay).edges(&edges).exclusive(-1)]
    }

    fn input(&mut self, input: &Input) -> Act {
        match input {
            Input::Enter { place, x, y } | Input::Motion { place, x, y } => {
                let first = self.at.is_none();
                self.at = Some((place.clone(), x.round() as i32, y.round() as i32));
                self.found.store(true, Ordering::Relaxed);
                match first {
                    true => Act::REDRAW.after(STEP),
                    false => Act::REDRAW,
                }
            }
            Input::Press { .. } | Input::Scroll { .. } => Act::QUIT,
            _ => Act::NONE,
        }
    }

    fn tick(&mut self) -> Act {
        if self.at.is_none() || self.step + 1 == RADII.len() {
            return Act::QUIT;
        }
        self.step += 1;
        match self.step + 1 == RADII.len() {
            true => Act::REDRAW.after(HOLD),
            false => Act::REDRAW.after(STEP),
        }
    }
}

fn main() -> ExitCode {
    log::start("solanum-pointer");
    words::start("desktop");
    if std::env::args().len() > 1 {
        eprintln!("usage: solanum-pointer");
        return ExitCode::from(2);
    }
    let theme = Theme::current();
    let found = Arc::new(AtomicBool::new(false));
    let ring = Ring {
        at: None,
        step: 0,
        fg: theme.colour("fg"),
        bg: theme.colour("bg"),
        found: Arc::clone(&found),
    };
    let why = match pixels::layers("solanum-pointer", ring) {
        Ok(()) if found.load(Ordering::Relaxed) => return ExitCode::SUCCESS,
        Ok(()) => t("There's no pointer to find", &[]),
        Err(error) => error.to_string(),
    };
    eprintln!("solanum-pointer: {why}");
    ExitCode::FAILURE
}
