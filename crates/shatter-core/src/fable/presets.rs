//! Fable presets, stored as overrides on top of the parameter defaults. They keep the
//! current seed.

use crate::param::Preset;

#[rustfmt::skip]
pub const PRESETS: &[Preset] = &[
    Preset { name: "Window pane", description: "An ordinary window broken with a solid blow.", values: &[] },
    Preset { name: "Wine glass", description: "A thin glass dropped onto tiles.", values: &[("size", 0.09), ("thickness", 1.2), ("intensity", 0.6), ("fragments", 60.0), ("drop_height", 0.9), ("surface", 1.0), ("bounce", 0.45)] },
    Preset { name: "Bottle", description: "A thick bottle smashed on concrete.", values: &[("size", 0.25), ("thickness", 3.5), ("intensity", 0.75), ("fragments", 90.0), ("drop_height", 1.0)] },
    Preset { name: "Mirror", description: "A wall mirror falling onto a wooden floor.", values: &[("size", 0.9), ("thickness", 5.0), ("intensity", 0.6), ("fragments", 150.0), ("drop_height", 0.6), ("surface", 2.0), ("damping", 1.3)] },
    Preset { name: "Shop window", description: "A large, thick shop front coming down.", values: &[("size", 2.5), ("thickness", 8.0), ("intensity", 0.9), ("fragments", 1400.0), ("drop_height", 1.5), ("room_size", 0.35), ("room_mix", 0.2)] },
    Preset { name: "Slow-motion pane", description: "The window pane, eight times slower.", values: &[("time_scale", 8.0), ("ring", 3.0), ("room_size", 0.5), ("room_mix", 0.25)] },
    Preset { name: "Cathedral collapse", description: "A huge window falling from high up in a vast hall.", values: &[("size", 5.0), ("thickness", 10.0), ("intensity", 1.0), ("fragments", 3000.0), ("drop_height", 8.0), ("pitch_scale", 0.6), ("time_scale", 2.5), ("ring", 2.0), ("room_size", 0.9), ("room_mix", 0.45), ("sub", 0.6)] },
    Preset { name: "Crystal rain", description: "Tuned shards drifting down in low gravity.", values: &[("size", 0.3), ("thickness", 2.0), ("intensity", 0.3), ("fragments", 500.0), ("drop_height", 6.0), ("surface", 1.0), ("bounce", 0.6), ("gravity", 0.15), ("time_scale", 3.0), ("pitch_scale", 1.5), ("ring", 6.0), ("inharmonicity", 0.2), ("shimmer", 0.6), ("room_size", 0.7), ("room_mix", 0.5)] },
    Preset { name: "Sub-zero", description: "Giant, deep, frozen glass with a sub boom.", values: &[("size", 3.0), ("thickness", 20.0), ("intensity", 0.9), ("fragments", 400.0), ("brightness", -0.4), ("pitch_scale", 0.25), ("time_scale", 4.0), ("ring", 8.0), ("sub", 1.0), ("shimmer", 0.3), ("room_size", 0.8), ("room_mix", 0.4)] },
    Preset { name: "Reverse bloom", description: "A reversed break that swells into its impact.", values: &[("ring", 3.0), ("room_size", 0.7), ("room_mix", 0.5), ("reverse", 1.0)] },
];
