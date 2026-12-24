use solanum_common::sway::Binding;
use solanum_common::words::t;

const MOUSE: [&str; 4] = ["button", "wheel", "drag", "finger"];
const KINDS: [(&str, &[&str]); 6] = [
    ("Notifications", &["dunstctl", "makoctl", "notification"]),
    ("Capture", &["screenshot", "solanum-record", "solanum-pick"]),
    (
        "Media and hardware",
        &[
            "solanum-level",
            "playerctl",
            "brightness",
            "wpctl",
            "nop talk",
            "nop quiet",
            "suspend",
            "xf86",
        ],
    ),
    ("Workspaces", &["workspace"]),
    (
        "Windows",
        &[
            "kill",
            "fullscreen",
            "floating",
            "layout",
            "sticky",
            "focus",
            "move",
            "resize",
            "split",
            "scratchpad",
            "solanum-cycle",
            "solanum-hide",
            "solanum-overview",
            "solanum-snap",
        ],
    ),
    ("Apps", &["exec"]),
];
const ORDER: [&str; 8] = [
    "Apps",
    "Windows",
    "Workspaces",
    "Capture",
    "Notifications",
    "Media and hardware",
    "Mouse and touchpad",
    "Other",
];

pub fn group(binding: &Binding) -> usize {
    let chord = binding.chord.to_lowercase();
    let said = format!("{} {}", binding.command, chord).to_lowercase();
    let kind = if MOUSE.iter().any(|word| chord.contains(word)) {
        "Mouse and touchpad"
    } else {
        KINDS
            .iter()
            .find(|(_, words)| words.iter().any(|word| said.contains(word)))
            .map_or("Other", |(kind, _)| kind)
    };
    ORDER
        .iter()
        .position(|each| *each == kind)
        .unwrap_or(ORDER.len() - 1)
}

pub fn pointer(group: usize) -> bool {
    ORDER.get(group) == Some(&"Mouse and touchpad")
}

pub fn name(group: usize) -> String {
    t(ORDER.get(group).copied().unwrap_or("Other"), &[])
}
