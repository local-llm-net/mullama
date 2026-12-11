//! Terminal QR codes using Unicode half blocks (two modules per character).

use qrcode::{Color, EcLevel, QrCode};

/// SGR sequence: 256-colour black (16) on white (231).
const ANSI_BLACK_ON_WHITE: &str = "\x1b[38;5;16;48;5;231m";

/// Quiet-zone width in modules around the code.
const QUIET_ZONE: usize = 2;

/// Render `data` as a QR code for a terminal.
///
/// With `ansi`, the code is drawn black-on-white with explicit colours so it
/// scans on dark and light terminal themes alike. Without it, dark modules
/// are printed as block glyphs (suitable for light backgrounds, logs and
/// files).
pub fn render(data: &str, ansi: bool) -> Result<String, String> {
    let code = QrCode::with_error_correction_level(data.as_bytes(), EcLevel::L)
        .map_err(|e| format!("QR encoding failed: {e}"))?;
    Ok(render_modules(&code.to_colors(), code.width(), ansi))
}

/// Render a square module matrix (row-major, `width` x `width`).
pub fn render_modules(colors: &[Color], width: usize, ansi: bool) -> String {
    let size = width + 2 * QUIET_ZONE;
    let dark = |x: usize, y: usize| -> bool {
        if x < QUIET_ZONE || y < QUIET_ZONE {
            return false;
        }
        let (x, y) = (x - QUIET_ZONE, y - QUIET_ZONE);
        x < width && y < width && colors[y * width + x] == Color::Dark
    };
    let mut out = String::new();
    for y in (0..size).step_by(2) {
        if ansi {
            // Pure black on pure white from the fixed 256-colour cube, so
            // terminal themes can't remap it into low contrast.
            out.push_str(ANSI_BLACK_ON_WHITE);
        }
        for x in 0..size {
            let ch = match (dark(x, y), dark(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            };
            out.push(ch);
        }
        if ansi {
            out.push_str("\x1b[0m");
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_half_block_rows() {
        let code = QrCode::with_error_correction_level(b"localllm://pair?v=1", EcLevel::L).unwrap();
        let w = code.width();
        let plain = render("localllm://pair?v=1", false).unwrap();
        let lines: Vec<&str> = plain.lines().collect();
        assert_eq!(lines.len(), (w + 2 * QUIET_ZONE).div_ceil(2));
        assert!(lines
            .iter()
            .all(|l| l.chars().count() == w + 2 * QUIET_ZONE));
        // Quiet zone: first row is blank, finder pattern starts on row 2.
        assert!(lines[0].trim().is_empty());
        assert!(lines[1].contains('█') || lines[1].contains('▄') || lines[1].contains('▀'));

        let ansi = render("localllm://pair?v=1", true).unwrap();
        assert!(ansi.starts_with(ANSI_BLACK_ON_WHITE));
        assert_eq!(ansi.lines().count(), lines.len());
    }

    #[test]
    fn module_pairs_map_to_half_blocks() {
        // 2x2 matrix: dark/light on top row, dark/dark on bottom row.
        let colors = [Color::Dark, Color::Light, Color::Dark, Color::Dark];
        let out = render_modules(&colors, 2, false);
        let rows: Vec<&str> = out.lines().collect();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1], "  █▄  ");
    }
}
