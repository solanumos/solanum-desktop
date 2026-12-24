use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::thread;

use solanum_common::look::gtk::glib;
use solanum_common::sway::ipc::WindowChange;
use solanum_common::sway::{Event, EventType, Fallible, Sway};

pub const DESK: [EventType; 3] = [EventType::Window, EventType::Workspace, EventType::Output];

pub fn more_than_a_title(event: &Event) -> bool {
    !matches!(event, Event::Window(window) if window.change == WindowChange::Title)
}

pub fn follow(
    sway: &Sway,
    kinds: &[EventType],
    wanted: impl Fn(&Event) -> bool + Send + 'static,
    heard: impl Fn(bool) + 'static,
) -> Fallible<()> {
    let events = sway.events(kinds)?;
    let (reader, mut writer) = UnixStream::pair()?;
    reader.set_nonblocking(true)?;
    thread::Builder::new()
        .name(String::from("follow-sway"))
        .spawn(move || {
            for event in events {
                if wanted(&event) && writer.write_all(&[1]).is_err() {
                    return;
                }
            }
        })?;
    let condition = glib::IOCondition::IN | glib::IOCondition::HUP;
    glib::unix_fd_add_local(reader.as_raw_fd(), condition, move |_, condition| {
        let mut gone = condition.contains(glib::IOCondition::HUP);
        let mut buffer = [0u8; 256];
        loop {
            match (&reader).read(&mut buffer) {
                Ok(0) => gone = true,
                Ok(_) => continue,
                Err(_) => {}
            }
            break;
        }
        heard(gone);
        if gone {
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });
    Ok(())
}
