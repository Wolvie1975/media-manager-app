use slint::{Color, Image, Rgba8Pixel, SharedPixelBuffer};

/// Format milliseconds as `H:MM:SS` or `M:SS`.
pub fn format_hms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

/// Format remaining duration like `"45 min left"` or `"1h 12m left"`.
pub fn format_remaining(position_ms: u64, duration_ms: Option<u64>) -> String {
    let Some(dur) = duration_ms else {
        return String::new();
    };
    let rem_secs = dur.saturating_sub(position_ms) / 1000;
    let mins = rem_secs / 60;
    if mins >= 60 {
        format!("{}h {}m left", mins / 60, mins % 60)
    } else if mins > 0 {
        format!("{mins} min left")
    } else {
        "< 1 min left".to_owned()
    }
}

/// Format uptime seconds cleanly (e.g. `"Up · 2h 15m"` or `"Up · 3 days"`).
pub fn format_uptime(secs: u64) -> String {
    if secs < 60 {
        return "Up · just now".to_owned();
    }
    let mins = secs / 60;
    if mins < 60 {
        return format!("Up · {mins}m");
    }
    let hours = mins / 60;
    if hours < 24 {
        return format!("Up · {hours}h {}m", mins % 60);
    }
    let days = hours / 24;
    if days == 1 {
        "Up · 1 day".to_owned()
    } else {
        format!("Up · {days} days")
    }
}

/// Format bytes as `"3.1 TB free"` or `"420 GB free"`.
pub fn format_free_bytes(bytes: u64) -> String {
    const TB: f64 = 1_000_000_000_000.0;
    const GB: f64 = 1_000_000_000.0;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.1} TB free", b / TB)
    } else {
        format!("{:.0} GB free", b / GB)
    }
}

/// Format byte size cleanly (`14.1 GB`, `820 MB`, `42 KB`, `0 B`).
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1000.0 && idx + 1 < UNITS.len() {
        val /= 1000.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else {
        format!("{val:.1} {}", UNITS[idx])
    }
}

/// Format transfer speed (`42.1 MB/s`).
pub fn format_speed(bytes_per_sec: u64) -> String {
    if bytes_per_sec == 0 {
        return String::new();
    }
    format!("{}/s", format_bytes(bytes_per_sec))
}

/// Format a Unix timestamp relative to today (`today`, `yesterday`, or weekday).
pub fn format_added_at(ts: Option<i64>) -> String {
    let Some(ts) = ts else {
        return "recent".to_owned();
    };
    let Ok(stamp) = jiff::Timestamp::from_second(ts) else {
        return "recent".to_owned();
    };
    let now = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system());
    let item_zoned = stamp.to_zoned_datetime(now.time_zone().clone());
    let days_ago = (now.date() - item_zoned.date()).get_days();
    match days_ago {
        ..=0 => "today".to_owned(),
        1 => "yesterday".to_owned(),
        _ => item_zoned.strftime("%a").to_string(),
    }
}

/// Format the current local time as `"7:42 PM"`.
pub fn format_clock() -> String {
    let now = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system());
    let hour12 = match now.hour() % 12 {
        0 => 12,
        h => h,
    };
    let ampm = if now.hour() < 12 { "AM" } else { "PM" };
    format!("{hour12}:{:02} {ampm}", now.minute())
}

/// Deterministic pastel placeholder tint for posters that have not loaded yet.
pub fn poster_tint(idx: usize) -> Color {
    const PALETTE: [(u8, u8, u8); 8] = [
        (0x9b, 0xba, 0xa8),
        (0xc6, 0x99, 0x99),
        (0xba, 0xb1, 0x7b),
        (0x95, 0xa5, 0xc7),
        (0xd9, 0xa3, 0x6c),
        (0xb5, 0x97, 0xc2),
        (0x7e, 0xb8, 0xc2),
        (0xb6, 0xc0, 0x97),
    ];
    let (r, g, b) = PALETTE[idx % PALETTE.len()];
    Color::from_rgb_u8(r, g, b)
}

/// Decode JPEG/PNG/WebP bytes into a `slint::Image`.
pub fn decode_slint_image(bytes: &[u8]) -> Option<Image> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(img.as_raw(), width, height);
    Some(Image::from_rgba8(buffer))
}
