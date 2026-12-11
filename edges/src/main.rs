mod spots;

use std::process::ExitCode;

use solanum_common::log;
use solanum_common::pixels::{self, Canvas, Place, Program, Screen, Surface};

struct Edges;

impl Program for Edges {
    type Message = ();

    fn draw(&mut self, _place: &Place, canvas: &mut Canvas<'_>) {
        canvas.clear();
    }

    fn surfaces(&mut self, screen: &Screen, screens: &[Screen]) -> Vec<Surface> {
        spots::strips(screen, screens)
            .into_iter()
            .map(|spot| spot.surface())
            .collect()
    }
}

fn main() -> ExitCode {
    log::start("edges");
    match pixels::layers("solanum-edges", Edges) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error(format_args!("the edges can't be shown: {error}"));
            ExitCode::FAILURE
        }
    }
}
